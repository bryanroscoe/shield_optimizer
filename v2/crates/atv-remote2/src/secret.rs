//! Pure Polo pairing secret computation and 6-hex code parsing.

use rsa::traits::PublicKeyParts as _;
use rsa::RsaPublicKey;
use sha2::{Digest as _, Sha256};
use std::str::FromStr;

use crate::Error;

/// Parsed 6-character hexadecimal pairing code shown on the TV screen.
///
/// The first byte (`check`) equals `SHA256(...)[0]`, allowing local typo
/// detection before writing any frame over the pairing socket.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PairingCode {
    pub check: u8,
    pub nonce: [u8; 2],
}

impl FromStr for PairingCode {
    type Err = Error;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let compact: String = s.chars().filter(|c| !c.is_whitespace()).collect();
        if compact.len() != 6 || !compact.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(Error::InvalidInput(
                "Pairing code must be 6 hexadecimal characters.",
            ));
        }
        let bytes = hex::decode(&compact).map_err(|_| Error::BadCode)?;
        if bytes.len() != 3 {
            return Err(Error::BadCode);
        }
        Ok(Self {
            check: bytes[0],
            nonce: [bytes[1], bytes[2]],
        })
    }
}

/// Encode a positive multi-precision integer in minimal unsigned big-endian form
/// (matching Google's `strip_leading_zeroes` / Java `BigInteger.toByteArray` minus
/// any DER sign prefix `0x00`).
pub fn rsa_component_bytes(value: &[u8]) -> &[u8] {
    let stripped = match value.iter().position(|&b| b != 0) {
        Some(pos) => &value[pos..],
        None => &[0],
    };
    stripped
}

/// Compute the 32-byte Polo pairing secret from both RSA public keys and the
/// TV's 6-hex code.
///
/// Returns [`Error::BadCode`] locally when the leading check byte does not
/// match `digest[0]`, so callers avoid burning the TV's active pairing window on
/// a typo.
pub fn pairing_secret(
    client_rsa: &RsaPublicKey,
    server_rsa: &RsaPublicKey,
    code: &PairingCode,
) -> Result<[u8; 32], Error> {
    let client_n = client_rsa.n().to_bytes_be();
    let client_e = client_rsa.e().to_bytes_be();
    let server_n = server_rsa.n().to_bytes_be();
    let server_e = server_rsa.e().to_bytes_be();

    let mut hasher = Sha256::new();
    hasher.update(rsa_component_bytes(&client_n));
    hasher.update(rsa_component_bytes(&client_e));
    hasher.update(rsa_component_bytes(&server_n));
    hasher.update(rsa_component_bytes(&server_e));
    hasher.update(code.nonce);
    let digest: [u8; 32] = hasher.finalize().into();

    if digest[0] != code.check {
        return Err(Error::BadCode);
    }
    Ok(digest)
}

#[cfg(test)]
mod tests {
    use super::{pairing_secret, rsa_component_bytes, PairingCode};
    use crate::Error;
    use rsa::{BigUint, RsaPublicKey};
    use sha2::{Digest as _, Sha256};

    #[test]
    fn parses_case_insensitive_and_whitespace_codes() {
        let upper: PairingCode = "AB12CD".parse().unwrap();
        let lower: PairingCode = "  ab 12\tcd ".parse().unwrap();
        assert_eq!(upper, lower);
        assert_eq!(upper.check, 0xAB);
        assert_eq!(upper.nonce, [0x12, 0xCD]);

        assert!("12345".parse::<PairingCode>().is_err());
        assert!("12345G".parse::<PairingCode>().is_err());
        assert!("1234567".parse::<PairingCode>().is_err());
    }

    #[test]
    fn strips_leading_sign_zeroes() {
        assert_eq!(rsa_component_bytes(&[0x00, 0x80, 0x01]), &[0x80, 0x01]);
        assert_eq!(
            rsa_component_bytes(&[0x00, 0x00, 0x01, 0x00, 0x01]),
            &[0x01, 0x00, 0x01]
        );
        assert_eq!(rsa_component_bytes(&[0x00, 0x00]), &[0x00]);
    }

    #[test]
    fn matches_independent_sha256_and_rejects_wrong_check_byte() {
        // Construct two valid odd RSA public keys with high bit set on modulus so
        // DER representation would have carried a leading 0x00 sign byte.
        let mut n1_bytes = vec![0xaa; 64];
        n1_bytes[0] = 0xd1;
        n1_bytes[63] = 0xff;
        let mut n2_bytes = vec![0xbb; 64];
        n2_bytes[0] = 0xe0;
        n2_bytes[63] = 0xf1;
        let n1 = BigUint::from_bytes_be(&n1_bytes);
        let n2 = BigUint::from_bytes_be(&n2_bytes);
        let e = BigUint::from(65_537u32);
        let client_pub = RsaPublicKey::new(n1.clone(), e.clone()).unwrap();
        let server_pub = RsaPublicKey::new(n2.clone(), e).unwrap();

        let nonce = [0x4a, 0xc9];
        let mut h = Sha256::new();
        h.update(n1.to_bytes_be());
        h.update([0x01, 0x00, 0x01]);
        h.update(n2.to_bytes_be());
        h.update([0x01, 0x00, 0x01]);
        h.update(nonce);
        let expected: [u8; 32] = h.finalize().into();

        let good_code: PairingCode = format!("{:02x}{:02x}{:02x}", expected[0], nonce[0], nonce[1])
            .parse()
            .unwrap();
        assert_eq!(
            pairing_secret(&client_pub, &server_pub, &good_code).unwrap(),
            expected
        );

        let bad_code = PairingCode {
            check: expected[0].wrapping_add(1),
            nonce,
        };
        assert_eq!(
            pairing_secret(&client_pub, &server_pub, &bad_code),
            Err(Error::BadCode)
        );
    }
}
