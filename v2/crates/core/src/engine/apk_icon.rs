//! Pure APK launcher-icon discovery and extraction helpers.
//!
//! Pure bytes in, structured candidates out: no I/O, no ADB, no filesystem,
//! no network. The command layer reads bounded slices of installed APKs on the
//! TV and passes them here.

use std::collections::HashSet;

use super::apk_verify::{find_eocd_offset, ZipEntryLocation};

/// Maximum ZIP central directory size read from an APK (2 MiB).
pub const MAX_CD_BYTES: usize = 2 * 1024 * 1024;
/// Maximum inflated `AndroidManifest.xml` or adaptive-icon XML size (1 MiB).
pub const MAX_MANIFEST_BYTES: usize = 1024 * 1024;
/// Maximum inflated `resources.arsc` size (4 MiB).
pub const MAX_ARSC_BYTES: usize = 4 * 1024 * 1024;
/// Maximum raster icon payload size (512 KiB).
pub const MAX_ICON_BYTES: usize = 512 * 1024;
/// Initial EOCD tail read size (4 KiB).
pub const INITIAL_EOCD_TAIL_BYTES: usize = 4096;
/// Maximum EOCD tail read size (22-byte header + 65,535-byte max comment + 1).
pub const MAX_EOCD_TAIL_BYTES: usize = 65_558;
/// Cap on a single lazily decoded AXML/ARSC string.
const MAX_POOL_STRING_BYTES: usize = 64 * 1024;
/// Maximum entries accepted from a single central directory.
const MAX_ZIP_ENTRIES: usize = 50_000;
/// Longest resource path worth reading. Real ones are far shorter.
const MAX_RESOURCE_PATH_BYTES: usize = 512;
/// Most candidates one [`resolve_resource_candidates`] call returns. A crafted table can point
/// thousands of configurations at one string, and each candidate owns a copy of its path.
pub const MAX_RESOURCE_CANDIDATES: usize = 256;

const CENTRAL_ENTRY_SIG: [u8; 4] = [0x50, 0x4b, 0x01, 0x02];
const CENTRAL_ENTRY_HEADER_LEN: usize = 46;

const RES_STRING_POOL_TYPE: u16 = 0x0001;
const RES_TABLE_TYPE: u16 = 0x0002;
const RES_XML_TYPE: u16 = 0x0003;
const RES_XML_START_ELEMENT_TYPE: u16 = 0x0102;
const RES_XML_END_ELEMENT_TYPE: u16 = 0x0103;
const RES_XML_RESOURCE_MAP_TYPE: u16 = 0x0180;
const RES_TABLE_PACKAGE_TYPE: u16 = 0x0200;
const RES_TABLE_TYPE_TYPE: u16 = 0x0201;

const TYPE_REFERENCE: u8 = 0x01;
const TYPE_STRING: u8 = 0x03;
const TYPE_INT_COLOR_ARGB8: u8 = 0x1c;
const TYPE_INT_COLOR_RGB8: u8 = 0x1d;
const TYPE_INT_COLOR_ARGB4: u8 = 0x1e;
const TYPE_INT_COLOR_RGB4: u8 = 0x1f;

const RES_TABLE_TYPE_FLAG_SPARSE: u8 = 0x01;
const RES_TABLE_TYPE_FLAG_OFFSET16: u8 = 0x02;

const RES_TABLE_ENTRY_FLAG_COMPLEX: u16 = 0x0001;
const RES_TABLE_ENTRY_FLAG_COMPACT: u16 = 0x0008;

const ANDROID_ATTR_ICON: u32 = 0x0101_0002;
const ANDROID_ATTR_NAME: u32 = 0x0101_0003;
const ANDROID_ATTR_DRAWABLE: u32 = 0x0101_0199;
const ANDROID_ATTR_BANNER: u32 = 0x0101_03f2;
const ANDROID_ATTR_ROUND_ICON: u32 = 0x0101_052c;

const ANDROID_NS_URI: &str = "http://schemas.android.com/apk/res/android";
const ACTION_MAIN: &str = "android.intent.action.MAIN";
const CATEGORY_LAUNCHER: &str = "android.intent.category.LAUNCHER";
const CATEGORY_LEANBACK_LAUNCHER: &str = "android.intent.category.LEANBACK_LAUNCHER";

const NO_INDEX: u32 = u32::MAX;

/// Re-export for convenience so callers can keep icon-slice logic cohesive.
pub fn locate_apk_eocd(tail: &[u8], file_len: u64) -> Option<(u64, u64, u64)> {
    let (cd_offset, cd_size, eocd_offset) = find_eocd_offset(tail, file_len)?;
    if cd_size == 0 || cd_size > MAX_CD_BYTES as u64 {
        return None;
    }
    Some((cd_offset, cd_size, eocd_offset))
}

fn u16_le(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?))
}

fn u32_le(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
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

/// Lazy Android `ResStringPool` reader shared by AXML and ARSC parsers.
struct StringPool<'a> {
    chunk: &'a [u8],
    header_size: usize,
    string_count: usize,
    strings_start: usize,
    is_utf8: bool,
}

impl<'a> StringPool<'a> {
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
            let _utf16_len = read_utf8_pool_len(self.chunk, &mut p)?;
            let byte_len = read_utf8_pool_len(self.chunk, &mut p)?;
            if byte_len > MAX_POOL_STRING_BYTES {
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
            if byte_len > MAX_POOL_STRING_BYTES {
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

/// Safe ZIP-internal resource path (relative, no traversal, no control chars).
fn is_safe_zip_path(path: &str) -> bool {
    !path.is_empty()
        && !path.starts_with('/')
        && !path.ends_with('/')
        && !path.contains('\\')
        && !path.chars().any(|c| c.is_control())
        && path
            .split('/')
            .all(|seg| !seg.is_empty() && seg != "." && seg != "..")
}

/// List valid entries from a ZIP central directory.
///
/// Returns `None` on malformed headers, encrypted entries, ZIP64 sentinels, or
/// central directories exceeding [`MAX_CD_BYTES`]. Skips entries whose
/// uncompressed size exceeds [`MAX_ARSC_BYTES`] (such as `classes.dex` or native
/// libraries), directory entries, and invalid UTF-8 entry names.
pub fn list_zip_entries(central_directory: &[u8]) -> Option<Vec<(String, ZipEntryLocation)>> {
    if central_directory.len() > MAX_CD_BYTES {
        return None;
    }
    let mut at = 0usize;
    let mut entries = Vec::new();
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
        // Reject encrypted and ZIP64 entries.
        if (flags & 1) != 0
            || compressed_size == u32::MAX as u64
            || uncompressed_size == u32::MAX as u64
            || local_header_offset == u32::MAX as u64
        {
            return None;
        }
        let name_at = at.checked_add(CENTRAL_ENTRY_HEADER_LEN)?;
        let name_end = name_at.checked_add(name_len)?;
        let name_bytes = central_directory.get(name_at..name_end)?;
        at = name_end.checked_add(extra_len)?.checked_add(comment_len)?;
        if at > central_directory.len() {
            return None;
        }
        // Skip large non-icon payloads (e.g. classes.dex, native libs) and bad names.
        let max_compressed = (MAX_ARSC_BYTES as u64).saturating_add(65_536);
        if uncompressed_size > MAX_ARSC_BYTES as u64 || compressed_size > max_compressed {
            continue;
        }
        let Ok(name) = std::str::from_utf8(name_bytes) else {
            continue;
        };
        if name.is_empty() || name.ends_with('/') {
            continue;
        }
        if entries.len() >= MAX_ZIP_ENTRIES {
            break;
        }
        entries.push((
            name.to_string(),
            ZipEntryLocation {
                local_header_offset,
                compression_method,
                compressed_size,
                uncompressed_size,
                name_len,
            },
        ));
    }
    Some(entries)
}

/// An icon reference extracted from binary AXML (`AndroidManifest.xml` or adaptive icon).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IconRef {
    Resource(u32),
    Path(String),
}

/// Icon and banner references collected from `AndroidManifest.xml`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ManifestIconRefs {
    pub application_icon: Option<IconRef>,
    pub application_round_icon: Option<IconRef>,
    pub application_banner: Option<IconRef>,
    pub launcher_activity_icon: Option<IconRef>,
    pub launcher_activity_banner: Option<IconRef>,
}

impl ManifestIconRefs {
    /// Ordered references to try: application icon/roundIcon, launcher activity
    /// icon, then application/launcher banner as fallback.
    pub fn prioritized_refs(&self) -> Vec<&IconRef> {
        let mut out: Vec<&IconRef> = Vec::new();
        for item in [
            self.application_icon.as_ref(),
            self.application_round_icon.as_ref(),
            self.launcher_activity_icon.as_ref(),
            self.application_banner.as_ref(),
            self.launcher_activity_banner.as_ref(),
        ]
        .into_iter()
        .flatten()
        {
            if !out.contains(&item) {
                out.push(item);
            }
        }
        out
    }

    pub fn is_empty(&self) -> bool {
        self.application_icon.is_none()
            && self.application_round_icon.is_none()
            && self.application_banner.is_none()
            && self.launcher_activity_icon.is_none()
            && self.launcher_activity_banner.is_none()
    }
}

fn parse_resource_map(chunk: &[u8], header_size: usize) -> Option<Vec<u32>> {
    if header_size > chunk.len() {
        return None;
    }
    let body = &chunk[header_size..];
    Some(
        body.as_chunks::<4>()
            .0
            .iter()
            .map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]))
            .collect(),
    )
}

fn attr_is_android_id(
    pool: &StringPool<'_>,
    res_map: &[u32],
    ns_idx: u32,
    name_idx: u32,
    expected_id: u32,
    expected_name: &str,
) -> bool {
    let mapped = usize::try_from(name_idx)
        .ok()
        .and_then(|i| res_map.get(i))
        .copied();
    if mapped == Some(expected_id) {
        return true;
    }
    if ns_idx != NO_INDEX && pool.get(ns_idx).as_deref() == Some(ANDROID_NS_URI) {
        return pool.get(name_idx).as_deref() == Some(expected_name);
    }
    false
}

fn read_attr_icon_ref(pool: &StringPool<'_>, chunk: &[u8], ap: usize) -> Option<IconRef> {
    let raw_val_idx = u32_le(chunk, ap + 8)?;
    let tv_type = *chunk.get(ap + 15)?;
    let tv_data = u32_le(chunk, ap + 16)?;
    if tv_type == TYPE_REFERENCE && tv_data != 0 {
        return Some(IconRef::Resource(tv_data));
    }
    let candidate = if tv_type == TYPE_STRING {
        pool.get(tv_data)
    } else if raw_val_idx != NO_INDEX {
        pool.get(raw_val_idx)
    } else {
        None
    }?;
    let trimmed = candidate.trim();
    if is_safe_zip_path(trimmed) && !trimmed.starts_with('@') && !trimmed.starts_with('?') {
        Some(IconRef::Path(trimmed.to_string()))
    } else {
        None
    }
}

fn read_attr_string(pool: &StringPool<'_>, chunk: &[u8], ap: usize) -> Option<String> {
    let raw_val_idx = u32_le(chunk, ap + 8)?;
    let tv_type = *chunk.get(ap + 15)?;
    let tv_data = u32_le(chunk, ap + 16)?;
    if tv_type == TYPE_STRING {
        pool.get(tv_data)
    } else if raw_val_idx != NO_INDEX {
        pool.get(raw_val_idx)
    } else {
        None
    }
}

enum ManifestFrame {
    Manifest,
    Application,
    Activity {
        icon: Option<IconRef>,
        banner: Option<IconRef>,
        has_leanback: bool,
        has_launcher: bool,
    },
    IntentFilter {
        has_main: bool,
        has_leanback: bool,
        has_launcher: bool,
    },
    Other,
}

/// Extract icon, roundIcon, and banner references from binary `AndroidManifest.xml`.
pub fn parse_manifest_icon_refs(axml: &[u8]) -> Option<ManifestIconRefs> {
    if axml.len() < 8 || axml.len() > MAX_MANIFEST_BYTES {
        return None;
    }
    let root_type = u16_le(axml, 0)?;
    let root_header_size = u16_le(axml, 2)? as usize;
    let root_size = u32_le(axml, 4)? as usize;
    if root_type != RES_XML_TYPE || root_header_size < 8 || root_size > axml.len() {
        return None;
    }

    let mut pos = root_header_size;
    let mut pool: Option<StringPool<'_>> = None;
    let mut res_map: Vec<u32> = Vec::new();
    let mut stack: Vec<ManifestFrame> = Vec::new();
    let mut refs = ManifestIconRefs::default();
    let mut activity_icon_is_leanback = false;
    let mut activity_banner_is_leanback = false;

    while pos.checked_add(8)? <= root_size {
        let chunk_type = u16_le(axml, pos)?;
        let header_size = u16_le(axml, pos + 2)? as usize;
        let chunk_size = u32_le(axml, pos + 4)? as usize;
        if chunk_size < 8
            || header_size < 8
            || header_size > chunk_size
            || pos.checked_add(chunk_size)? > root_size
        {
            return None;
        }
        let chunk = &axml[pos..pos + chunk_size];
        match chunk_type {
            RES_STRING_POOL_TYPE if pool.is_none() => {
                pool = Some(StringPool::parse(chunk, header_size)?);
            }
            RES_XML_RESOURCE_MAP_TYPE => {
                if let Some(map) = parse_resource_map(chunk, header_size) {
                    res_map = map;
                }
            }
            RES_XML_START_ELEMENT_TYPE => {
                let strings = pool.as_ref()?;
                let elem_ns = u32_le(chunk, header_size)?;
                let name_idx = u32_le(chunk, header_size.checked_add(4)?)?;
                let elem_name = strings.get(name_idx)?;
                let attr_start = u16_le(chunk, header_size.checked_add(8)?)? as usize;
                let attr_size = u16_le(chunk, header_size.checked_add(10)?)? as usize;
                let attr_count = u16_le(chunk, header_size.checked_add(12)?)? as usize;
                if attr_count > 0 && attr_size < 20 {
                    return None;
                }
                let parent_is_manifest = matches!(stack.last(), Some(ManifestFrame::Manifest));
                let parent_is_app = matches!(stack.last(), Some(ManifestFrame::Application));
                let parent_is_activity =
                    matches!(stack.last(), Some(ManifestFrame::Activity { .. }));
                let parent_is_filter =
                    matches!(stack.last(), Some(ManifestFrame::IntentFilter { .. }));

                let mut ap = header_size.checked_add(attr_start)?;
                let mut frame = if stack.is_empty()
                    && elem_ns == NO_INDEX
                    && elem_name == "manifest"
                {
                    ManifestFrame::Manifest
                } else if parent_is_manifest && elem_ns == NO_INDEX && elem_name == "application" {
                    ManifestFrame::Application
                } else if parent_is_app
                    && elem_ns == NO_INDEX
                    && (elem_name == "activity" || elem_name == "activity-alias")
                {
                    ManifestFrame::Activity {
                        icon: None,
                        banner: None,
                        has_leanback: false,
                        has_launcher: false,
                    }
                } else if parent_is_activity && elem_ns == NO_INDEX && elem_name == "intent-filter"
                {
                    ManifestFrame::IntentFilter {
                        has_main: false,
                        has_leanback: false,
                        has_launcher: false,
                    }
                } else {
                    ManifestFrame::Other
                };

                for _ in 0..attr_count {
                    let attr_end = ap.checked_add(attr_size)?;
                    if attr_end > chunk.len() {
                        return None;
                    }
                    let attr_ns = u32_le(chunk, ap)?;
                    let attr_name_idx = u32_le(chunk, ap + 4)?;

                    match &mut frame {
                        ManifestFrame::Application => {
                            if attr_is_android_id(
                                strings,
                                &res_map,
                                attr_ns,
                                attr_name_idx,
                                ANDROID_ATTR_ICON,
                                "icon",
                            ) && refs.application_icon.is_none()
                            {
                                refs.application_icon = read_attr_icon_ref(strings, chunk, ap);
                            } else if attr_is_android_id(
                                strings,
                                &res_map,
                                attr_ns,
                                attr_name_idx,
                                ANDROID_ATTR_ROUND_ICON,
                                "roundIcon",
                            ) && refs.application_round_icon.is_none()
                            {
                                refs.application_round_icon =
                                    read_attr_icon_ref(strings, chunk, ap);
                            } else if attr_is_android_id(
                                strings,
                                &res_map,
                                attr_ns,
                                attr_name_idx,
                                ANDROID_ATTR_BANNER,
                                "banner",
                            ) && refs.application_banner.is_none()
                            {
                                refs.application_banner = read_attr_icon_ref(strings, chunk, ap);
                            }
                        }
                        ManifestFrame::Activity { icon, banner, .. } => {
                            if attr_is_android_id(
                                strings,
                                &res_map,
                                attr_ns,
                                attr_name_idx,
                                ANDROID_ATTR_ICON,
                                "icon",
                            ) && icon.is_none()
                            {
                                *icon = read_attr_icon_ref(strings, chunk, ap);
                            } else if attr_is_android_id(
                                strings,
                                &res_map,
                                attr_ns,
                                attr_name_idx,
                                ANDROID_ATTR_BANNER,
                                "banner",
                            ) && banner.is_none()
                            {
                                *banner = read_attr_icon_ref(strings, chunk, ap);
                            }
                        }
                        ManifestFrame::Other
                            if parent_is_filter
                                && elem_ns == NO_INDEX
                                && attr_is_android_id(
                                    strings,
                                    &res_map,
                                    attr_ns,
                                    attr_name_idx,
                                    ANDROID_ATTR_NAME,
                                    "name",
                                ) =>
                        {
                            let Some(val) = read_attr_string(strings, chunk, ap) else {
                                ap = attr_end;
                                continue;
                            };
                            if let Some(ManifestFrame::IntentFilter {
                                has_main,
                                has_leanback,
                                has_launcher,
                            }) = stack.last_mut()
                            {
                                if elem_name == "action" && val == ACTION_MAIN {
                                    *has_main = true;
                                } else if elem_name == "category" {
                                    if val == CATEGORY_LEANBACK_LAUNCHER {
                                        *has_leanback = true;
                                    } else if val == CATEGORY_LAUNCHER {
                                        *has_launcher = true;
                                    }
                                }
                            }
                        }
                        _ => {}
                    }
                    ap = attr_end;
                }
                stack.push(frame);
            }
            RES_XML_END_ELEMENT_TYPE => {
                let popped = stack.pop()?;
                match popped {
                    ManifestFrame::IntentFilter {
                        has_main,
                        has_leanback,
                        has_launcher,
                    } if has_main && (has_leanback || has_launcher) => {
                        if let Some(ManifestFrame::Activity {
                            has_leanback: act_leanback,
                            has_launcher: act_launcher,
                            ..
                        }) = stack.last_mut()
                        {
                            *act_leanback |= has_leanback;
                            *act_launcher |= has_launcher;
                        }
                    }
                    ManifestFrame::Activity {
                        icon,
                        banner,
                        has_leanback,
                        has_launcher,
                    } if has_leanback || has_launcher => {
                        if let Some(ic) = icon {
                            if refs.launcher_activity_icon.is_none()
                                || (has_leanback && !activity_icon_is_leanback)
                            {
                                refs.launcher_activity_icon = Some(ic);
                                activity_icon_is_leanback = has_leanback;
                            }
                        }
                        if let Some(bn) = banner {
                            if refs.launcher_activity_banner.is_none()
                                || (has_leanback && !activity_banner_is_leanback)
                            {
                                refs.launcher_activity_banner = Some(bn);
                                activity_banner_is_leanback = has_leanback;
                            }
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
        pos += chunk_size;
    }

    (!refs.is_empty()).then_some(refs)
}

/// Format an Android `TYPE_INT_COLOR_*` resource value.
///
/// Opaque colors (`RGB8`, `RGB4`, or `ARGB8`/`ARGB4` with `alpha == 0xff`) are
/// formatted as `#rrggbb`. Non-opaque `ARGB8`/`ARGB4` values are formatted as
/// Android `#aarrggbb`.
fn format_android_color(data_type: u8, data: u32) -> Option<String> {
    let a = (data >> 24) & 0xff;
    let r = (data >> 16) & 0xff;
    let g = (data >> 8) & 0xff;
    let b = data & 0xff;
    match data_type {
        TYPE_INT_COLOR_RGB8 | TYPE_INT_COLOR_RGB4 => Some(format!("#{r:02x}{g:02x}{b:02x}")),
        TYPE_INT_COLOR_ARGB8 | TYPE_INT_COLOR_ARGB4 => {
            if a == 0xff {
                Some(format!("#{r:02x}{g:02x}{b:02x}"))
            } else {
                Some(format!("#{a:02x}{r:02x}{g:02x}{b:02x}"))
            }
        }
        _ => None,
    }
}

/// Resolved value kind for a resource entry in `resources.arsc`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IconCandidateKind {
    RasterPath(String),
    XmlPath(String),
    Color(String),
    Reference(u32),
}

impl IconCandidateKind {
    fn rank(&self) -> u8 {
        match self {
            Self::RasterPath(_) => 3,
            Self::XmlPath(_) => 2,
            Self::Reference(_) => 1,
            Self::Color(_) => 0,
        }
    }
}

/// One resolved candidate entry from `resources.arsc`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IconResourceCandidate {
    pub resource_id: u32,
    pub density: u16,
    pub kind: IconCandidateKind,
}

/// Rank Android `ResTable_config` densities for launcher icons.
///
/// Order: `xxhdpi (480)` > `xhdpi (320)` > `xxxhdpi (640)` > `tvdpi (213)` >
/// `hdpi (240)` > `default (0) / nodpi (65535)` > `mdpi (160)` > `ldpi (120)`.
pub fn density_rank(density: u16) -> u8 {
    match density {
        480 => 8,
        320 => 7,
        640 => 6,
        213 => 5,
        240 => 4,
        0 | 65535 => 3,
        160 => 2,
        120 => 1,
        _ => 0,
    }
}

fn is_raster_extension(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    lower.ends_with(".png")
        || lower.ends_with(".webp")
        || lower.ends_with(".jpg")
        || lower.ends_with(".jpeg")
}

fn is_xml_extension(path: &str) -> bool {
    path.to_ascii_lowercase().ends_with(".xml")
}

fn lookup_type_entry_offset(
    sub: &[u8],
    header_size: usize,
    entries_start: usize,
    flags: u8,
    entry_count: usize,
    target_entry_idx: u16,
) -> Option<usize> {
    if entry_count == 0 || header_size > entries_start || entries_start > sub.len() {
        return None;
    }
    if (flags & RES_TABLE_TYPE_FLAG_SPARSE) != 0 {
        let table_bytes = entry_count.checked_mul(4)?;
        let table_end = header_size.checked_add(table_bytes)?;
        if table_end > entries_start {
            return None;
        }
        // Sparse entries are sorted by `idx` (u16); binary search first.
        let mut lo = 0usize;
        let mut hi = entry_count;
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            let at = header_size + mid * 4;
            let idx = u16_le(sub, at)?;
            match idx.cmp(&target_entry_idx) {
                std::cmp::Ordering::Less => lo = mid + 1,
                std::cmp::Ordering::Greater => hi = mid,
                std::cmp::Ordering::Equal => {
                    let off16 = u16_le(sub, at + 2)?;
                    return (off16 as usize).checked_mul(4);
                }
            }
        }
        return None;
    }
    let idx = usize::from(target_entry_idx);
    if idx >= entry_count {
        return None;
    }
    if (flags & RES_TABLE_TYPE_FLAG_OFFSET16) != 0 {
        let at = header_size.checked_add(idx.checked_mul(2)?)?;
        let off16 = u16_le(sub, at)?;
        if off16 == 0xffff {
            return None;
        }
        (off16 as usize).checked_mul(4)
    } else {
        let at = header_size.checked_add(idx.checked_mul(4)?)?;
        let off32 = u32_le(sub, at)?;
        if off32 == NO_INDEX {
            return None;
        }
        usize::try_from(off32).ok()
    }
}

fn read_type_entry_value(
    sub: &[u8],
    entries_start: usize,
    entry_rel_off: usize,
) -> Option<(u8, u32)> {
    let ep = entries_start.checked_add(entry_rel_off)?;
    let field0 = u16_le(sub, ep)?;
    let entry_flags = u16_le(sub, ep.checked_add(2)?)?;
    if (entry_flags & RES_TABLE_ENTRY_FLAG_COMPACT) != 0 {
        let data_type = (entry_flags >> 8) as u8;
        let data = u32_le(sub, ep.checked_add(4)?)?;
        return Some((data_type, data));
    }
    if (entry_flags & RES_TABLE_ENTRY_FLAG_COMPLEX) != 0 {
        return None;
    }
    let entry_size = usize::from(field0);
    if entry_size < 8 {
        return None;
    }
    let vp = ep.checked_add(entry_size)?;
    let val_size = usize::from(u16_le(sub, vp)?);
    if val_size < 8 {
        return None;
    }
    let data_type = *sub.get(vp.checked_add(3)?)?;
    let data = u32_le(sub, vp.checked_add(4)?)?;
    Some((data_type, data))
}

/// Resolve `target_ids` inside a compiled `resources.arsc` table.
///
/// Supports standard 32-bit entry offset tables, `FLAG_SPARSE` (`0x01`),
/// `FLAG_OFFSET16` (`0x02`), and `FLAG_COMPACT` (`0x0008`) entries.
pub fn resolve_resource_candidates(arsc: &[u8], target_ids: &[u32]) -> Vec<IconResourceCandidate> {
    if arsc.len() < 12 || arsc.len() > MAX_ARSC_BYTES || target_ids.is_empty() {
        return Vec::new();
    }
    let Some(root_type) = u16_le(arsc, 0) else {
        return Vec::new();
    };
    let Some(root_hdr_size) = u16_le(arsc, 2).map(usize::from) else {
        return Vec::new();
    };
    let Some(root_size) = u32_le(arsc, 4).and_then(|v| usize::try_from(v).ok()) else {
        return Vec::new();
    };
    if root_type != RES_TABLE_TYPE || root_hdr_size < 12 || root_size > arsc.len() {
        return Vec::new();
    }

    let mut pos = root_hdr_size;
    let mut global_pool: Option<StringPool<'_>> = None;
    let mut out = Vec::new();

    'chunks: while let Some(end_hdr) = pos.checked_add(8) {
        if end_hdr > root_size {
            break;
        }
        let Some(chunk_type) = u16_le(arsc, pos) else {
            break;
        };
        let Some(header_size) = u16_le(arsc, pos + 2).map(usize::from) else {
            break;
        };
        let Some(chunk_size) = u32_le(arsc, pos + 4).and_then(|v| usize::try_from(v).ok()) else {
            break;
        };
        let Some(chunk_end) = pos.checked_add(chunk_size) else {
            break;
        };
        if chunk_size < 8 || header_size < 8 || header_size > chunk_size || chunk_end > root_size {
            break;
        }
        let chunk = &arsc[pos..chunk_end];
        match chunk_type {
            RES_STRING_POOL_TYPE if global_pool.is_none() => {
                global_pool = StringPool::parse(chunk, header_size);
            }
            RES_TABLE_PACKAGE_TYPE if header_size >= 284 => {
                let Some(pkg_id) = u32_le(chunk, 8) else {
                    break;
                };
                if !target_ids.iter().any(|id| (id >> 24) == pkg_id) {
                    pos = chunk_end;
                    continue;
                }
                let Some(strings) = global_pool.as_ref() else {
                    pos = chunk_end;
                    continue;
                };
                let mut spos = header_size;
                while let Some(sub_hdr_end) = spos.checked_add(8) {
                    if sub_hdr_end > chunk.len() {
                        break;
                    }
                    let Some(sub_type) = u16_le(chunk, spos) else {
                        break;
                    };
                    let Some(sub_hdr_size) = u16_le(chunk, spos + 2).map(usize::from) else {
                        break;
                    };
                    let Some(sub_size) =
                        u32_le(chunk, spos + 4).and_then(|v| usize::try_from(v).ok())
                    else {
                        break;
                    };
                    let Some(sub_end) = spos.checked_add(sub_size) else {
                        break;
                    };
                    if sub_size < 8
                        || sub_hdr_size < 8
                        || sub_hdr_size > sub_size
                        || sub_end > chunk.len()
                    {
                        break;
                    }
                    if sub_type != RES_TABLE_TYPE_TYPE || sub_hdr_size < 20 {
                        spos = sub_end;
                        continue;
                    }
                    let sub = &chunk[spos..sub_end];
                    let type_id = sub[8];
                    let flags = sub[9];
                    let matching: Vec<u32> = target_ids
                        .iter()
                        .copied()
                        .filter(|id| (id >> 24) == pkg_id && ((id >> 16) & 0xff) as u8 == type_id)
                        .collect();
                    if matching.is_empty() {
                        spos = sub_end;
                        continue;
                    }
                    let (Some(entry_count), Some(entries_start)) = (
                        u32_le(sub, 12).and_then(|v| usize::try_from(v).ok()),
                        u32_le(sub, 16).and_then(|v| usize::try_from(v).ok()),
                    ) else {
                        spos = sub_end;
                        continue;
                    };
                    // ResTable_config begins at offset 20:
                    // +0 size(4), +4 mcc(2), +6 mnc(2),
                    // +8 language(2), +10 country(2),
                    // +12 orientation(1), +13 touchscreen(1),
                    // +14 density(2) => offset 34 within ResTable_type.
                    let config_size = u32_le(sub, 20)
                        .and_then(|v| usize::try_from(v).ok())
                        .unwrap_or(0);
                    let density = if config_size >= 16 && sub_hdr_size >= 36 {
                        u16_le(sub, 34).unwrap_or(0)
                    } else {
                        0
                    };
                    for target_id in matching {
                        let entry_idx = (target_id & 0xffff) as u16;
                        let Some(rel_off) = lookup_type_entry_offset(
                            sub,
                            sub_hdr_size,
                            entries_start,
                            flags,
                            entry_count,
                            entry_idx,
                        ) else {
                            continue;
                        };
                        let Some((data_type, data)) =
                            read_type_entry_value(sub, entries_start, rel_off)
                        else {
                            continue;
                        };
                        let kind = match data_type {
                            TYPE_STRING => strings.get(data).and_then(|s| {
                                let trimmed = s.trim();
                                if trimmed.len() > MAX_RESOURCE_PATH_BYTES
                                    || !is_safe_zip_path(trimmed)
                                {
                                    return None;
                                }
                                if is_raster_extension(trimmed) {
                                    Some(IconCandidateKind::RasterPath(trimmed.to_string()))
                                } else if is_xml_extension(trimmed) {
                                    Some(IconCandidateKind::XmlPath(trimmed.to_string()))
                                } else {
                                    None
                                }
                            }),
                            TYPE_REFERENCE if data != 0 => Some(IconCandidateKind::Reference(data)),
                            TYPE_INT_COLOR_ARGB8 | TYPE_INT_COLOR_RGB8 | TYPE_INT_COLOR_ARGB4
                            | TYPE_INT_COLOR_RGB4 => {
                                format_android_color(data_type, data).map(IconCandidateKind::Color)
                            }
                            _ => None,
                        };
                        if let Some(kind) = kind {
                            out.push(IconResourceCandidate {
                                resource_id: target_id,
                                density,
                                kind,
                            });
                            if out.len() >= MAX_RESOURCE_CANDIDATES {
                                break 'chunks;
                            }
                        }
                    }
                    spos = sub_end;
                }
            }
            _ => {}
        }
        pos = chunk_end;
    }

    out.sort_by(|a, b| {
        let pos_a = target_ids
            .iter()
            .position(|&id| id == a.resource_id)
            .unwrap_or(usize::MAX);
        let pos_b = target_ids
            .iter()
            .position(|&id| id == b.resource_id)
            .unwrap_or(usize::MAX);
        pos_a
            .cmp(&pos_b)
            .then_with(|| b.kind.rank().cmp(&a.kind.rank()))
            .then_with(|| density_rank(b.density).cmp(&density_rank(a.density)))
            .then_with(|| b.density.cmp(&a.density))
    });
    out
}

/// Background value declared inside an `<adaptive-icon>` XML resource.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AdaptiveBackground {
    Resource(u32),
    Color(String),
    Path(String),
}

/// Foreground and optional background extracted from a binary `<adaptive-icon>`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AdaptiveIconRefs {
    pub foreground: Option<IconRef>,
    pub background: Option<AdaptiveBackground>,
}

fn is_valid_hex_color(value: &str) -> bool {
    let Some(hex) = value.strip_prefix('#') else {
        return false;
    };
    (hex.len() == 6 || hex.len() == 8) && hex.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Parse a compiled binary `<adaptive-icon>` XML resource for its foreground
/// drawable and optional background color/resource reference.
pub fn parse_adaptive_icon_xml(axml: &[u8]) -> Option<AdaptiveIconRefs> {
    if axml.len() < 8 || axml.len() > MAX_MANIFEST_BYTES {
        return None;
    }
    let root_type = u16_le(axml, 0)?;
    let root_header_size = u16_le(axml, 2)? as usize;
    let root_size = u32_le(axml, 4)? as usize;
    if root_type != RES_XML_TYPE || root_header_size < 8 || root_size > axml.len() {
        return None;
    }

    let mut pos = root_header_size;
    let mut pool: Option<StringPool<'_>> = None;
    let mut res_map: Vec<u32> = Vec::new();
    let mut stack: Vec<String> = Vec::new();
    let mut saw_root = false;
    let mut refs = AdaptiveIconRefs::default();

    while pos.checked_add(8)? <= root_size {
        let chunk_type = u16_le(axml, pos)?;
        let header_size = u16_le(axml, pos + 2)? as usize;
        let chunk_size = u32_le(axml, pos + 4)? as usize;
        if chunk_size < 8
            || header_size < 8
            || header_size > chunk_size
            || pos.checked_add(chunk_size)? > root_size
        {
            return None;
        }
        let chunk = &axml[pos..pos + chunk_size];
        match chunk_type {
            RES_STRING_POOL_TYPE if pool.is_none() => {
                pool = Some(StringPool::parse(chunk, header_size)?);
            }
            RES_XML_RESOURCE_MAP_TYPE => {
                if let Some(map) = parse_resource_map(chunk, header_size) {
                    res_map = map;
                }
            }
            RES_XML_START_ELEMENT_TYPE => {
                let strings = pool.as_ref()?;
                let elem_ns = u32_le(chunk, header_size)?;
                let name_idx = u32_le(chunk, header_size.checked_add(4)?)?;
                let elem_name = strings.get(name_idx)?;
                let attr_start = u16_le(chunk, header_size.checked_add(8)?)? as usize;
                let attr_size = u16_le(chunk, header_size.checked_add(10)?)? as usize;
                let attr_count = u16_le(chunk, header_size.checked_add(12)?)? as usize;
                if attr_count > 0 && attr_size < 20 {
                    return None;
                }

                if stack.is_empty() {
                    if elem_ns != NO_INDEX || elem_name != "adaptive-icon" {
                        return None;
                    }
                    saw_root = true;
                } else if stack.len() == 1 && elem_ns == NO_INDEX {
                    let mut ap = header_size.checked_add(attr_start)?;
                    for _ in 0..attr_count {
                        let attr_end = ap.checked_add(attr_size)?;
                        if attr_end > chunk.len() {
                            return None;
                        }
                        let attr_ns = u32_le(chunk, ap)?;
                        let attr_name_idx = u32_le(chunk, ap + 4)?;
                        if attr_is_android_id(
                            strings,
                            &res_map,
                            attr_ns,
                            attr_name_idx,
                            ANDROID_ATTR_DRAWABLE,
                            "drawable",
                        ) {
                            let tv_type = *chunk.get(ap + 15)?;
                            let tv_data = u32_le(chunk, ap + 16)?;
                            if elem_name == "foreground" && refs.foreground.is_none() {
                                refs.foreground = read_attr_icon_ref(strings, chunk, ap);
                            } else if elem_name == "background" && refs.background.is_none() {
                                refs.background = match tv_type {
                                    TYPE_REFERENCE if tv_data != 0 => {
                                        Some(AdaptiveBackground::Resource(tv_data))
                                    }
                                    TYPE_INT_COLOR_ARGB8 | TYPE_INT_COLOR_RGB8
                                    | TYPE_INT_COLOR_ARGB4 | TYPE_INT_COLOR_RGB4 => {
                                        format_android_color(tv_type, tv_data)
                                            .map(AdaptiveBackground::Color)
                                    }
                                    _ => read_attr_string(strings, chunk, ap).and_then(|s| {
                                        let t = s.trim();
                                        if is_valid_hex_color(t) {
                                            Some(AdaptiveBackground::Color(t.to_ascii_lowercase()))
                                        } else if is_safe_zip_path(t)
                                            && !t.starts_with('@')
                                            && !t.starts_with('?')
                                        {
                                            Some(AdaptiveBackground::Path(t.to_string()))
                                        } else {
                                            None
                                        }
                                    }),
                                };
                            }
                        }
                        ap = attr_end;
                    }
                }
                stack.push(elem_name);
            }
            RES_XML_END_ELEMENT_TYPE => {
                stack.pop()?;
            }
            _ => {}
        }
        pos += chunk_size;
    }

    (saw_root && refs.foreground.is_some()).then_some(refs)
}

fn path_density_rank(lower_path: &str) -> u8 {
    if lower_path.contains("xxxhdpi") {
        6
    } else if lower_path.contains("xxhdpi") {
        8
    } else if lower_path.contains("xhdpi") {
        7
    } else if lower_path.contains("tvdpi") {
        5
    } else if lower_path.contains("hdpi") {
        4
    } else if lower_path.contains("nodpi") {
        3
    } else if lower_path.contains("mdpi") {
        2
    } else if lower_path.contains("ldpi") {
        1
    } else {
        3
    }
}

/// Fallback icon path candidates from ZIP central directory names when
/// `resources.arsc` is absent, oversized, or unreadable.
///
/// Prefers square launcher icons (`ic_launcher`, `app_icon`) over TV banners
/// (`tv_banner`, `banner`), ignores nine-patch and adaptive background layers,
/// and prefers higher densities.
pub fn fallback_zip_icon_candidates(entries: &[(String, ZipEntryLocation)]) -> Vec<&str> {
    let mut scored: Vec<((u8, u8, u8), &str)> = Vec::new();
    for (name, loc) in entries {
        if loc.uncompressed_size == 0 || loc.uncompressed_size > MAX_ICON_BYTES as u64 {
            continue;
        }
        if !is_safe_zip_path(name) {
            continue;
        }
        let lower = name.to_ascii_lowercase();
        if !is_raster_extension(&lower) || lower.ends_with(".9.png") {
            continue;
        }
        let file = lower.rsplit('/').next().unwrap_or(&lower);
        if file.contains("ic_launcher_background") || file.contains("ic_launcher_monochrome") {
            continue;
        }
        let stem = file.rsplit_once('.').map(|(s, _)| s).unwrap_or(file);
        let kind_score = if matches!(stem, "ic_launcher" | "ic_launcher_round" | "app_icon") {
            4
        } else if file.contains("ic_launcher") || file.contains("app_icon") {
            3
        } else if file.contains("tv_banner") {
            2
        } else if file.contains("banner") {
            1
        } else {
            continue;
        };
        let dir_bonus = if lower.contains("mipmap") { 1 } else { 0 };
        let dens = path_density_rank(&lower);
        scored.push(((kind_score, dir_bonus, dens), name.as_str()));
    }
    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(b.1)));
    scored.into_iter().map(|(_, name)| name).collect()
}

/// Validate a raster icon payload size and magic bytes.
///
/// Returns the verified MIME type (`"image/png"`, `"image/webp"`, or
/// `"image/jpeg"`), rejecting empty, oversized, XML, SVG, and unknown payloads.
pub fn validate_raster_icon(bytes: &[u8]) -> Option<&'static str> {
    if bytes.is_empty() || bytes.len() > MAX_ICON_BYTES {
        return None;
    }
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some("image/webp")
    } else if bytes.len() >= 3 && &bytes[0..3] == b"\xff\xd8\xff" {
        Some("image/jpeg")
    } else {
        None
    }
}

fn split_density_priority(path: &str) -> Option<u8> {
    let file = path.rsplit('/').next()?.to_ascii_lowercase();
    if file == "base.apk" {
        return None;
    }
    let mut best: Option<u8> = None;
    for token in file.split(['.', '_', '-']) {
        let rank = match token {
            "xxhdpi" => Some(5),
            "xhdpi" => Some(4),
            "tvdpi" => Some(3),
            "hdpi" => Some(2),
            "xxxhdpi" => Some(1),
            _ => None,
        };
        if let Some(r) = rank {
            best = Some(best.map_or(r, |prev| prev.max(r)));
        }
    }
    best
}

/// Select `base.apk` plus up to two best density split APKs from `pm path`
/// output, skipping ABI and language splits.
pub fn pick_apk_paths_for_icon(paths: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    if let Some(base) = paths
        .iter()
        .find(|p| p.rsplit('/').next() == Some("base.apk"))
    {
        if seen.insert(base.as_str()) {
            out.push(base.clone());
        }
    } else if paths.len() == 1 {
        return paths.to_vec();
    } else {
        return Vec::new();
    }

    let mut splits: Vec<(u8, &String)> = paths
        .iter()
        .filter(|p| !seen.contains(p.as_str()))
        .filter_map(|p| split_density_priority(p).map(|rank| (rank, p)))
        .collect();
    splits.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(b.1)));
    for (_, p) in splits.into_iter().take(2) {
        if seen.insert(p.as_str()) {
            out.push(p.clone());
        }
    }
    out
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::engine::apk_verify::{extract_zip_entry_payload, find_zip_entry};
    use flate2::write::DeflateEncoder;
    use flate2::Compression;
    use std::io::Write;

    pub(crate) const TINY_PNG: &[u8] = b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR\x00\x00\x00\x01\x00\x00\x00\x01\x08\x06\x00\x00\x00\x1f\x15c4";
    pub(crate) const TINY_WEBP: &[u8] =
        b"RIFF\x14\x00\x00\x00WEBPVP8 \x08\x00\x00\x00\x00\x00\x00\x00";
    pub(crate) const TINY_JPEG: &[u8] = b"\xff\xd8\xff\xe0\x00\x10JFIF\x00";

    fn push_chunk(out: &mut Vec<u8>, chunk_type: u16, header_extra: &[u8], body: &[u8]) {
        let header_size = 8 + header_extra.len();
        let chunk_size = header_size + body.len();
        out.extend_from_slice(&chunk_type.to_le_bytes());
        out.extend_from_slice(&(header_size as u16).to_le_bytes());
        out.extend_from_slice(&(chunk_size as u32).to_le_bytes());
        out.extend_from_slice(header_extra);
        out.extend_from_slice(body);
    }

    pub(crate) fn build_string_pool(strings: &[&str], utf8: bool) -> Vec<u8> {
        let mut offsets = Vec::new();
        let mut data = Vec::new();
        for s in strings {
            offsets.push(data.len() as u32);
            if utf8 {
                let u16_len = s.encode_utf16().count();
                if u16_len >= 0x80 {
                    data.push(((u16_len >> 8) as u8) | 0x80);
                }
                data.push((u16_len & 0xff) as u8);
                let b = s.as_bytes();
                if b.len() >= 0x80 {
                    data.push(((b.len() >> 8) as u8) | 0x80);
                }
                data.push((b.len() & 0xff) as u8);
                data.extend_from_slice(b);
                data.push(0);
            } else {
                let units: Vec<u16> = s.encode_utf16().collect();
                data.extend_from_slice(&(units.len() as u16).to_le_bytes());
                for u in units {
                    data.extend_from_slice(&u.to_le_bytes());
                }
                data.extend_from_slice(&0u16.to_le_bytes());
            }
        }
        while data.len() % 4 != 0 {
            data.push(0);
        }
        let strings_start = 28 + strings.len() * 4;
        let mut header_extra = Vec::new();
        header_extra.extend_from_slice(&(strings.len() as u32).to_le_bytes());
        header_extra.extend_from_slice(&0u32.to_le_bytes()); // styleCount
        let flags: u32 = if utf8 { 1 << 8 } else { 0 };
        header_extra.extend_from_slice(&flags.to_le_bytes());
        header_extra.extend_from_slice(&(strings_start as u32).to_le_bytes());
        header_extra.extend_from_slice(&0u32.to_le_bytes()); // stylesStart

        let mut body = Vec::new();
        for off in offsets {
            body.extend_from_slice(&off.to_le_bytes());
        }
        body.extend_from_slice(&data);

        let mut out = Vec::new();
        push_chunk(&mut out, RES_STRING_POOL_TYPE, &header_extra, &body);
        out
    }

    pub(crate) struct TestAttr {
        pub ns: u32,
        pub name: u32,
        pub raw: u32,
        pub data_type: u8,
        pub data: u32,
    }

    pub(crate) fn push_start_elem(out: &mut Vec<u8>, ns: u32, name: u32, attrs: &[TestAttr]) {
        let mut header_extra = Vec::new();
        header_extra.extend_from_slice(&1u32.to_le_bytes()); // lineNumber
        header_extra.extend_from_slice(&NO_INDEX.to_le_bytes()); // comment
        let mut body = Vec::new();
        body.extend_from_slice(&ns.to_le_bytes());
        body.extend_from_slice(&name.to_le_bytes());
        body.extend_from_slice(&20u16.to_le_bytes()); // attrStart
        body.extend_from_slice(&20u16.to_le_bytes()); // attrSize
        body.extend_from_slice(&(attrs.len() as u16).to_le_bytes());
        body.extend_from_slice(&0u16.to_le_bytes()); // idIndex
        body.extend_from_slice(&0u16.to_le_bytes()); // classIndex
        body.extend_from_slice(&0u16.to_le_bytes()); // styleIndex
        for a in attrs {
            body.extend_from_slice(&a.ns.to_le_bytes());
            body.extend_from_slice(&a.name.to_le_bytes());
            body.extend_from_slice(&a.raw.to_le_bytes());
            body.extend_from_slice(&8u16.to_le_bytes());
            body.push(0);
            body.push(a.data_type);
            body.extend_from_slice(&a.data.to_le_bytes());
        }
        push_chunk(out, RES_XML_START_ELEMENT_TYPE, &header_extra, &body);
    }

    pub(crate) fn push_end_elem(out: &mut Vec<u8>, ns: u32, name: u32) {
        let mut header_extra = Vec::new();
        header_extra.extend_from_slice(&1u32.to_le_bytes());
        header_extra.extend_from_slice(&NO_INDEX.to_le_bytes());
        let mut body = Vec::new();
        body.extend_from_slice(&ns.to_le_bytes());
        body.extend_from_slice(&name.to_le_bytes());
        push_chunk(out, RES_XML_END_ELEMENT_TYPE, &header_extra, &body);
    }

    pub(crate) fn wrap_axml(inner: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        push_chunk(&mut out, RES_XML_TYPE, &[], inner);
        out
    }

    pub(crate) fn build_manifest_axml(
        app_icon: Option<u32>,
        app_round_icon: Option<u32>,
        app_banner: Option<u32>,
        activity_icon: Option<u32>,
        activity_category: Option<&str>,
    ) -> Vec<u8> {
        let strings = [
            "icon",
            "roundIcon",
            "banner",
            "name",
            ANDROID_NS_URI,
            "manifest",
            "application",
            "activity",
            "intent-filter",
            "action",
            "category",
            ACTION_MAIN,
            CATEGORY_LAUNCHER,
            CATEGORY_LEANBACK_LAUNCHER,
        ];
        let mut inner = build_string_pool(&strings, true);
        let mut map_body = Vec::new();
        for id in [
            ANDROID_ATTR_ICON,
            ANDROID_ATTR_ROUND_ICON,
            ANDROID_ATTR_BANNER,
            ANDROID_ATTR_NAME,
        ] {
            map_body.extend_from_slice(&id.to_le_bytes());
        }
        push_chunk(&mut inner, RES_XML_RESOURCE_MAP_TYPE, &[], &map_body);

        push_start_elem(&mut inner, NO_INDEX, 5, &[]); // manifest
        let mut app_attrs = Vec::new();
        if let Some(id) = app_icon {
            app_attrs.push(TestAttr {
                ns: 4,
                name: 0,
                raw: NO_INDEX,
                data_type: TYPE_REFERENCE,
                data: id,
            });
        }
        if let Some(id) = app_round_icon {
            app_attrs.push(TestAttr {
                ns: 4,
                name: 1,
                raw: NO_INDEX,
                data_type: TYPE_REFERENCE,
                data: id,
            });
        }
        if let Some(id) = app_banner {
            app_attrs.push(TestAttr {
                ns: 4,
                name: 2,
                raw: NO_INDEX,
                data_type: TYPE_REFERENCE,
                data: id,
            });
        }
        push_start_elem(&mut inner, NO_INDEX, 6, &app_attrs);
        if activity_icon.is_some() || activity_category.is_some() {
            let mut act_attrs = Vec::new();
            if let Some(id) = activity_icon {
                act_attrs.push(TestAttr {
                    ns: 4,
                    name: 0,
                    raw: NO_INDEX,
                    data_type: TYPE_REFERENCE,
                    data: id,
                });
            }
            push_start_elem(&mut inner, NO_INDEX, 7, &act_attrs);
            if let Some(cat) = activity_category {
                let cat_idx = if cat == CATEGORY_LEANBACK_LAUNCHER {
                    13
                } else {
                    12
                };
                push_start_elem(&mut inner, NO_INDEX, 8, &[]);
                push_start_elem(
                    &mut inner,
                    NO_INDEX,
                    9,
                    &[TestAttr {
                        ns: 4,
                        name: 3,
                        raw: 11,
                        data_type: TYPE_STRING,
                        data: 11,
                    }],
                );
                push_end_elem(&mut inner, NO_INDEX, 9);
                push_start_elem(
                    &mut inner,
                    NO_INDEX,
                    10,
                    &[TestAttr {
                        ns: 4,
                        name: 3,
                        raw: cat_idx,
                        data_type: TYPE_STRING,
                        data: cat_idx,
                    }],
                );
                push_end_elem(&mut inner, NO_INDEX, 10);
                push_end_elem(&mut inner, NO_INDEX, 8);
            }
            push_end_elem(&mut inner, NO_INDEX, 7);
        }
        push_end_elem(&mut inner, NO_INDEX, 6);
        push_end_elem(&mut inner, NO_INDEX, 5);
        wrap_axml(&inner)
    }

    pub(crate) fn build_adaptive_icon_axml(
        fg_res: u32,
        bg_color: Option<u32>,
        bg_res: Option<u32>,
    ) -> Vec<u8> {
        let strings = [
            "drawable",
            ANDROID_NS_URI,
            "adaptive-icon",
            "background",
            "foreground",
        ];
        let mut inner = build_string_pool(&strings, true);
        push_chunk(
            &mut inner,
            RES_XML_RESOURCE_MAP_TYPE,
            &[],
            &ANDROID_ATTR_DRAWABLE.to_le_bytes(),
        );
        push_start_elem(&mut inner, NO_INDEX, 2, &[]);
        if let Some(color) = bg_color {
            push_start_elem(
                &mut inner,
                NO_INDEX,
                3,
                &[TestAttr {
                    ns: 1,
                    name: 0,
                    raw: NO_INDEX,
                    data_type: TYPE_INT_COLOR_ARGB8,
                    data: color,
                }],
            );
            push_end_elem(&mut inner, NO_INDEX, 3);
        } else if let Some(res) = bg_res {
            push_start_elem(
                &mut inner,
                NO_INDEX,
                3,
                &[TestAttr {
                    ns: 1,
                    name: 0,
                    raw: NO_INDEX,
                    data_type: TYPE_REFERENCE,
                    data: res,
                }],
            );
            push_end_elem(&mut inner, NO_INDEX, 3);
        }
        push_start_elem(
            &mut inner,
            NO_INDEX,
            4,
            &[TestAttr {
                ns: 1,
                name: 0,
                raw: NO_INDEX,
                data_type: TYPE_REFERENCE,
                data: fg_res,
            }],
        );
        push_end_elem(&mut inner, NO_INDEX, 4);
        push_end_elem(&mut inner, NO_INDEX, 2);
        wrap_axml(&inner)
    }

    pub(crate) struct TestTypeChunk {
        pub type_id: u8,
        pub flags: u8,
        pub density: u16,
        pub entry_count: u32,
        pub entries: Vec<(u16, u8, u32)>, // (entry_idx, data_type, data)
        pub compact_entries: bool,
    }

    pub(crate) fn build_arsc(
        global_strings: &[&str],
        pkg_id: u32,
        types: &[TestTypeChunk],
    ) -> Vec<u8> {
        let mut pkg_body = Vec::new();
        for t in types {
            let mut entries_bytes = Vec::new();
            let mut rel_offsets: Vec<(u16, usize)> = Vec::new();
            for &(idx, data_type, data) in &t.entries {
                rel_offsets.push((idx, entries_bytes.len()));
                if t.compact_entries {
                    // Compact entry: key(2), flags(2 with data_type in high byte), data(4)
                    entries_bytes.extend_from_slice(&0u16.to_le_bytes());
                    let cflags = RES_TABLE_ENTRY_FLAG_COMPACT | ((data_type as u16) << 8);
                    entries_bytes.extend_from_slice(&cflags.to_le_bytes());
                    entries_bytes.extend_from_slice(&data.to_le_bytes());
                } else {
                    entries_bytes.extend_from_slice(&8u16.to_le_bytes()); // entry size
                    entries_bytes.extend_from_slice(&0u16.to_le_bytes()); // flags
                    entries_bytes.extend_from_slice(&0u32.to_le_bytes()); // key
                    entries_bytes.extend_from_slice(&8u16.to_le_bytes()); // Res_value size
                    entries_bytes.push(0); // res0
                    entries_bytes.push(data_type);
                    entries_bytes.extend_from_slice(&data.to_le_bytes());
                }
            }

            let mut offset_table = Vec::new();
            let mut effective_entry_count = t.entry_count;
            if (t.flags & RES_TABLE_TYPE_FLAG_SPARSE) != 0 {
                let mut sorted = rel_offsets.clone();
                sorted.sort_by_key(|(idx, _)| *idx);
                effective_entry_count = sorted.len() as u32;
                for (idx, off) in sorted {
                    offset_table.extend_from_slice(&idx.to_le_bytes());
                    offset_table.extend_from_slice(&((off / 4) as u16).to_le_bytes());
                }
            } else if (t.flags & RES_TABLE_TYPE_FLAG_OFFSET16) != 0 {
                for slot in 0..t.entry_count as u16 {
                    if let Some((_, off)) = rel_offsets.iter().find(|(i, _)| *i == slot) {
                        offset_table.extend_from_slice(&((off / 4) as u16).to_le_bytes());
                    } else {
                        offset_table.extend_from_slice(&0xffffu16.to_le_bytes());
                    }
                }
            } else {
                for slot in 0..t.entry_count as u16 {
                    if let Some((_, off)) = rel_offsets.iter().find(|(i, _)| *i == slot) {
                        offset_table.extend_from_slice(&(*off as u32).to_le_bytes());
                    } else {
                        offset_table.extend_from_slice(&NO_INDEX.to_le_bytes());
                    }
                }
            }
            while offset_table.len() % 4 != 0 {
                offset_table.push(0);
            }

            // ResTable_type header size = 8 + 12 + 48 (ResTable_config) = 68 bytes.
            let config_size = 48usize;
            let type_hdr_size = 20 + config_size;
            let entries_start = type_hdr_size + offset_table.len();
            let mut type_hdr_extra = Vec::new();
            type_hdr_extra.push(t.type_id);
            type_hdr_extra.push(t.flags);
            type_hdr_extra.extend_from_slice(&0u16.to_le_bytes());
            type_hdr_extra.extend_from_slice(&effective_entry_count.to_le_bytes());
            type_hdr_extra.extend_from_slice(&(entries_start as u32).to_le_bytes());
            let mut cfg = vec![0u8; config_size];
            cfg[0..4].copy_from_slice(&(config_size as u32).to_le_bytes());
            cfg[14..16].copy_from_slice(&t.density.to_le_bytes());
            type_hdr_extra.extend_from_slice(&cfg);

            let mut type_body = offset_table;
            type_body.extend_from_slice(&entries_bytes);
            push_chunk(
                &mut pkg_body,
                RES_TABLE_TYPE_TYPE,
                &type_hdr_extra,
                &type_body,
            );
        }

        // ResTable_package header extra = 280 bytes (total header = 288).
        let mut pkg_hdr_extra = vec![0u8; 280];
        pkg_hdr_extra[0..4].copy_from_slice(&pkg_id.to_le_bytes());
        let mut pkg_chunk = Vec::new();
        push_chunk(
            &mut pkg_chunk,
            RES_TABLE_PACKAGE_TYPE,
            &pkg_hdr_extra,
            &pkg_body,
        );

        let mut table_body = build_string_pool(global_strings, true);
        table_body.extend_from_slice(&pkg_chunk);
        let mut out = Vec::new();
        push_chunk(&mut out, RES_TABLE_TYPE, &1u32.to_le_bytes(), &table_body);
        out
    }

    pub(crate) fn build_zip(files: &[(&str, &[u8], bool)]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut cd = Vec::new();
        for &(name, payload, deflate) in files {
            let local_off = out.len() as u32;
            let (method, stored): (u16, Vec<u8>) = if deflate {
                let mut enc = DeflateEncoder::new(Vec::new(), Compression::default());
                enc.write_all(payload).unwrap();
                (8, enc.finish().unwrap())
            } else {
                (0, payload.to_vec())
            };
            // Local file header.
            out.extend_from_slice(&[0x50, 0x4b, 0x03, 0x04]);
            out.extend_from_slice(&20u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&method.to_le_bytes());
            out.extend_from_slice(&0u32.to_le_bytes());
            out.extend_from_slice(&0u32.to_le_bytes());
            out.extend_from_slice(&(stored.len() as u32).to_le_bytes());
            out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
            out.extend_from_slice(&(name.len() as u16).to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(name.as_bytes());
            out.extend_from_slice(&stored);

            // Central directory header.
            cd.extend_from_slice(&CENTRAL_ENTRY_SIG);
            cd.extend_from_slice(&20u16.to_le_bytes());
            cd.extend_from_slice(&20u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&method.to_le_bytes());
            cd.extend_from_slice(&0u32.to_le_bytes());
            cd.extend_from_slice(&0u32.to_le_bytes());
            cd.extend_from_slice(&(stored.len() as u32).to_le_bytes());
            cd.extend_from_slice(&(payload.len() as u32).to_le_bytes());
            cd.extend_from_slice(&(name.len() as u16).to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u32.to_le_bytes());
            cd.extend_from_slice(&local_off.to_le_bytes());
            cd.extend_from_slice(name.as_bytes());
        }
        let cd_off = out.len() as u32;
        let cd_len = cd.len() as u32;
        out.extend_from_slice(&cd);
        // EOCD.
        out.extend_from_slice(&[0x50, 0x4b, 0x05, 0x06]);
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&(files.len() as u16).to_le_bytes());
        out.extend_from_slice(&(files.len() as u16).to_le_bytes());
        out.extend_from_slice(&cd_len.to_le_bytes());
        out.extend_from_slice(&cd_off.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out
    }

    #[test]
    fn resolves_normal_png_and_aapt2_shortened_webp_via_manifest_and_arsc() {
        let manifest = build_manifest_axml(Some(0x7f0e_0000), None, None, None, None);
        let arsc = build_arsc(
            &["res/ab.webp", "res/cd.png"],
            0x7f,
            &[
                TestTypeChunk {
                    type_id: 0x0e,
                    flags: 0,
                    density: 160, // mdpi
                    entry_count: 1,
                    entries: vec![(0, TYPE_STRING, 1)],
                    compact_entries: false,
                },
                TestTypeChunk {
                    type_id: 0x0e,
                    flags: 0,
                    density: 480, // xxhdpi
                    entry_count: 1,
                    entries: vec![(0, TYPE_STRING, 0)],
                    compact_entries: false,
                },
            ],
        );
        let apk = build_zip(&[
            ("AndroidManifest.xml", &manifest, true),
            ("resources.arsc", &arsc, false),
            ("res/cd.png", TINY_PNG, false),
            ("res/ab.webp", TINY_WEBP, false),
        ]);
        let (cd_off, cd_len, _) = locate_apk_eocd(&apk, apk.len() as u64).unwrap();
        let cd = &apk[cd_off as usize..(cd_off + cd_len) as usize];
        let manifest_loc = find_zip_entry(cd, "AndroidManifest.xml").unwrap();
        let manifest_bytes = extract_zip_entry_payload(
            &apk[manifest_loc.local_header_offset as usize..],
            &manifest_loc,
            "AndroidManifest.xml",
        )
        .unwrap();
        let refs = parse_manifest_icon_refs(&manifest_bytes).unwrap();
        assert_eq!(refs.application_icon, Some(IconRef::Resource(0x7f0e_0000)));
        let candidates = resolve_resource_candidates(&arsc, &[0x7f0e_0000]);
        assert_eq!(candidates.len(), 2);
        assert_eq!(candidates[0].density, 480);
        assert_eq!(
            candidates[0].kind,
            IconCandidateKind::RasterPath("res/ab.webp".into())
        );
        assert_eq!(validate_raster_icon(TINY_WEBP), Some("image/webp"));
        assert_eq!(validate_raster_icon(TINY_PNG), Some("image/png"));
        assert_eq!(validate_raster_icon(TINY_JPEG), Some("image/jpeg"));
    }

    #[test]
    fn caps_candidates_when_many_configs_share_one_string() {
        let types: Vec<TestTypeChunk> = (0..2_000)
            .map(|_| TestTypeChunk {
                type_id: 0x0e,
                flags: 0,
                density: 480,
                entry_count: 1,
                entries: vec![(0, TYPE_STRING, 0)],
                compact_entries: false,
            })
            .collect();
        let shared = build_arsc(&["res/ab.png"], 0x7f, &types);
        assert_eq!(
            resolve_resource_candidates(&shared, &[0x7f0e_0000]).len(),
            MAX_RESOURCE_CANDIDATES
        );

        let long_path = format!("res/{}.png", "a".repeat(MAX_RESOURCE_PATH_BYTES));
        let long = build_arsc(&[&long_path], 0x7f, &types[..1]);
        assert!(resolve_resource_candidates(&long, &[0x7f0e_0000]).is_empty());
    }

    #[test]
    fn resolves_flag_offset16_flag_sparse_and_compact_arsc_entries() {
        let arsc = build_arsc(
            &["res/sparse.png", "res/off16.webp", "res/compact.png"],
            0x7f,
            &[
                TestTypeChunk {
                    type_id: 0x0e,
                    flags: RES_TABLE_TYPE_FLAG_SPARSE,
                    density: 320,
                    entry_count: 100,
                    entries: vec![(42, TYPE_STRING, 0)],
                    compact_entries: false,
                },
                TestTypeChunk {
                    type_id: 0x0e,
                    flags: RES_TABLE_TYPE_FLAG_OFFSET16,
                    density: 480,
                    entry_count: 50,
                    entries: vec![(42, TYPE_STRING, 1), (7, TYPE_STRING, 2)],
                    compact_entries: false,
                },
                TestTypeChunk {
                    type_id: 0x0f,
                    flags: RES_TABLE_TYPE_FLAG_OFFSET16,
                    density: 240,
                    entry_count: 4,
                    entries: vec![(2, TYPE_STRING, 2)],
                    compact_entries: true,
                },
            ],
        );
        let cands = resolve_resource_candidates(&arsc, &[0x7f0e_002a, 0x7f0f_0002]);
        assert_eq!(
            cands,
            vec![
                IconResourceCandidate {
                    resource_id: 0x7f0e_002a,
                    density: 480,
                    kind: IconCandidateKind::RasterPath("res/off16.webp".into()),
                },
                IconResourceCandidate {
                    resource_id: 0x7f0e_002a,
                    density: 320,
                    kind: IconCandidateKind::RasterPath("res/sparse.png".into()),
                },
                IconResourceCandidate {
                    resource_id: 0x7f0f_0002,
                    density: 240,
                    kind: IconCandidateKind::RasterPath("res/compact.png".into()),
                },
            ]
        );
    }

    #[test]
    fn parses_adaptive_icon_foreground_and_background_color() {
        let adaptive = build_adaptive_icon_axml(0x7f08_0001, Some(0xff10_2030), None);
        let parsed = parse_adaptive_icon_xml(&adaptive).unwrap();
        assert_eq!(parsed.foreground, Some(IconRef::Resource(0x7f08_0001)));
        assert_eq!(
            parsed.background,
            Some(AdaptiveBackground::Color("#102030".into()))
        );

        let arsc = build_arsc(
            &["res/fg.png", "res/bg.xml"],
            0x7f,
            &[
                TestTypeChunk {
                    type_id: 0x06,
                    flags: 0,
                    density: 0,
                    entry_count: 2,
                    entries: vec![
                        (0, TYPE_INT_COLOR_RGB8, 0x0011_2233),
                        (1, TYPE_INT_COLOR_ARGB8, 0x8044_5566),
                    ],
                    compact_entries: false,
                },
                TestTypeChunk {
                    type_id: 0x08,
                    flags: 0,
                    density: 480,
                    entry_count: 2,
                    entries: vec![(1, TYPE_STRING, 0)],
                    compact_entries: false,
                },
            ],
        );
        let colors = resolve_resource_candidates(&arsc, &[0x7f06_0000, 0x7f06_0001]);
        assert_eq!(colors[0].kind, IconCandidateKind::Color("#112233".into()));
        assert_eq!(colors[1].kind, IconCandidateKind::Color("#80445566".into()));
    }

    #[test]
    fn banner_fallback_and_launcher_activity_priority() {
        let manifest = build_manifest_axml(
            None,
            None,
            Some(0x7f08_0099),
            Some(0x7f0e_0005),
            Some(CATEGORY_LEANBACK_LAUNCHER),
        );
        let refs = parse_manifest_icon_refs(&manifest).unwrap();
        assert_eq!(
            refs.prioritized_refs(),
            vec![
                &IconRef::Resource(0x7f0e_0005),
                &IconRef::Resource(0x7f08_0099),
            ]
        );

        let banner_only = build_manifest_axml(None, None, Some(0x7f08_0099), None, None);
        let refs = parse_manifest_icon_refs(&banner_only).unwrap();
        assert_eq!(
            refs.prioritized_refs(),
            vec![&IconRef::Resource(0x7f08_0099)]
        );
    }

    #[test]
    fn density_split_selection_skips_abi_and_language_splits() {
        let paths = vec![
            "/data/app/~~abc/com.example.tv/base.apk".to_string(),
            "/data/app/~~abc/com.example.tv/split_config.arm64_v8a.apk".to_string(),
            "/data/app/~~abc/com.example.tv/split_config.en.apk".to_string(),
            "/data/app/~~abc/com.example.tv/split_config.hdpi.apk".to_string(),
            "/data/app/~~abc/com.example.tv/split_config.xxhdpi.apk".to_string(),
            "/data/app/~~abc/com.example.tv/split_config.xhdpi.apk".to_string(),
        ];
        assert_eq!(
            pick_apk_paths_for_icon(&paths),
            vec![
                "/data/app/~~abc/com.example.tv/base.apk".to_string(),
                "/data/app/~~abc/com.example.tv/split_config.xxhdpi.apk".to_string(),
                "/data/app/~~abc/com.example.tv/split_config.xhdpi.apk".to_string(),
            ]
        );
    }

    #[test]
    fn fallback_ranks_launcher_icons_over_banners_and_skips_layers() {
        let loc = |size: u64| ZipEntryLocation {
            local_header_offset: 0,
            compression_method: 0,
            compressed_size: size,
            uncompressed_size: size,
            name_len: 10,
        };
        let entries = vec![
            ("res/drawable-xhdpi/tv_banner.png".into(), loc(100)),
            (
                "res/mipmap-xxhdpi/ic_launcher_background.png".into(),
                loc(100),
            ),
            ("res/mipmap-hdpi/ic_launcher.png".into(), loc(100)),
            ("res/mipmap-xxhdpi/ic_launcher.png".into(), loc(100)),
            ("res/drawable-xxhdpi/bg.9.png".into(), loc(100)),
            (
                "res/mipmap-xxhdpi/oversized.png".into(),
                loc(MAX_ICON_BYTES as u64 + 1),
            ),
        ];
        assert_eq!(
            fallback_zip_icon_candidates(&entries),
            vec![
                "res/mipmap-xxhdpi/ic_launcher.png",
                "res/mipmap-hdpi/ic_launcher.png",
                "res/drawable-xhdpi/tv_banner.png",
            ]
        );
    }

    #[test]
    fn rejects_malformed_encrypted_oversized_and_non_image_payloads() {
        assert_eq!(validate_raster_icon(b""), None);
        assert_eq!(validate_raster_icon(b"<svg></svg>"), None);
        assert_eq!(validate_raster_icon(b"<?xml version='1.0'?>"), None);
        assert_eq!(validate_raster_icon(&vec![0u8; MAX_ICON_BYTES + 1]), None);
        let mut oversized_png = TINY_PNG.to_vec();
        oversized_png.resize(MAX_ICON_BYTES + 1, 0);
        assert_eq!(validate_raster_icon(&oversized_png), None);

        // Corrupt central directory signature.
        assert!(list_zip_entries(b"not a cd").is_none());

        // Encrypted entry rejected.
        let mut enc_cd = vec![0u8; CENTRAL_ENTRY_HEADER_LEN + 1];
        enc_cd[0..4].copy_from_slice(&CENTRAL_ENTRY_SIG);
        enc_cd[8..10].copy_from_slice(&1u16.to_le_bytes()); // flag bit 0 = encrypted
        enc_cd[28..30].copy_from_slice(&1u16.to_le_bytes());
        enc_cd[46] = b'a';
        assert!(list_zip_entries(&enc_cd).is_none());

        // ZIP64 sentinel rejected.
        let mut z64_cd = vec![0u8; CENTRAL_ENTRY_HEADER_LEN + 1];
        z64_cd[0..4].copy_from_slice(&CENTRAL_ENTRY_SIG);
        z64_cd[20..24].copy_from_slice(&u32::MAX.to_le_bytes());
        z64_cd[28..30].copy_from_slice(&1u16.to_le_bytes());
        z64_cd[46] = b'a';
        assert!(list_zip_entries(&z64_cd).is_none());

        // Oversized non-icon entry is skipped without failing the directory.
        let mut big_cd = vec![0u8; CENTRAL_ENTRY_HEADER_LEN + 11];
        big_cd[0..4].copy_from_slice(&CENTRAL_ENTRY_SIG);
        big_cd[24..28].copy_from_slice(&(MAX_ARSC_BYTES as u32 + 1).to_le_bytes());
        big_cd[28..30].copy_from_slice(&11u16.to_le_bytes());
        big_cd[46..].copy_from_slice(b"classes.dex");
        assert_eq!(list_zip_entries(&big_cd), Some(Vec::new()));

        // Malformed AXML / ARSC return empty/None cleanly.
        assert!(parse_manifest_icon_refs(b"garbage").is_none());
        assert!(parse_adaptive_icon_xml(b"garbage").is_none());
        assert!(resolve_resource_candidates(b"garbage", &[0x7f0e_0000]).is_empty());
    }
}
