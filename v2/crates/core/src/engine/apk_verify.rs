//! Pure verification of a picked launcher APK before sideloading on Fire OS.
//!
//! Checks both the binary `AndroidManifest.xml` package id and the APK
//! Signature Scheme v2/v3 cryptographic signature against a pinned set of
//! lowercase hex SHA-256 certificate digests from `launchers.json`.
//!
//! Pure bytes in, decisions out: no filesystem, no ADB, no network. The
//! command layer reads the picked APK file in bounded slices and feeds them
//! here.

use std::io::Read;

use flate2::read::DeflateDecoder;
use rsa::pkcs8::DecodePublicKey;
use rsa::{Pkcs1v15Sign, Pss, RsaPublicKey};
use sha2::{Digest, Sha256, Sha512};

use super::apk_abis::MAX_CENTRAL_DIRECTORY_BYTES;
use super::launcher::is_valid_package_name;

/// Cap on an inflated `AndroidManifest.xml` (real ones are tens of KiB).
pub const MAX_MANIFEST_BYTES: usize = 4 * 1024 * 1024;
/// Cap on a single lazily decoded AXML string (element/attribute name or value).
const MAX_AXML_STRING_BYTES: usize = 64 * 1024;
/// Cap on an APK Signing Block read into memory (real blocks are a few KiB).
pub const MAX_SIGNING_BLOCK_BYTES: u64 = 16 * 1024 * 1024;
/// APK Signature Scheme v2/v3 content digest chunk size (1 MiB).
pub const V2_CHUNK_BYTES: usize = 1024 * 1024;

const APK_SIG_BLOCK_MAGIC: &[u8; 16] = b"APK Sig Block 42";
const APK_SIG_SCHEME_V2_ID: u32 = 0x7109_871a;
const APK_SIG_SCHEME_V3_ID: u32 = 0xf053_68c0;
const APK_SIG_SCHEME_V31_ID: u32 = 0x1b93_ad61;
const ZIP64_EOCD_LOCATOR_SIG: [u8; 4] = [0x50, 0x4b, 0x06, 0x07];

const SIG_RSA_PSS_SHA256: u32 = 0x0101;
const SIG_RSA_PSS_SHA512: u32 = 0x0102;
const SIG_RSA_PKCS1_SHA256: u32 = 0x0103;
const SIG_RSA_PKCS1_SHA512: u32 = 0x0104;

const LOCAL_FILE_HEADER_SIG: [u8; 4] = [0x50, 0x4b, 0x03, 0x04];
const CENTRAL_ENTRY_SIG: [u8; 4] = [0x50, 0x4b, 0x01, 0x02];
const CENTRAL_ENTRY_HEADER_LEN: usize = 46;
const LOCAL_ENTRY_HEADER_LEN: usize = 30;

/// Verified identity of a picked APK.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedApk {
    pub package: String,
    pub signer_sha256: String,
}

/// Why a picked APK was refused before installing.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ApkVerifyError {
    #[error("The picked file is not a readable APK: {0}")]
    InvalidApk(String),
    #[error("Couldn't read the package name from this APK's AndroidManifest.xml.")]
    ManifestUnreadable,
    #[error(
        "Wrong app: expected package {expected}, but this APK is {actual}. Nothing was installed."
    )]
    PackageMismatch { expected: String, actual: String },
    #[error("This APK has no readable APK Signature Scheme v2 or v3 signature. Download the official release APK from the developer's page. Nothing was installed.")]
    MissingSignature,
    #[error("This APK's signing certificate ({actual}) does not match the official developer certificate for {expected_package}. Nothing was installed.")]
    SignerMismatch {
        expected_package: String,
        actual: String,
    },
    #[error("This APK's signature could not be verified ({0}). It may be corrupted or modified. Nothing was installed.")]
    InvalidSignature(String),
}

/// Location of one entry in a ZIP archive, read from its central directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZipEntryLocation {
    pub local_header_offset: u64,
    pub compression_method: u16,
    pub compressed_size: u64,
    pub uncompressed_size: u64,
    pub name_len: usize,
}

/// Byte offsets of an APK's ZIP central directory, EOCD, and APK Signing Block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApkLayout {
    pub signing_block_offset: u64,
    pub signing_block_size: u64,
    pub cd_offset: u64,
    pub cd_size: u64,
    pub eocd_offset: u64,
}

/// Parsed APK Signature Scheme v2/v3 signer block.
#[derive(Debug, Clone)]
pub struct ParsedSigner {
    pub signed_data: Vec<u8>,
    pub digests: Vec<(u32, Vec<u8>)>,
    pub certificates: Vec<Vec<u8>>,
    pub signatures: Vec<(u32, Vec<u8>)>,
    pub public_key: Vec<u8>,
}

/// Precomputed APK v2/v3 chunked content digests over the three signed sections.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApkContentDigests {
    pub sha256: [u8; 32],
    pub sha512: [u8; 64],
}

fn u16_le(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?))
}

fn u32_le(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

fn u64_le(bytes: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_le_bytes(bytes.get(at..at + 8)?.try_into().ok()?))
}

fn read_len_prefixed<'a>(buf: &'a [u8], pos: &mut usize) -> Option<&'a [u8]> {
    let len = u32_le(buf, *pos)? as usize;
    let start = pos.checked_add(4)?;
    let end = start.checked_add(len)?;
    let slice = buf.get(start..end)?;
    *pos = end;
    Some(slice)
}

/// Locate the EOCD record offset in `tail` (at most `EOCD_SEARCH_BYTES` from
/// the end of a file of length `file_len`) in a single pass, returning
/// `(cd_offset, cd_size, eocd_offset)`.
///
/// Rejects ZIP64 archives (including a ZIP64 EOCD locator immediately before
/// EOCD) and any gap between the end of the central directory and EOCD.
pub fn find_eocd_offset(tail: &[u8], file_len: u64) -> Option<(u64, u64, u64)> {
    if tail.len() < 22 || tail.len() as u64 > file_len {
        return None;
    }
    let tail_start = file_len.checked_sub(tail.len() as u64)?;
    // Walk backwards like AOSP ZipUtils.findZipEndOfCentralDirectoryRecord:
    // the rightmost EOCD record whose comment length reaches EOF is the sole
    // candidate. Reject ZIP64 archives and any gap between the central
    // directory and EOCD rather than skipping past an ambiguous record.
    for at in (0..=tail.len().checked_sub(22)?).rev() {
        if tail.get(at..at + 4)? != [0x50, 0x4b, 0x05, 0x06] {
            continue;
        }
        let comment = u16_le(tail, at + 20)? as usize;
        if at + 22 + comment != tail.len() {
            continue;
        }
        let cd_size_u32 = u32_le(tail, at + 12)?;
        let cd_offset_u32 = u32_le(tail, at + 16)?;
        if cd_size_u32 == u32::MAX || cd_offset_u32 == u32::MAX {
            return None;
        }
        // Reject ZIP64 EOCD locator immediately before EOCD (20 bytes).
        if at >= 20 && tail.get(at - 20..at - 16) == Some(ZIP64_EOCD_LOCATOR_SIG.as_slice()) {
            return None;
        }
        let cd_size = u64::from(cd_size_u32);
        let cd_offset = u64::from(cd_offset_u32);
        let eocd_offset = tail_start.checked_add(at as u64)?;
        if cd_size <= MAX_CENTRAL_DIRECTORY_BYTES
            && cd_offset.checked_add(cd_size) == Some(eocd_offset)
        {
            return Some((cd_offset, cd_size, eocd_offset));
        }
        return None;
    }
    None
}

/// Inspect the 24-byte footer immediately preceding the ZIP Central Directory
/// (`footer = apk[cd_offset - 24 .. cd_offset]`) and compute the full
/// [`ApkLayout`].
pub fn parse_signing_block_footer(
    footer: &[u8],
    cd_offset: u64,
    cd_size: u64,
    eocd_offset: u64,
) -> Result<ApkLayout, ApkVerifyError> {
    if footer.len() != 24 || footer.get(8..24) != Some(APK_SIG_BLOCK_MAGIC.as_slice()) {
        return Err(ApkVerifyError::MissingSignature);
    }
    let size_of_block = u64_le(footer, 0).ok_or(ApkVerifyError::MissingSignature)?;
    if !(24..=MAX_SIGNING_BLOCK_BYTES).contains(&size_of_block) {
        return Err(ApkVerifyError::InvalidApk(
            "APK Signing Block size is out of bounds".into(),
        ));
    }
    let total_size = size_of_block
        .checked_add(8)
        .ok_or_else(|| ApkVerifyError::InvalidApk("signing block overflow".into()))?;
    let signing_block_offset = cd_offset
        .checked_sub(total_size)
        .ok_or_else(|| ApkVerifyError::InvalidApk("signing block precedes start of file".into()))?;
    Ok(ApkLayout {
        signing_block_offset,
        signing_block_size: total_size,
        cd_offset,
        cd_size,
        eocd_offset,
    })
}

/// Find a unique named entry (e.g. `"AndroidManifest.xml"`) in the ZIP central
/// directory. Walks the entire central directory so malformed trailing entries
/// or duplicate entries for `target_name` are refused.
pub fn find_zip_entry(central_directory: &[u8], target_name: &str) -> Option<ZipEntryLocation> {
    let mut at = 0usize;
    let mut found: Option<ZipEntryLocation> = None;
    while at < central_directory.len() {
        if central_directory.get(at..at + 4)? != CENTRAL_ENTRY_SIG {
            return None;
        }
        let flags = u16_le(central_directory, at + 8)?;
        let compression_method = u16_le(central_directory, at + 10)?;
        let compressed_size = u32_le(central_directory, at + 20)? as u64;
        let uncompressed_size = u32_le(central_directory, at + 24)? as u64;
        let name_len = u16_le(central_directory, at + 28)? as usize;
        let extra_len = u16_le(central_directory, at + 30)? as usize;
        let comment_len = u16_le(central_directory, at + 32)? as usize;
        let local_header_offset = u32_le(central_directory, at + 42)? as u64;
        let name_at = at.checked_add(CENTRAL_ENTRY_HEADER_LEN)?;
        let name_end = name_at.checked_add(name_len)?;
        let name = central_directory.get(name_at..name_end)?;
        if name == target_name.as_bytes() {
            // Reject duplicate target entries, encrypted entries, and ZIP64 sentinels.
            if found.is_some()
                || (flags & 1) != 0
                || compressed_size == u32::MAX as u64
                || uncompressed_size == u32::MAX as u64
                || local_header_offset == u32::MAX as u64
            {
                return None;
            }
            found = Some(ZipEntryLocation {
                local_header_offset,
                compression_method,
                compressed_size,
                uncompressed_size,
                name_len,
            });
        }
        at = name_end.checked_add(extra_len)?.checked_add(comment_len)?;
    }
    found
}

/// Read the local header + payload slice for an entry located by
/// [`find_zip_entry`] and return the uncompressed bytes (capped at
/// [`MAX_MANIFEST_BYTES`]).
pub fn extract_zip_entry_payload(
    local_header_slice: &[u8],
    entry: &ZipEntryLocation,
    expected_name: &str,
) -> Result<Vec<u8>, ApkVerifyError> {
    if local_header_slice.get(0..4) != Some(LOCAL_FILE_HEADER_SIG.as_slice()) {
        return Err(ApkVerifyError::InvalidApk(
            "missing ZIP local file header".into(),
        ));
    }
    let local_flags = u16_le(local_header_slice, 6)
        .ok_or_else(|| ApkVerifyError::InvalidApk("truncated local header".into()))?;
    if (local_flags & 1) != 0 {
        return Err(ApkVerifyError::ManifestUnreadable);
    }
    let local_method = u16_le(local_header_slice, 8)
        .ok_or_else(|| ApkVerifyError::InvalidApk("truncated local header".into()))?;
    if local_method != entry.compression_method {
        return Err(ApkVerifyError::InvalidApk(
            "local header compression method does not match central directory".into(),
        ));
    }
    let name_len = u16_le(local_header_slice, 26)
        .ok_or_else(|| ApkVerifyError::InvalidApk("truncated local header".into()))?
        as usize;
    let extra_len = u16_le(local_header_slice, 28)
        .ok_or_else(|| ApkVerifyError::InvalidApk("truncated local header".into()))?
        as usize;
    let name_end = LOCAL_ENTRY_HEADER_LEN
        .checked_add(name_len)
        .ok_or_else(|| ApkVerifyError::InvalidApk("local header overflow".into()))?;
    if local_header_slice.get(LOCAL_ENTRY_HEADER_LEN..name_end) != Some(expected_name.as_bytes()) {
        return Err(ApkVerifyError::InvalidApk(
            "local header name does not match central directory".into(),
        ));
    }
    let data_start = name_end
        .checked_add(extra_len)
        .ok_or_else(|| ApkVerifyError::InvalidApk("local header extra overflow".into()))?;
    let comp_len = usize::try_from(entry.compressed_size)
        .map_err(|_| ApkVerifyError::InvalidApk("compressed entry too large".into()))?;
    let data_end = data_start
        .checked_add(comp_len)
        .ok_or_else(|| ApkVerifyError::InvalidApk("compressed entry overflow".into()))?;
    let compressed = local_header_slice
        .get(data_start..data_end)
        .ok_or_else(|| ApkVerifyError::InvalidApk("truncated entry payload".into()))?;
    if entry.uncompressed_size > MAX_MANIFEST_BYTES as u64 {
        return Err(ApkVerifyError::ManifestUnreadable);
    }
    let expected_len = entry.uncompressed_size as usize;
    match entry.compression_method {
        0 => {
            if compressed.len() != expected_len {
                return Err(ApkVerifyError::ManifestUnreadable);
            }
            Ok(compressed.to_vec())
        }
        8 => {
            let mut decoder = DeflateDecoder::new(compressed).take((MAX_MANIFEST_BYTES + 1) as u64);
            let mut out = Vec::new();
            decoder
                .read_to_end(&mut out)
                .map_err(|_| ApkVerifyError::ManifestUnreadable)?;
            if out.len() > MAX_MANIFEST_BYTES || out.len() != expected_len {
                return Err(ApkVerifyError::ManifestUnreadable);
            }
            Ok(out)
        }
        _ => Err(ApkVerifyError::ManifestUnreadable),
    }
}

/// Pure binary AXML parser: extract the `package` attribute from the root
/// `<manifest>` element (depth 0, empty namespace) in an APK's compiled
/// `AndroidManifest.xml`.
///
/// Decodes strings lazily by index so crafted string pools with many aliased
/// offsets cannot exhaust memory.
pub fn parse_manifest_package_id(axml: &[u8]) -> Option<String> {
    const RES_XML_TYPE: u16 = 0x0003;
    const RES_STRING_POOL_TYPE: u16 = 0x0001;
    const RES_XML_START_ELEMENT_TYPE: u16 = 0x0102;
    const RES_XML_END_ELEMENT_TYPE: u16 = 0x0103;
    const TYPE_STRING: u8 = 0x03;
    const NO_INDEX: u32 = u32::MAX;

    if axml.len() < 8 {
        return None;
    }
    let root_type = u16_le(axml, 0)?;
    let root_header_size = u16_le(axml, 2)? as usize;
    let root_size = u32_le(axml, 4)? as usize;
    if root_type != RES_XML_TYPE || root_header_size < 8 || root_size > axml.len() {
        return None;
    }

    let mut pos = root_header_size;
    let mut pool: Option<AxmlStringPool<'_>> = None;
    let mut depth = 0usize;

    while pos.checked_add(8)? <= root_size {
        let chunk_type = u16_le(axml, pos)?;
        let header_size = u16_le(axml, pos + 2)? as usize;
        let chunk_size = u32_le(axml, pos + 4)? as usize;
        if chunk_size < 8 || header_size > chunk_size || pos.checked_add(chunk_size)? > root_size {
            return None;
        }
        let chunk = &axml[pos..pos + chunk_size];
        match chunk_type {
            RES_STRING_POOL_TYPE if pool.is_none() => {
                pool = Some(AxmlStringPool::parse(chunk, header_size)?);
            }
            RES_XML_START_ELEMENT_TYPE => {
                let strings = pool.as_ref()?;
                // Header (typically 16 bytes) followed by ext:
                // ns (i32), name (i32), attrStart (u16), attrSize (u16), attrCount (u16)
                let elem_ns = u32_le(chunk, header_size)?;
                let name_idx = u32_le(chunk, header_size.checked_add(4)?)?;
                let elem_name = strings.get(name_idx)?;
                if depth == 0 && elem_ns == NO_INDEX && elem_name == "manifest" {
                    let attr_start = u16_le(chunk, header_size.checked_add(8)?)? as usize;
                    let attr_size = u16_le(chunk, header_size.checked_add(10)?)? as usize;
                    let attr_count = u16_le(chunk, header_size.checked_add(12)?)? as usize;
                    if attr_size < 20 {
                        return None;
                    }
                    let mut ap = header_size.checked_add(attr_start)?;
                    let mut found_pkg: Option<String> = None;
                    for _ in 0..attr_count {
                        let attr_end = ap.checked_add(attr_size)?;
                        if attr_end > chunk.len() {
                            return None;
                        }
                        let attr_ns = u32_le(chunk, ap)?;
                        let attr_name_idx = u32_le(chunk, ap + 4)?;
                        if attr_ns == NO_INDEX
                            && strings.get(attr_name_idx).as_deref() == Some("package")
                        {
                            if found_pkg.is_some() {
                                return None;
                            }
                            let raw_val_idx = u32_le(chunk, ap + 8)?;
                            let tv_type = *chunk.get(ap + 15)?;
                            let tv_data = u32_le(chunk, ap + 16)?;
                            let raw_str = if raw_val_idx != NO_INDEX {
                                Some(strings.get(raw_val_idx)?)
                            } else {
                                None
                            };
                            let typed_str = if tv_type == TYPE_STRING {
                                Some(strings.get(tv_data)?)
                            } else {
                                None
                            };
                            let candidate = match (raw_str, typed_str) {
                                (Some(a), Some(b)) if a == b => a,
                                (Some(_), Some(_)) => return None,
                                (Some(a), None) | (None, Some(a)) => a,
                                (None, None) => return None,
                            };
                            if !is_valid_package_name(&candidate) {
                                return None;
                            }
                            found_pkg = Some(candidate);
                        }
                        ap = attr_end;
                    }
                    return found_pkg;
                }
                depth = depth.checked_add(1)?;
            }
            RES_XML_END_ELEMENT_TYPE => {
                depth = depth.checked_sub(1)?;
            }
            _ => {}
        }
        pos += chunk_size;
    }
    None
}

struct AxmlStringPool<'a> {
    chunk: &'a [u8],
    header_size: usize,
    string_count: usize,
    strings_start: usize,
    is_utf8: bool,
}

impl<'a> AxmlStringPool<'a> {
    fn parse(chunk: &'a [u8], header_size: usize) -> Option<Self> {
        if header_size < 28 || chunk.len() < header_size {
            return None;
        }
        let string_count = u32_le(chunk, 8)? as usize;
        let flags = u32_le(chunk, 16)?;
        let strings_start = u32_le(chunk, 20)? as usize;
        let is_utf8 = (flags & (1 << 8)) != 0;

        let offsets_end = header_size.checked_add(string_count.checked_mul(4)?)?;
        if offsets_end > chunk.len() || strings_start > chunk.len() {
            return None;
        }
        Some(Self {
            chunk,
            header_size,
            string_count,
            strings_start,
            is_utf8,
        })
    }

    fn get(&self, index: u32) -> Option<String> {
        let i = usize::try_from(index).ok()?;
        if i >= self.string_count {
            return None;
        }
        let rel = u32_le(self.chunk, self.header_size + i * 4)? as usize;
        let mut p = self.strings_start.checked_add(rel)?;
        if self.is_utf8 {
            // Skip UTF-16 length varint, then read UTF-8 byte length varint.
            let _utf16_len = read_utf8_pool_len(self.chunk, &mut p)?;
            let byte_len = read_utf8_pool_len(self.chunk, &mut p)?;
            if byte_len > MAX_AXML_STRING_BYTES {
                return None;
            }
            let end = p.checked_add(byte_len)?;
            let bytes = self.chunk.get(p..end)?;
            Some(String::from_utf8_lossy(bytes).into_owned())
        } else {
            let mut char_len = u16_le(self.chunk, p)? as usize;
            p = p.checked_add(2)?;
            if (char_len & 0x8000) != 0 {
                let low = u16_le(self.chunk, p)? as usize;
                p = p.checked_add(2)?;
                char_len = ((char_len & 0x7fff) << 16) | low;
            }
            let byte_len = char_len.checked_mul(2)?;
            if byte_len > MAX_AXML_STRING_BYTES {
                return None;
            }
            let end = p.checked_add(byte_len)?;
            let bytes = self.chunk.get(p..end)?;
            let units: Vec<u16> = bytes
                .as_chunks::<2>()
                .0
                .iter()
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .collect();
            Some(String::from_utf16_lossy(&units))
        }
    }
}

fn read_utf8_pool_len(buf: &[u8], pos: &mut usize) -> Option<usize> {
    let first = *buf.get(*pos)? as usize;
    *pos += 1;
    if (first & 0x80) != 0 {
        let second = *buf.get(*pos)? as usize;
        *pos += 1;
        Some(((first & 0x7f) << 8) | second)
    } else {
        Some(first)
    }
}

/// Parse the APK Signing Block (`apk[signing_block_offset .. cd_offset]`) and
/// return EVERY signer across ALL present APK Signature Scheme v2, v3, and
/// v3.1 blocks.
///
/// Android 9+ (including Fire OS 7 and 8) verifies v3 before v2, and Android
/// 13+ verifies v3.1 before v3, while older releases verify v2. Because the
/// APK Signing Block itself is outside the content digest, ignoring v3/v3.1
/// whenever v2 is present would let a rogue v3/v3.1 block shadow a pinned v2
/// signer. Rejecting duplicate scheme IDs and returning signers from every
/// present scheme guarantees every scheme Android could accept is pinned and
/// cryptographically verified.
pub fn parse_signing_block_signers(block: &[u8]) -> Result<Vec<ParsedSigner>, ApkVerifyError> {
    if block.len() < 32 {
        return Err(ApkVerifyError::MissingSignature);
    }
    let size_start = u64_le(block, 0).ok_or(ApkVerifyError::MissingSignature)?;
    let size_end = u64_le(block, block.len() - 24).ok_or(ApkVerifyError::MissingSignature)?;
    if size_start != size_end || size_start.checked_add(8) != Some(block.len() as u64) {
        return Err(ApkVerifyError::InvalidApk(
            "APK Signing Block size fields do not match".into(),
        ));
    }
    if block.get(block.len() - 16..) != Some(APK_SIG_BLOCK_MAGIC.as_slice()) {
        return Err(ApkVerifyError::MissingSignature);
    }

    let pairs_end = block.len() - 24;
    let mut pos = 8usize;
    let mut v2_value: Option<&[u8]> = None;
    let mut v3_value: Option<&[u8]> = None;
    let mut v31_value: Option<&[u8]> = None;

    while pos < pairs_end {
        let pair_len = u64_le(block, pos)
            .and_then(|v| usize::try_from(v).ok())
            .ok_or_else(|| ApkVerifyError::InvalidApk("malformed signing block pair".into()))?;
        if pair_len < 4 {
            return Err(ApkVerifyError::InvalidApk(
                "signing block pair shorter than id".into(),
            ));
        }
        let id = u32_le(block, pos + 8)
            .ok_or_else(|| ApkVerifyError::InvalidApk("truncated signing block id".into()))?;
        let val_start = pos + 12;
        let pair_end = pos
            .checked_add(8)
            .and_then(|p| p.checked_add(pair_len))
            .ok_or_else(|| ApkVerifyError::InvalidApk("signing block pair overflow".into()))?;
        if pair_end > pairs_end {
            return Err(ApkVerifyError::InvalidApk(
                "signing block pair runs past block end".into(),
            ));
        }
        match id {
            APK_SIG_SCHEME_V2_ID => {
                if v2_value.is_some() {
                    return Err(ApkVerifyError::InvalidSignature(
                        "duplicate APK Signature Scheme v2 block".into(),
                    ));
                }
                v2_value = Some(&block[val_start..pair_end]);
            }
            APK_SIG_SCHEME_V3_ID => {
                if v3_value.is_some() {
                    return Err(ApkVerifyError::InvalidSignature(
                        "duplicate APK Signature Scheme v3 block".into(),
                    ));
                }
                v3_value = Some(&block[val_start..pair_end]);
            }
            APK_SIG_SCHEME_V31_ID => {
                if v31_value.is_some() {
                    return Err(ApkVerifyError::InvalidSignature(
                        "duplicate APK Signature Scheme v3.1 block".into(),
                    ));
                }
                v31_value = Some(&block[val_start..pair_end]);
            }
            _ => {}
        }
        pos = pair_end;
    }

    let mut all_signers = Vec::new();
    if let Some(v2) = v2_value {
        all_signers.extend(parse_scheme_signers(v2, false)?);
    }
    if let Some(v3) = v3_value {
        all_signers.extend(parse_scheme_signers(v3, true)?);
    }
    if let Some(v31) = v31_value {
        all_signers.extend(parse_scheme_signers(v31, true)?);
    }
    if all_signers.is_empty() {
        return Err(ApkVerifyError::MissingSignature);
    }
    Ok(all_signers)
}

fn parse_scheme_signers(value: &[u8], is_v3: bool) -> Result<Vec<ParsedSigner>, ApkVerifyError> {
    let mut outer = 0usize;
    let signers_buf = read_len_prefixed(value, &mut outer)
        .ok_or_else(|| ApkVerifyError::InvalidSignature("truncated signers list".into()))?;
    if outer != value.len() {
        return Err(ApkVerifyError::InvalidSignature(
            "trailing bytes after signers list".into(),
        ));
    }

    let mut out = Vec::new();
    let mut sp = 0usize;
    while sp < signers_buf.len() {
        let signer = read_len_prefixed(signers_buf, &mut sp)
            .ok_or_else(|| ApkVerifyError::InvalidSignature("truncated signer entry".into()))?;
        let mut p = 0usize;
        let signed_data = read_len_prefixed(signer, &mut p)
            .ok_or_else(|| ApkVerifyError::InvalidSignature("missing signed_data".into()))?;
        let outer_sdk_range = if is_v3 {
            // v3/v3.1 inserts minSDK (u32) + maxSDK (u32) between signed_data and signatures.
            let min_sdk = u32_le(signer, p)
                .ok_or_else(|| ApkVerifyError::InvalidSignature("truncated v3 minSDK".into()))?;
            let max_sdk = u32_le(signer, p + 4)
                .ok_or_else(|| ApkVerifyError::InvalidSignature("truncated v3 maxSDK".into()))?;
            if min_sdk > max_sdk {
                return Err(ApkVerifyError::InvalidSignature(
                    "invalid v3 SDK range".into(),
                ));
            }
            p = p
                .checked_add(8)
                .filter(|&end| end <= signer.len())
                .ok_or_else(|| ApkVerifyError::InvalidSignature("truncated v3 SDK range".into()))?;
            Some((min_sdk, max_sdk))
        } else {
            None
        };
        let sigs_buf = read_len_prefixed(signer, &mut p)
            .ok_or_else(|| ApkVerifyError::InvalidSignature("missing signatures".into()))?;
        let public_key = read_len_prefixed(signer, &mut p)
            .ok_or_else(|| ApkVerifyError::InvalidSignature("missing public key".into()))?;
        if p != signer.len() {
            return Err(ApkVerifyError::InvalidSignature(
                "trailing bytes inside signer entry".into(),
            ));
        }

        let mut sdp = 0usize;
        let digests_buf = read_len_prefixed(signed_data, &mut sdp)
            .ok_or_else(|| ApkVerifyError::InvalidSignature("missing digests".into()))?;
        let certs_buf = read_len_prefixed(signed_data, &mut sdp)
            .ok_or_else(|| ApkVerifyError::InvalidSignature("missing certificates".into()))?;
        if let Some((outer_min, outer_max)) = outer_sdk_range {
            let inner_min = u32_le(signed_data, sdp).ok_or_else(|| {
                ApkVerifyError::InvalidSignature("missing v3 signed_data minSDK".into())
            })?;
            let inner_max = u32_le(signed_data, sdp + 4).ok_or_else(|| {
                ApkVerifyError::InvalidSignature("missing v3 signed_data maxSDK".into())
            })?;
            sdp = sdp
                .checked_add(8)
                .filter(|&end| end <= signed_data.len())
                .ok_or_else(|| {
                    ApkVerifyError::InvalidSignature("truncated v3 signed_data SDK range".into())
                })?;
            if inner_min != outer_min || inner_max != outer_max {
                return Err(ApkVerifyError::InvalidSignature(
                    "v3 SDK range does not match signed_data".into(),
                ));
            }
        }
        let _additional_attrs = read_len_prefixed(signed_data, &mut sdp).ok_or_else(|| {
            ApkVerifyError::InvalidSignature("missing additional_attributes".into())
        })?;
        // Android's V2SchemeSigner appends a 4th empty length-prefixed field
        // (`new byte[0]`, encoded as 4 zero bytes) after additional_attributes
        // in v2 signedData. Accept that exact encoding for v2 while still
        // rejecting any non-empty 4th element or trailing bytes (and all
        // trailing bytes for v3/v3.1).
        let trailing = &signed_data[sdp..];
        let trailing_ok =
            trailing.is_empty() || (outer_sdk_range.is_none() && trailing == [0, 0, 0, 0]);
        if !trailing_ok {
            return Err(ApkVerifyError::InvalidSignature(
                "trailing bytes inside signed_data".into(),
            ));
        }

        let mut digests = Vec::new();
        let mut dp = 0usize;
        while dp < digests_buf.len() {
            let entry = read_len_prefixed(digests_buf, &mut dp)
                .ok_or_else(|| ApkVerifyError::InvalidSignature("truncated digest".into()))?;
            let alg = u32_le(entry, 0)
                .ok_or_else(|| ApkVerifyError::InvalidSignature("missing digest alg".into()))?;
            let mut ep = 4usize;
            let digest = read_len_prefixed(entry, &mut ep)
                .ok_or_else(|| ApkVerifyError::InvalidSignature("missing digest bytes".into()))?;
            if ep != entry.len() {
                return Err(ApkVerifyError::InvalidSignature(
                    "trailing bytes inside digest entry".into(),
                ));
            }
            digests.push((alg, digest.to_vec()));
        }

        let mut certificates = Vec::new();
        let mut cp = 0usize;
        while cp < certs_buf.len() {
            let cert = read_len_prefixed(certs_buf, &mut cp)
                .ok_or_else(|| ApkVerifyError::InvalidSignature("truncated certificate".into()))?;
            certificates.push(cert.to_vec());
        }

        let mut signatures = Vec::new();
        let mut sgp = 0usize;
        while sgp < sigs_buf.len() {
            let entry = read_len_prefixed(sigs_buf, &mut sgp)
                .ok_or_else(|| ApkVerifyError::InvalidSignature("truncated signature".into()))?;
            let alg = u32_le(entry, 0)
                .ok_or_else(|| ApkVerifyError::InvalidSignature("missing signature alg".into()))?;
            let mut ep = 4usize;
            let sig = read_len_prefixed(entry, &mut ep).ok_or_else(|| {
                ApkVerifyError::InvalidSignature("missing signature bytes".into())
            })?;
            if ep != entry.len() {
                return Err(ApkVerifyError::InvalidSignature(
                    "trailing bytes inside signature entry".into(),
                ));
            }
            signatures.push((alg, sig.to_vec()));
        }

        if digests.is_empty() || certificates.is_empty() || signatures.is_empty() {
            return Err(ApkVerifyError::InvalidSignature(
                "signer is missing digests, certificates, or signatures".into(),
            ));
        }

        out.push(ParsedSigner {
            signed_data: signed_data.to_vec(),
            digests,
            certificates,
            signatures,
            public_key: public_key.to_vec(),
        });
    }

    if out.is_empty() {
        return Err(ApkVerifyError::MissingSignature);
    }
    Ok(out)
}

/// Pure incremental builder for APK Signature Scheme v2/v3 chunked SHA-256 and
/// SHA-512 content digests. Call [`feed_section_chunk`] across each 1 MiB slice
/// of the three signed sections in order (ZIP contents, Central Directory,
/// EOCD with `cd_offset` set to `signing_block_offset`).
#[derive(Default)]
pub struct ChunkedDigestBuilder {
    sha256_chunks: Vec<[u8; 32]>,
    sha512_chunks: Vec<[u8; 64]>,
}

impl ChunkedDigestBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    /// Feed a slice of one APK section. Slices longer than [`V2_CHUNK_BYTES`]
    /// are split into 1 MiB chunks automatically.
    pub fn feed_section(&mut self, bytes: &[u8]) {
        for chunk in bytes.chunks(V2_CHUNK_BYTES) {
            self.feed_chunk(chunk);
        }
    }

    /// Feed one exact chunk (at most [`V2_CHUNK_BYTES`]) of a section.
    pub fn feed_chunk(&mut self, chunk: &[u8]) {
        let len_le = (chunk.len() as u32).to_le_bytes();

        let mut h256 = Sha256::new();
        h256.update([0xa5]);
        h256.update(len_le);
        h256.update(chunk);
        self.sha256_chunks.push(h256.finalize().into());

        let mut h512 = Sha512::new();
        h512.update([0xa5]);
        h512.update(len_le);
        h512.update(chunk);
        self.sha512_chunks.push(h512.finalize().into());
    }

    /// Finalize both top-level chunked digests.
    pub fn finalize(self) -> ApkContentDigests {
        let count_le = (self.sha256_chunks.len() as u32).to_le_bytes();

        let mut top256 = Sha256::new();
        top256.update([0x5a]);
        top256.update(count_le);
        for c in &self.sha256_chunks {
            top256.update(c);
        }

        let mut top512 = Sha512::new();
        top512.update([0x5a]);
        top512.update(count_le);
        for c in &self.sha512_chunks {
            top512.update(c);
        }

        ApkContentDigests {
            sha256: top256.finalize().into(),
            sha512: top512.finalize().into(),
        }
    }
}

/// Copy `eocd` and replace its 4-byte Central Directory offset field (offset
/// 16) with `signing_block_offset`, as APK Signature Scheme v2/v3 requires.
pub fn patch_eocd_for_v2_digest(
    eocd: &[u8],
    signing_block_offset: u64,
) -> Result<Vec<u8>, ApkVerifyError> {
    if eocd.len() < 22 {
        return Err(ApkVerifyError::InvalidApk("truncated EOCD".into()));
    }
    let offset_u32 = u32::try_from(signing_block_offset)
        .map_err(|_| ApkVerifyError::InvalidApk("signing block offset exceeds 4 GiB".into()))?;
    let mut patched = eocd.to_vec();
    patched[16..20].copy_from_slice(&offset_u32.to_le_bytes());
    Ok(patched)
}

/// Extract the raw DER-encoded `SubjectPublicKeyInfo` TLV from a DER-encoded
/// X.509 certificate.
fn extract_cert_spki(cert_der: &[u8]) -> Option<&[u8]> {
    let (cert_tag, cert_val, cert_end) = read_der_tlv(cert_der, 0)?;
    if cert_tag != 0x30 || cert_end != cert_der.len() {
        return None;
    }
    let (tbs_tag, tbs_val, _) = read_der_tlv(cert_val, 0)?;
    if tbs_tag != 0x30 {
        return None;
    }
    let mut pos = 0usize;
    let (first_tag, _, next) = read_der_tlv(tbs_val, pos)?;
    if first_tag == 0xa0 {
        // Optional explicit [0] version.
        pos = next;
    }
    // Skip serialNumber, signature, issuer, validity, subject.
    for _ in 0..5 {
        let (_, _, next) = read_der_tlv(tbs_val, pos)?;
        pos = next;
    }
    let spki_start = pos;
    let (spki_tag, _, spki_end) = read_der_tlv(tbs_val, spki_start)?;
    if spki_tag != 0x30 {
        return None;
    }
    tbs_val.get(spki_start..spki_end)
}

fn read_der_tlv(buf: &[u8], at: usize) -> Option<(u8, &[u8], usize)> {
    let tag = *buf.get(at)?;
    let first_len = *buf.get(at + 1)?;
    let (len, val_start) = if (first_len & 0x80) == 0 {
        (first_len as usize, at + 2)
    } else {
        let n = (first_len & 0x7f) as usize;
        if n == 0 || n > 4 {
            return None;
        }
        let len_bytes = buf.get(at + 2..at + 2 + n)?;
        let mut len = 0usize;
        for &b in len_bytes {
            len = (len << 8) | (b as usize);
        }
        (len, at + 2 + n)
    };
    let val_end = val_start.checked_add(len)?;
    let val = buf.get(val_start..val_end)?;
    Some((tag, val, val_end))
}

fn hex_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

/// Cryptographically verify every signer in `signers` against `content_digests`
/// and confirm every signer's leaf certificate SHA-256 digest is pinned in
/// `allowed_signers`.
pub fn verify_signers(
    signers: &[ParsedSigner],
    content_digests: &ApkContentDigests,
    expected_package: &str,
    allowed_signers: &[String],
) -> Result<String, ApkVerifyError> {
    if signers.is_empty() {
        return Err(ApkVerifyError::MissingSignature);
    }
    let normalized_allowed: Vec<String> = allowed_signers
        .iter()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        .collect();
    if normalized_allowed.is_empty() {
        return Err(ApkVerifyError::InvalidSignature(
            "no pinned signing certificate configured for this launcher".into(),
        ));
    }

    let mut first_verified_digest = None;

    for signer in signers {
        let leaf_cert = signer
            .certificates
            .first()
            .ok_or_else(|| ApkVerifyError::InvalidSignature("signer has no certificate".into()))?;
        let cert_sha256 = hex_lower(&Sha256::digest(leaf_cert));
        if !normalized_allowed.iter().any(|a| a == &cert_sha256) {
            return Err(ApkVerifyError::SignerMismatch {
                expected_package: expected_package.to_string(),
                actual: cert_sha256,
            });
        }

        let cert_spki = extract_cert_spki(leaf_cert).ok_or_else(|| {
            ApkVerifyError::InvalidSignature("unreadable X.509 certificate".into())
        })?;
        if cert_spki != signer.public_key.as_slice() {
            return Err(ApkVerifyError::InvalidSignature(
                "signer public key does not match certificate".into(),
            ));
        }

        let rsa_key = RsaPublicKey::from_public_key_der(&signer.public_key).map_err(|_| {
            ApkVerifyError::InvalidSignature("unsupported or invalid RSA public key".into())
        })?;

        let mut verified_algs = Vec::new();
        for &(alg, ref sig) in &signer.signatures {
            let ok = match alg {
                SIG_RSA_PKCS1_SHA256 => {
                    let digest = Sha256::digest(&signer.signed_data);
                    rsa_key
                        .verify(Pkcs1v15Sign::new::<Sha256>(), &digest, sig)
                        .is_ok()
                }
                SIG_RSA_PKCS1_SHA512 => {
                    let digest = Sha512::digest(&signer.signed_data);
                    rsa_key
                        .verify(Pkcs1v15Sign::new::<Sha512>(), &digest, sig)
                        .is_ok()
                }
                SIG_RSA_PSS_SHA256 => {
                    let digest = Sha256::digest(&signer.signed_data);
                    rsa_key
                        .verify(Pss::new_with_salt::<Sha256>(32), &digest, sig)
                        .is_ok()
                }
                SIG_RSA_PSS_SHA512 => {
                    let digest = Sha512::digest(&signer.signed_data);
                    rsa_key
                        .verify(Pss::new_with_salt::<Sha512>(64), &digest, sig)
                        .is_ok()
                }
                _ => continue,
            };
            if !ok {
                return Err(ApkVerifyError::InvalidSignature(format!(
                    "signature verification failed for algorithm 0x{alg:04x}"
                )));
            }
            verified_algs.push(alg);
        }
        if verified_algs.is_empty() {
            return Err(ApkVerifyError::InvalidSignature(
                "no supported RSA signature algorithm found".into(),
            ));
        }

        for alg in verified_algs {
            let expected_digest: &[u8] = match alg {
                SIG_RSA_PKCS1_SHA256 | SIG_RSA_PSS_SHA256 => &content_digests.sha256,
                SIG_RSA_PKCS1_SHA512 | SIG_RSA_PSS_SHA512 => &content_digests.sha512,
                _ => unreachable!(),
            };
            let mut matching_digests = signer
                .digests
                .iter()
                .filter(|(d_alg, _)| *d_alg == alg)
                .map(|(_, d)| d.as_slice());
            let first = matching_digests.next();
            let duplicate = matching_digests.next().is_some();
            if duplicate || first != Some(expected_digest) {
                return Err(ApkVerifyError::InvalidSignature(
                    "APK contents do not match signed digest".into(),
                ));
            }
        }

        if first_verified_digest.is_none() {
            first_verified_digest = Some(cert_sha256);
        }
    }

    first_verified_digest.ok_or(ApkVerifyError::MissingSignature)
}

/// Pure end-to-end verification of an in-memory APK byte slice.
pub fn verify_apk_bytes(
    apk: &[u8],
    expected_package: &str,
    allowed_signers: &[String],
) -> Result<VerifiedApk, ApkVerifyError> {
    let file_len = apk.len() as u64;
    let tail_len = (super::apk_abis::EOCD_SEARCH_BYTES + 20).min(file_len) as usize;
    let tail = &apk[apk.len() - tail_len..];
    let (cd_offset, cd_size, eocd_offset) = find_eocd_offset(tail, file_len)
        .ok_or_else(|| ApkVerifyError::InvalidApk("missing ZIP end-of-central-directory".into()))?;
    if cd_offset < 24 {
        return Err(ApkVerifyError::MissingSignature);
    }
    let footer = apk
        .get(cd_offset as usize - 24..cd_offset as usize)
        .ok_or(ApkVerifyError::MissingSignature)?;
    let layout = parse_signing_block_footer(footer, cd_offset, cd_size, eocd_offset)?;

    let block = apk
        .get(layout.signing_block_offset as usize..layout.cd_offset as usize)
        .ok_or_else(|| ApkVerifyError::InvalidApk("truncated signing block".into()))?;
    let signers = parse_signing_block_signers(block)?;

    let eocd_patched =
        patch_eocd_for_v2_digest(&apk[eocd_offset as usize..], layout.signing_block_offset)?;
    let mut hasher = ChunkedDigestBuilder::new();
    hasher.feed_section(&apk[..layout.signing_block_offset as usize]);
    hasher.feed_section(&apk[cd_offset as usize..eocd_offset as usize]);
    hasher.feed_section(&eocd_patched);
    let content_digests = hasher.finalize();

    let signer_sha256 = verify_signers(
        &signers,
        &content_digests,
        expected_package,
        allowed_signers,
    )?;

    let cd = apk
        .get(cd_offset as usize..(cd_offset + cd_size) as usize)
        .ok_or_else(|| ApkVerifyError::InvalidApk("truncated central directory".into()))?;
    let entry =
        find_zip_entry(cd, "AndroidManifest.xml").ok_or(ApkVerifyError::ManifestUnreadable)?;
    if entry.local_header_offset >= layout.signing_block_offset {
        return Err(ApkVerifyError::InvalidApk(
            "AndroidManifest.xml lies outside signed ZIP contents".into(),
        ));
    }
    let local_slice = apk
        .get(entry.local_header_offset as usize..layout.signing_block_offset as usize)
        .ok_or(ApkVerifyError::ManifestUnreadable)?;
    let manifest_bytes = extract_zip_entry_payload(local_slice, &entry, "AndroidManifest.xml")?;
    let package =
        parse_manifest_package_id(&manifest_bytes).ok_or(ApkVerifyError::ManifestUnreadable)?;

    if package != expected_package {
        return Err(ApkVerifyError::PackageMismatch {
            expected: expected_package.to_string(),
            actual: package,
        });
    }

    Ok(VerifiedApk {
        package,
        signer_sha256,
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use rsa::pkcs8::EncodePublicKey;
    use rsa::RsaPrivateKey;

    /// Build a minimal valid APK Signature Scheme v2 signed APK for tests in
    /// other modules, returning `(apk_bytes, leaf_cert_sha256_hex)`.
    pub(crate) fn build_test_signed_apk(package: &str) -> (Vec<u8>, String) {
        let mut rng = rsa::rand_core::OsRng;
        let key = RsaPrivateKey::new(&mut rng, 1024).unwrap();
        let (apk, hashes) = build_signed_apk(package, &[&key]);
        (apk, hashes.into_iter().next().unwrap())
    }

    fn lp(data: &[u8]) -> Vec<u8> {
        let mut out = (data.len() as u32).to_le_bytes().to_vec();
        out.extend_from_slice(data);
        out
    }

    fn der_tlv(tag: u8, content: &[u8]) -> Vec<u8> {
        let mut out = vec![tag];
        if content.len() < 0x80 {
            out.push(content.len() as u8);
        } else if content.len() <= 0xff {
            out.push(0x81);
            out.push(content.len() as u8);
        } else {
            out.push(0x82);
            out.extend_from_slice(&(content.len() as u16).to_be_bytes());
        }
        out.extend_from_slice(content);
        out
    }

    /// Minimal DER X.509 certificate wrapping `spki_der`.
    fn fake_cert_with_spki(spki_der: &[u8]) -> Vec<u8> {
        let mut tbs = Vec::new();
        tbs.extend_from_slice(&der_tlv(0xa0, &der_tlv(0x02, &[2]))); // v3
        tbs.extend_from_slice(&der_tlv(0x02, &[1])); // serial
        tbs.extend_from_slice(&der_tlv(0x30, &[])); // sig alg
        tbs.extend_from_slice(&der_tlv(0x30, &[])); // issuer
        tbs.extend_from_slice(&der_tlv(0x30, &[])); // validity
        tbs.extend_from_slice(&der_tlv(0x30, &[])); // subject
        tbs.extend_from_slice(spki_der); // subjectPublicKeyInfo
        let mut cert = der_tlv(0x30, &tbs);
        cert.extend_from_slice(&der_tlv(0x30, &[])); // signatureAlgorithm
        cert.extend_from_slice(&der_tlv(0x03, &[0])); // signatureValue
        der_tlv(0x30, &cert)
    }

    /// Minimal valid binary AXML containing `<manifest package="<pkg>">`.
    fn minimal_axml(package: &str) -> Vec<u8> {
        let strings = ["manifest", "package", package];
        let mut pool_data = Vec::new();
        let mut offsets = Vec::new();
        for s in strings {
            offsets.push(pool_data.len() as u32);
            let b = s.as_bytes();
            pool_data.push(b.len() as u8); // utf16 len
            pool_data.push(b.len() as u8); // utf8 len
            pool_data.extend_from_slice(b);
            pool_data.push(0);
        }
        while pool_data.len() % 4 != 0 {
            pool_data.push(0);
        }
        let header_size: u16 = 28;
        let strings_start = header_size as u32 + (strings.len() as u32) * 4;
        let pool_size = strings_start + pool_data.len() as u32;
        let mut pool = Vec::new();
        pool.extend_from_slice(&0x0001u16.to_le_bytes());
        pool.extend_from_slice(&header_size.to_le_bytes());
        pool.extend_from_slice(&pool_size.to_le_bytes());
        pool.extend_from_slice(&(strings.len() as u32).to_le_bytes());
        pool.extend_from_slice(&0u32.to_le_bytes()); // styleCount
        pool.extend_from_slice(&(1u32 << 8).to_le_bytes()); // UTF8_FLAG
        pool.extend_from_slice(&strings_start.to_le_bytes());
        pool.extend_from_slice(&0u32.to_le_bytes()); // stylesStart
        for off in offsets {
            pool.extend_from_slice(&off.to_le_bytes());
        }
        pool.extend_from_slice(&pool_data);

        // RES_XML_START_ELEMENT_TYPE: 16-byte header + 20-byte ext + 20-byte attr
        let mut elem = Vec::new();
        elem.extend_from_slice(&0x0102u16.to_le_bytes());
        elem.extend_from_slice(&16u16.to_le_bytes());
        elem.extend_from_slice(&56u32.to_le_bytes());
        elem.extend_from_slice(&1u32.to_le_bytes()); // lineNumber
        elem.extend_from_slice(&u32::MAX.to_le_bytes()); // comment
        elem.extend_from_slice(&u32::MAX.to_le_bytes()); // ns
        elem.extend_from_slice(&0u32.to_le_bytes()); // name = "manifest"
        elem.extend_from_slice(&20u16.to_le_bytes()); // attrStart
        elem.extend_from_slice(&20u16.to_le_bytes()); // attrSize
        elem.extend_from_slice(&1u16.to_le_bytes()); // attrCount
        elem.extend_from_slice(&0u16.to_le_bytes()); // idIndex
        elem.extend_from_slice(&0u16.to_le_bytes()); // classIndex
        elem.extend_from_slice(&0u16.to_le_bytes()); // styleIndex
                                                     // attribute: ns=-1, name=1 ("package"), rawValue=2 (pkg), tvSize=8, res0=0, type=3, data=2
        elem.extend_from_slice(&u32::MAX.to_le_bytes());
        elem.extend_from_slice(&1u32.to_le_bytes());
        elem.extend_from_slice(&2u32.to_le_bytes());
        elem.extend_from_slice(&8u16.to_le_bytes());
        elem.push(0);
        elem.push(3);
        elem.extend_from_slice(&2u32.to_le_bytes());

        let total = 8 + pool.len() + elem.len();
        let mut axml = Vec::new();
        axml.extend_from_slice(&0x0003u16.to_le_bytes());
        axml.extend_from_slice(&8u16.to_le_bytes());
        axml.extend_from_slice(&(total as u32).to_le_bytes());
        axml.extend_from_slice(&pool);
        axml.extend_from_slice(&elem);
        axml
    }

    /// Build a stored ZIP containing `AndroidManifest.xml` and sign it with
    /// APK Signature Scheme v2 using `keys`.
    fn build_signed_apk(package: &str, keys: &[&RsaPrivateKey]) -> (Vec<u8>, Vec<String>) {
        let manifest = minimal_axml(package);
        let name = b"AndroidManifest.xml";

        let mut zip_contents = Vec::new();
        zip_contents.extend_from_slice(&LOCAL_FILE_HEADER_SIG);
        zip_contents.extend_from_slice(&[0; 14]);
        zip_contents.extend_from_slice(&(manifest.len() as u32).to_le_bytes());
        zip_contents.extend_from_slice(&(manifest.len() as u32).to_le_bytes());
        zip_contents.extend_from_slice(&(name.len() as u16).to_le_bytes());
        zip_contents.extend_from_slice(&0u16.to_le_bytes());
        zip_contents.extend_from_slice(name);
        zip_contents.extend_from_slice(&manifest);

        let mut cd = Vec::new();
        cd.extend_from_slice(&CENTRAL_ENTRY_SIG);
        cd.extend_from_slice(&[0; 16]);
        cd.extend_from_slice(&(manifest.len() as u32).to_le_bytes());
        cd.extend_from_slice(&(manifest.len() as u32).to_le_bytes());
        cd.extend_from_slice(&(name.len() as u16).to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&[0; 8]);
        cd.extend_from_slice(&0u32.to_le_bytes());
        cd.extend_from_slice(name);

        let make_eocd = |cd_off: u32| {
            let mut eocd = Vec::new();
            eocd.extend_from_slice(&[0x50, 0x4b, 0x05, 0x06]);
            eocd.extend_from_slice(&[0; 4]);
            eocd.extend_from_slice(&1u16.to_le_bytes());
            eocd.extend_from_slice(&1u16.to_le_bytes());
            eocd.extend_from_slice(&(cd.len() as u32).to_le_bytes());
            eocd.extend_from_slice(&cd_off.to_le_bytes());
            eocd.extend_from_slice(&0u16.to_le_bytes());
            eocd
        };

        let signing_block_offset = zip_contents.len() as u32;
        let patched_eocd = make_eocd(signing_block_offset);

        let mut hasher = ChunkedDigestBuilder::new();
        hasher.feed_section(&zip_contents);
        hasher.feed_section(&cd);
        hasher.feed_section(&patched_eocd);
        let content_digests = hasher.finalize();

        let mut signers_inner = Vec::new();
        let mut cert_hashes = Vec::new();
        for key in keys {
            let spki = key.to_public_key().to_public_key_der().unwrap();
            let cert = fake_cert_with_spki(spki.as_bytes());
            cert_hashes.push(hex_lower(&Sha256::digest(&cert)));

            let mut digest_entry = SIG_RSA_PKCS1_SHA256.to_le_bytes().to_vec();
            digest_entry.extend_from_slice(&lp(&content_digests.sha256));
            let digests_field = lp(&lp(&digest_entry));
            let certs_field = lp(&lp(&cert));
            let attrs_field = lp(&[]);

            let mut signed_data = Vec::new();
            signed_data.extend_from_slice(&digests_field);
            signed_data.extend_from_slice(&certs_field);
            signed_data.extend_from_slice(&attrs_field);

            let sd_digest = Sha256::digest(&signed_data);
            let sig = key.sign(Pkcs1v15Sign::new::<Sha256>(), &sd_digest).unwrap();
            let mut sig_entry = SIG_RSA_PKCS1_SHA256.to_le_bytes().to_vec();
            sig_entry.extend_from_slice(&lp(&sig));

            let mut signer = Vec::new();
            signer.extend_from_slice(&lp(&signed_data));
            signer.extend_from_slice(&lp(&lp(&sig_entry)));
            signer.extend_from_slice(&lp(spki.as_bytes()));
            signers_inner.extend_from_slice(&lp(&signer));
        }

        let v2_val = lp(&signers_inner);
        let pair_len = (4 + v2_val.len()) as u64;
        let mut pair = Vec::new();
        pair.extend_from_slice(&pair_len.to_le_bytes());
        pair.extend_from_slice(&APK_SIG_SCHEME_V2_ID.to_le_bytes());
        pair.extend_from_slice(&v2_val);

        let size_of_block = (pair.len() + 24) as u64;
        let mut block = Vec::new();
        block.extend_from_slice(&size_of_block.to_le_bytes());
        block.extend_from_slice(&pair);
        block.extend_from_slice(&size_of_block.to_le_bytes());
        block.extend_from_slice(APK_SIG_BLOCK_MAGIC);

        let final_cd_offset = (zip_contents.len() + block.len()) as u32;
        let final_eocd = make_eocd(final_cd_offset);

        let mut apk = zip_contents;
        apk.extend_from_slice(&block);
        apk.extend_from_slice(&cd);
        apk.extend_from_slice(&final_eocd);
        (apk, cert_hashes)
    }

    #[test]
    fn valid_v2_signed_apk_passes_package_and_signer_checks() {
        let mut rng = rsa::rand_core::OsRng;
        let key = RsaPrivateKey::new(&mut rng, 1024).unwrap();
        let (apk, hashes) = build_signed_apk("com.spocky.projengmenu", &[&key]);

        let verified = verify_apk_bytes(&apk, "com.spocky.projengmenu", &hashes).unwrap();
        assert_eq!(verified.package, "com.spocky.projengmenu");
        assert_eq!(verified.signer_sha256, hashes[0]);
    }

    #[test]
    fn signer_mismatch_and_unpinned_second_signer_are_refused() {
        let mut rng = rsa::rand_core::OsRng;
        let good = RsaPrivateKey::new(&mut rng, 1024).unwrap();
        let rogue = RsaPrivateKey::new(&mut rng, 1024).unwrap();

        let (apk_rogue, rogue_hashes) = build_signed_apk("com.spocky.projengmenu", &[&rogue]);
        let pinned = vec!["a".repeat(64)];
        let err = verify_apk_bytes(&apk_rogue, "com.spocky.projengmenu", &pinned).unwrap_err();
        assert_eq!(
            err,
            ApkVerifyError::SignerMismatch {
                expected_package: "com.spocky.projengmenu".into(),
                actual: rogue_hashes[0].clone(),
            }
        );

        // Two signers where only one is pinned must still be refused.
        let (apk_both, both_hashes) = build_signed_apk("com.spocky.projengmenu", &[&good, &rogue]);
        let only_good = vec![both_hashes[0].clone()];
        let err = verify_apk_bytes(&apk_both, "com.spocky.projengmenu", &only_good).unwrap_err();
        assert!(matches!(err, ApkVerifyError::SignerMismatch { .. }));
    }

    #[test]
    fn package_mismatch_and_tampered_bytes_are_refused() {
        let mut rng = rsa::rand_core::OsRng;
        let key = RsaPrivateKey::new(&mut rng, 1024).unwrap();

        let (wrong_pkg_apk, hashes) = build_signed_apk("com.evil.impostor", &[&key]);
        let err = verify_apk_bytes(&wrong_pkg_apk, "com.spocky.projengmenu", &hashes).unwrap_err();
        assert_eq!(
            err,
            ApkVerifyError::PackageMismatch {
                expected: "com.spocky.projengmenu".into(),
                actual: "com.evil.impostor".into(),
            }
        );

        let (mut tampered, hashes) = build_signed_apk("com.spocky.projengmenu", &[&key]);
        tampered[40] ^= 0xff;
        let err = verify_apk_bytes(&tampered, "com.spocky.projengmenu", &hashes).unwrap_err();
        assert!(matches!(err, ApkVerifyError::InvalidSignature(_)));
    }

    #[test]
    fn non_zip_or_unsigned_apk_is_refused() {
        let pinned = vec!["a".repeat(64)];
        assert!(matches!(
            verify_apk_bytes(b"not an apk", "com.spocky.projengmenu", &pinned),
            Err(ApkVerifyError::InvalidApk(_))
        ));
    }

    /// The signing certificate of the official Projectivy Launcher 4.74 APK
    /// (`ProjectivyLauncher-4.74-c101-xda-release.apk` from
    /// github.com/spocky/miproja1, APK SHA-256 754b13d8…09fc), extracted with
    /// `keytool -printcert -rfc -jarfile` and converted to DER.
    const PROJECTIVY_CERT: &[u8] = include_bytes!("fixtures/projectivy-signer-4.74.der");
    const PROJECTIVY_CERT_SHA256: &str =
        "f6697bf4082ee97511e4de07863193884a015b7ab5860430321bda1042b0aadd";
    /// `apksigner`'s "public key SHA-256 digest" for the same signer.
    const PROJECTIVY_KEY_SHA256: &str =
        "d867e2e4bad576e2b33a4c77aca81e9337b06872146c7f3c5d6eb92cd34a68b4";

    #[test]
    fn real_projectivy_certificate_matches_the_pin_and_its_key() {
        use rsa::pkcs8::DecodePublicKey;
        assert_eq!(
            hex_lower(&Sha256::digest(PROJECTIVY_CERT)),
            PROJECTIVY_CERT_SHA256
        );
        let spki = extract_cert_spki(PROJECTIVY_CERT).expect("real X.509 certificate parses");
        assert_eq!(hex_lower(&Sha256::digest(spki)), PROJECTIVY_KEY_SHA256);
        RsaPublicKey::from_public_key_der(spki).expect("RSA public key parses");

        // A signer carrying the real certificate and key passes the pin
        // (uppercase pins are normalized) and the certificate/key match, and
        // is then refused only because this signature is not real.
        let signer = ParsedSigner {
            signed_data: b"not the real signed data".to_vec(),
            digests: vec![(SIG_RSA_PKCS1_SHA256, vec![0; 32])],
            certificates: vec![PROJECTIVY_CERT.to_vec()],
            signatures: vec![(SIG_RSA_PKCS1_SHA256, vec![0; 256])],
            public_key: spki.to_vec(),
        };
        let digests = ApkContentDigests {
            sha256: [0; 32],
            sha512: [0; 64],
        };
        let pinned = vec![PROJECTIVY_CERT_SHA256.to_ascii_uppercase()];
        let err = verify_signers(
            std::slice::from_ref(&signer),
            &digests,
            "com.spocky.projengmenu",
            &pinned,
        )
        .unwrap_err();
        assert!(
            matches!(&err, ApkVerifyError::InvalidSignature(m) if m.contains("signature verification failed")),
            "{err:?}"
        );

        // Another pin: refused as a signer mismatch naming the real digest.
        let err = verify_signers(
            std::slice::from_ref(&signer),
            &digests,
            "com.spocky.projengmenu",
            &["0".repeat(64)],
        )
        .unwrap_err();
        assert_eq!(
            err,
            ApkVerifyError::SignerMismatch {
                expected_package: "com.spocky.projengmenu".into(),
                actual: PROJECTIVY_CERT_SHA256.into(),
            }
        );

        // The real certificate with some other key: refused before any
        // signature check.
        let mut rng = rsa::rand_core::OsRng;
        let other = RsaPrivateKey::new(&mut rng, 1024).unwrap();
        let mut swapped = signer;
        swapped.public_key = other
            .to_public_key()
            .to_public_key_der()
            .unwrap()
            .as_bytes()
            .to_vec();
        let err =
            verify_signers(&[swapped], &digests, "com.spocky.projengmenu", &pinned).unwrap_err();
        assert!(
            matches!(&err, ApkVerifyError::InvalidSignature(m) if m.contains("does not match certificate")),
            "{err:?}"
        );
    }

    /// A real APK signed by `apksigner` (build-tools 36.0.0) with APK Signature
    /// Scheme v3 only (`--v1-signing-enabled false --v2-signing-enabled false
    /// --v3-signing-enabled true`), from an `aapt2 link` manifest for
    /// `com.example.v3fixture` and a throwaway RSA 2048 test key. Named
    /// `.apkfixture` because the repo ignores `*.apk`.
    const V3_ONLY_APK: &[u8] = include_bytes!("fixtures/v3-only-signed.apkfixture");
    const V3_FIXTURE_CERT_SHA256: &str =
        "ea40c9b5dc7aa42bd9ec7e2c70f1fa02e5c8c199c7019c116c2328cf81a0aae2";

    #[test]
    fn real_v3_only_signed_apk_verifies_through_the_v3_path() {
        let pinned = vec![V3_FIXTURE_CERT_SHA256.to_string()];
        let verified = verify_apk_bytes(V3_ONLY_APK, "com.example.v3fixture", &pinned).unwrap();
        assert_eq!(verified.package, "com.example.v3fixture");
        assert_eq!(verified.signer_sha256, V3_FIXTURE_CERT_SHA256);

        let err = verify_apk_bytes(V3_ONLY_APK, "com.spocky.projengmenu", &pinned).unwrap_err();
        assert_eq!(
            err,
            ApkVerifyError::PackageMismatch {
                expected: "com.spocky.projengmenu".into(),
                actual: "com.example.v3fixture".into(),
            }
        );
        let err = verify_apk_bytes(
            V3_ONLY_APK,
            "com.example.v3fixture",
            &[PROJECTIVY_CERT_SHA256.to_string()],
        )
        .unwrap_err();
        assert!(
            matches!(err, ApkVerifyError::SignerMismatch { .. }),
            "{err:?}"
        );

        // One flipped byte inside the signed ZIP contents is refused.
        let mut tampered = V3_ONLY_APK.to_vec();
        tampered[40] ^= 0xff;
        assert!(verify_apk_bytes(&tampered, "com.example.v3fixture", &pinned).is_err());
    }

    /// Build a custom signing-block pair `(scheme_id, keys, is_v3)` over
    /// `content_digests`, returning `(pair_bytes, cert_sha256_list)`.
    fn build_scheme_pair_with_trailing(
        scheme_id: u32,
        is_v3: bool,
        keys: &[&RsaPrivateKey],
        content_digests: &ApkContentDigests,
        trailing_signed_data: &[u8],
    ) -> (Vec<u8>, Vec<String>) {
        let mut signers_inner = Vec::new();
        let mut cert_hashes = Vec::new();
        for key in keys {
            let spki = key.to_public_key().to_public_key_der().unwrap();
            let cert = fake_cert_with_spki(spki.as_bytes());
            cert_hashes.push(hex_lower(&Sha256::digest(&cert)));

            let mut digest_entry = SIG_RSA_PKCS1_SHA256.to_le_bytes().to_vec();
            digest_entry.extend_from_slice(&lp(&content_digests.sha256));
            let digests_field = lp(&lp(&digest_entry));
            let certs_field = lp(&lp(&cert));
            let attrs_field = lp(&[]);

            let mut signed_data = Vec::new();
            signed_data.extend_from_slice(&digests_field);
            signed_data.extend_from_slice(&certs_field);
            if is_v3 {
                signed_data.extend_from_slice(&28u32.to_le_bytes()); // minSDK
                signed_data.extend_from_slice(&u32::MAX.to_le_bytes()); // maxSDK
            }
            signed_data.extend_from_slice(&attrs_field);
            signed_data.extend_from_slice(trailing_signed_data);

            let sd_digest = Sha256::digest(&signed_data);
            let sig = key.sign(Pkcs1v15Sign::new::<Sha256>(), &sd_digest).unwrap();
            let mut sig_entry = SIG_RSA_PKCS1_SHA256.to_le_bytes().to_vec();
            sig_entry.extend_from_slice(&lp(&sig));

            let mut signer = Vec::new();
            signer.extend_from_slice(&lp(&signed_data));
            if is_v3 {
                signer.extend_from_slice(&28u32.to_le_bytes());
                signer.extend_from_slice(&u32::MAX.to_le_bytes());
            }
            signer.extend_from_slice(&lp(&lp(&sig_entry)));
            signer.extend_from_slice(&lp(spki.as_bytes()));
            signers_inner.extend_from_slice(&lp(&signer));
        }

        let scheme_val = lp(&signers_inner);
        let pair_len = (4 + scheme_val.len()) as u64;
        let mut pair = Vec::new();
        pair.extend_from_slice(&pair_len.to_le_bytes());
        pair.extend_from_slice(&scheme_id.to_le_bytes());
        pair.extend_from_slice(&scheme_val);
        (pair, cert_hashes)
    }

    fn build_scheme_pair(
        scheme_id: u32,
        is_v3: bool,
        keys: &[&RsaPrivateKey],
        content_digests: &ApkContentDigests,
    ) -> (Vec<u8>, Vec<String>) {
        // Mirror Android's V2SchemeSigner (4th empty length-prefixed field on v2).
        let trailing: &[u8] = if is_v3 { &[] } else { &[0, 0, 0, 0] };
        build_scheme_pair_with_trailing(scheme_id, is_v3, keys, content_digests, trailing)
    }

    fn build_apk_with_pairs(
        package: &str,
        schemes: &[(u32, bool, &[&RsaPrivateKey])],
    ) -> (Vec<u8>, Vec<Vec<String>>) {
        let manifest = minimal_axml(package);
        let name = b"AndroidManifest.xml";

        let mut zip_contents = Vec::new();
        zip_contents.extend_from_slice(&LOCAL_FILE_HEADER_SIG);
        zip_contents.extend_from_slice(&[0; 14]);
        zip_contents.extend_from_slice(&(manifest.len() as u32).to_le_bytes());
        zip_contents.extend_from_slice(&(manifest.len() as u32).to_le_bytes());
        zip_contents.extend_from_slice(&(name.len() as u16).to_le_bytes());
        zip_contents.extend_from_slice(&0u16.to_le_bytes());
        zip_contents.extend_from_slice(name);
        zip_contents.extend_from_slice(&manifest);

        let mut cd = Vec::new();
        cd.extend_from_slice(&CENTRAL_ENTRY_SIG);
        cd.extend_from_slice(&[0; 16]);
        cd.extend_from_slice(&(manifest.len() as u32).to_le_bytes());
        cd.extend_from_slice(&(manifest.len() as u32).to_le_bytes());
        cd.extend_from_slice(&(name.len() as u16).to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&[0; 8]);
        cd.extend_from_slice(&0u32.to_le_bytes());
        cd.extend_from_slice(name);

        let make_eocd = |cd_off: u32| {
            let mut eocd = Vec::new();
            eocd.extend_from_slice(&[0x50, 0x4b, 0x05, 0x06]);
            eocd.extend_from_slice(&[0; 4]);
            eocd.extend_from_slice(&1u16.to_le_bytes());
            eocd.extend_from_slice(&1u16.to_le_bytes());
            eocd.extend_from_slice(&(cd.len() as u32).to_le_bytes());
            eocd.extend_from_slice(&cd_off.to_le_bytes());
            eocd.extend_from_slice(&0u16.to_le_bytes());
            eocd
        };

        let signing_block_offset = zip_contents.len() as u32;
        let patched_eocd = make_eocd(signing_block_offset);

        let mut hasher = ChunkedDigestBuilder::new();
        hasher.feed_section(&zip_contents);
        hasher.feed_section(&cd);
        hasher.feed_section(&patched_eocd);
        let content_digests = hasher.finalize();

        let mut pairs = Vec::new();
        let mut hashes_per_scheme = Vec::new();
        for &(id, is_v3, keys) in schemes {
            let (pair, hashes) = build_scheme_pair(id, is_v3, keys, &content_digests);
            pairs.extend_from_slice(&pair);
            hashes_per_scheme.push(hashes);
        }

        let size_of_block = (pairs.len() + 24) as u64;
        let mut block = Vec::new();
        block.extend_from_slice(&size_of_block.to_le_bytes());
        block.extend_from_slice(&pairs);
        block.extend_from_slice(&size_of_block.to_le_bytes());
        block.extend_from_slice(APK_SIG_BLOCK_MAGIC);

        let final_cd_offset = (zip_contents.len() + block.len()) as u32;
        let final_eocd = make_eocd(final_cd_offset);

        let mut apk = zip_contents;
        apk.extend_from_slice(&block);
        apk.extend_from_slice(&cd);
        apk.extend_from_slice(&final_eocd);
        (apk, hashes_per_scheme)
    }

    #[test]
    fn rogue_v3_or_v31_cannot_shadow_a_pinned_v2_signature_and_duplicates_are_refused() {
        let mut rng = rsa::rand_core::OsRng;
        let good = RsaPrivateKey::new(&mut rng, 1024).unwrap();
        let rogue = RsaPrivateKey::new(&mut rng, 1024).unwrap();

        // Genuine v2 + rogue v3 -> must be refused (Android 9+/Fire OS 7-8 prefers v3).
        let (apk, hashes) = build_apk_with_pairs(
            "com.spocky.projengmenu",
            &[
                (APK_SIG_SCHEME_V2_ID, false, &[&good]),
                (APK_SIG_SCHEME_V3_ID, true, &[&rogue]),
            ],
        );
        let pinned = hashes[0].clone();
        assert!(matches!(
            verify_apk_bytes(&apk, "com.spocky.projengmenu", &pinned),
            Err(ApkVerifyError::SignerMismatch { .. })
        ));

        // Rogue v2 + genuine v3 -> must also be refused (Fire OS 6 uses v2).
        let (apk, hashes) = build_apk_with_pairs(
            "com.spocky.projengmenu",
            &[
                (APK_SIG_SCHEME_V2_ID, false, &[&rogue]),
                (APK_SIG_SCHEME_V3_ID, true, &[&good]),
            ],
        );
        let pinned = hashes[1].clone();
        assert!(matches!(
            verify_apk_bytes(&apk, "com.spocky.projengmenu", &pinned),
            Err(ApkVerifyError::SignerMismatch { .. })
        ));

        // Genuine v2 + rogue v3.1 -> must be refused.
        let (apk, hashes) = build_apk_with_pairs(
            "com.spocky.projengmenu",
            &[
                (APK_SIG_SCHEME_V2_ID, false, &[&good]),
                (APK_SIG_SCHEME_V31_ID, true, &[&rogue]),
            ],
        );
        let pinned = hashes[0].clone();
        assert!(matches!(
            verify_apk_bytes(&apk, "com.spocky.projengmenu", &pinned),
            Err(ApkVerifyError::SignerMismatch { .. })
        ));

        // Duplicate v2 pairs (rogue first, genuine second) -> must be refused.
        let (apk, hashes) = build_apk_with_pairs(
            "com.spocky.projengmenu",
            &[
                (APK_SIG_SCHEME_V2_ID, false, &[&rogue]),
                (APK_SIG_SCHEME_V2_ID, false, &[&good]),
            ],
        );
        let pinned = hashes[1].clone();
        assert!(matches!(
            verify_apk_bytes(&apk, "com.spocky.projengmenu", &pinned),
            Err(ApkVerifyError::InvalidSignature(_))
        ));

        // Genuine v2 + genuine v3 both using the pinned key -> succeeds.
        let (apk, hashes) = build_apk_with_pairs(
            "com.spocky.projengmenu",
            &[
                (APK_SIG_SCHEME_V2_ID, false, &[&good]),
                (APK_SIG_SCHEME_V3_ID, true, &[&good]),
            ],
        );
        let pinned = hashes[0].clone();
        let ok = verify_apk_bytes(&apk, "com.spocky.projengmenu", &pinned).unwrap();
        assert_eq!(ok.package, "com.spocky.projengmenu");
        assert_eq!(ok.signer_sha256, pinned[0]);
    }

    #[test]
    fn axml_aliasing_bomb_and_namespaced_or_nested_manifest_are_handled_safely() {
        // String pool with 100,000 aliased offsets all pointing to one 20 KiB UTF-8 string.
        // Lazy decoding must handle it in constant memory instead of allocating ~2 GiB.
        let big = "a".repeat(20_000);
        let mut pool_data = Vec::new();
        // UTF-8 varint lengths for 20,000 (0x4e20): high bit set -> [0xce, 0x20]
        let hi = (0x80 | ((big.len() >> 8) & 0x7f)) as u8;
        let lo = (big.len() & 0xff) as u8;
        pool_data.push(hi);
        pool_data.push(lo);
        pool_data.push(hi);
        pool_data.push(lo);
        pool_data.extend_from_slice(big.as_bytes());
        pool_data.push(0);
        while pool_data.len() % 4 != 0 {
            pool_data.push(0);
        }
        let string_count = 100_000u32;
        let header_size = 28u16;
        let strings_start = header_size as u32 + string_count * 4;
        let pool_size = strings_start + pool_data.len() as u32;
        let mut pool = Vec::new();
        pool.extend_from_slice(&0x0001u16.to_le_bytes());
        pool.extend_from_slice(&header_size.to_le_bytes());
        pool.extend_from_slice(&pool_size.to_le_bytes());
        pool.extend_from_slice(&string_count.to_le_bytes());
        pool.extend_from_slice(&0u32.to_le_bytes());
        pool.extend_from_slice(&(1u32 << 8).to_le_bytes());
        pool.extend_from_slice(&strings_start.to_le_bytes());
        pool.extend_from_slice(&0u32.to_le_bytes());
        pool.resize(strings_start as usize, 0); // all 100,000 offsets = 0
        pool.extend_from_slice(&pool_data);

        let mut axml = Vec::new();
        axml.extend_from_slice(&0x0003u16.to_le_bytes());
        axml.extend_from_slice(&8u16.to_le_bytes());
        axml.extend_from_slice(&((8 + pool.len()) as u32).to_le_bytes());
        axml.extend_from_slice(&pool);
        assert_eq!(parse_manifest_package_id(&axml), None);

        // Namespaced `package` attribute (non-empty namespace) must NOT be accepted.
        let mut namespaced = minimal_axml("com.spocky.projengmenu");
        // In minimal_axml, attribute starts 20 bytes from end; first 4 bytes are attr_ns.
        let ns_pos = namespaced.len() - 20;
        namespaced[ns_pos..ns_pos + 4].copy_from_slice(&0u32.to_le_bytes());
        assert_eq!(parse_manifest_package_id(&namespaced), None);
    }

    #[test]
    fn duplicate_manifest_in_central_directory_and_eocd_comment_edge_cases() {
        let mut rng = rsa::rand_core::OsRng;
        let key = RsaPrivateKey::new(&mut rng, 1024).unwrap();
        let (apk, _hashes) = build_signed_apk("com.spocky.projengmenu", &[&key]);
        let (cd_off, cd_size, eocd_off) = find_eocd_offset(&apk, apk.len() as u64).unwrap();
        assert_eq!(cd_off + cd_size, eocd_off);
        let cd = &apk[cd_off as usize..(cd_off + cd_size) as usize];
        // Duplicate the single AndroidManifest.xml central directory entry -> rejected.
        let mut dup_cd = cd.to_vec();
        dup_cd.extend_from_slice(cd);
        assert_eq!(find_zip_entry(&dup_cd, "AndroidManifest.xml"), None);

        // A stray EOCD signature inside a ZIP comment whose comment_len does
        // not reach EOF must be skipped so the real EOCD is found.
        let mut commented = apk[..eocd_off as usize].to_vec();
        let mut stray_comment = vec![0x50, 0x4b, 0x05, 0x06];
        stray_comment.extend_from_slice(&[0xff; 16]);
        stray_comment.extend_from_slice(&0u16.to_le_bytes());
        stray_comment.extend_from_slice(b"trailing");
        let mut eocd = apk[eocd_off as usize..].to_vec();
        eocd[20..22].copy_from_slice(&(stray_comment.len() as u16).to_le_bytes());
        commented.extend_from_slice(&eocd);
        commented.extend_from_slice(&stray_comment);
        assert_eq!(
            find_eocd_offset(&commented, commented.len() as u64),
            Some((cd_off, cd_size, eocd_off))
        );

        // An ambiguous EOCD record placed at the very end of the ZIP comment
        // (matching Android's rightmost-EOCD scan) must fail closed rather
        // than skipping past what Android's ZipUtils would select.
        let mut ambiguous = apk[..eocd_off as usize].to_vec();
        let mut eof_fake = vec![0x50, 0x4b, 0x05, 0x06];
        eof_fake.extend_from_slice(&[0x00; 16]);
        eof_fake.extend_from_slice(&0u16.to_le_bytes());
        let mut eocd2 = apk[eocd_off as usize..].to_vec();
        eocd2[20..22].copy_from_slice(&(eof_fake.len() as u16).to_le_bytes());
        ambiguous.extend_from_slice(&eocd2);
        ambiguous.extend_from_slice(&eof_fake);
        assert_eq!(find_eocd_offset(&ambiguous, ambiguous.len() as u64), None);
    }

    #[test]
    fn v2_apksig_four_field_signed_data_is_accepted_and_nonempty_or_v3_trailing_is_rejected() {
        let mut rng = rsa::rand_core::OsRng;
        let key = RsaPrivateKey::new(&mut rng, 1024).unwrap();
        let build_with = |scheme_id: u32, is_v3: bool, trailing: &[u8]| {
            let manifest = minimal_axml("com.spocky.projengmenu");
            let name = b"AndroidManifest.xml";
            let mut zip_contents = Vec::new();
            zip_contents.extend_from_slice(&LOCAL_FILE_HEADER_SIG);
            zip_contents.extend_from_slice(&[0; 14]);
            zip_contents.extend_from_slice(&(manifest.len() as u32).to_le_bytes());
            zip_contents.extend_from_slice(&(manifest.len() as u32).to_le_bytes());
            zip_contents.extend_from_slice(&(name.len() as u16).to_le_bytes());
            zip_contents.extend_from_slice(&0u16.to_le_bytes());
            zip_contents.extend_from_slice(name);
            zip_contents.extend_from_slice(&manifest);

            let mut cd = Vec::new();
            cd.extend_from_slice(&CENTRAL_ENTRY_SIG);
            cd.extend_from_slice(&[0; 16]);
            cd.extend_from_slice(&(manifest.len() as u32).to_le_bytes());
            cd.extend_from_slice(&(manifest.len() as u32).to_le_bytes());
            cd.extend_from_slice(&(name.len() as u16).to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&[0; 8]);
            cd.extend_from_slice(&0u32.to_le_bytes());
            cd.extend_from_slice(name);

            let make_eocd = |cd_off: u32| {
                let mut eocd = Vec::new();
                eocd.extend_from_slice(&[0x50, 0x4b, 0x05, 0x06]);
                eocd.extend_from_slice(&[0; 4]);
                eocd.extend_from_slice(&1u16.to_le_bytes());
                eocd.extend_from_slice(&1u16.to_le_bytes());
                eocd.extend_from_slice(&(cd.len() as u32).to_le_bytes());
                eocd.extend_from_slice(&cd_off.to_le_bytes());
                eocd.extend_from_slice(&0u16.to_le_bytes());
                eocd
            };

            let signing_block_offset = zip_contents.len() as u32;
            let patched_eocd = make_eocd(signing_block_offset);
            let mut hasher = ChunkedDigestBuilder::new();
            hasher.feed_section(&zip_contents);
            hasher.feed_section(&cd);
            hasher.feed_section(&patched_eocd);
            let content_digests = hasher.finalize();

            let (pair, hashes) = build_scheme_pair_with_trailing(
                scheme_id,
                is_v3,
                &[&key],
                &content_digests,
                trailing,
            );
            let size_of_block = (pair.len() + 8 + 16) as u64;
            let mut sig_block = Vec::new();
            sig_block.extend_from_slice(&size_of_block.to_le_bytes());
            sig_block.extend_from_slice(&pair);
            sig_block.extend_from_slice(&size_of_block.to_le_bytes());
            sig_block.extend_from_slice(APK_SIG_BLOCK_MAGIC);

            let mut apk = zip_contents;
            apk.extend_from_slice(&sig_block);
            let final_cd_offset = apk.len() as u32;
            apk.extend_from_slice(&cd);
            apk.extend_from_slice(&make_eocd(final_cd_offset));
            (apk, hashes)
        };

        // Android V2SchemeSigner emits 4 length-prefixed elements with an empty 4th field.
        let (v2_4field, hashes) = build_with(APK_SIG_SCHEME_V2_ID, false, &[0, 0, 0, 0]);
        assert!(verify_apk_bytes(&v2_4field, "com.spocky.projengmenu", &hashes).is_ok());

        // 3-field v2 signedData also remains accepted.
        let (v2_3field, hashes) = build_with(APK_SIG_SCHEME_V2_ID, false, &[]);
        assert!(verify_apk_bytes(&v2_3field, "com.spocky.projengmenu", &hashes).is_ok());

        // Non-empty 4th element or extra trailing bytes on v2 are rejected.
        let (v2_bad, hashes) = build_with(APK_SIG_SCHEME_V2_ID, false, &[1, 0, 0, 0, 0xaa]);
        assert!(matches!(
            verify_apk_bytes(&v2_bad, "com.spocky.projengmenu", &hashes),
            Err(ApkVerifyError::InvalidSignature(_))
        ));

        // v3 must not accept trailing bytes after additional_attributes.
        let (v3_bad, hashes) = build_with(APK_SIG_SCHEME_V3_ID, true, &[0, 0, 0, 0]);
        assert!(matches!(
            verify_apk_bytes(&v3_bad, "com.spocky.projengmenu", &hashes),
            Err(ApkVerifyError::InvalidSignature(_))
        ));
    }
}
