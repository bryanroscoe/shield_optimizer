//! Pure length-delimited frame encoder/decoder (`varint(len) || protobuf`).

use crate::Error;

/// Maximum wire size permitted for a single protobuf payload (64 KiB).
pub const MAX_FRAME_LEN: usize = 65_536;

/// Encode a protobuf payload prefixed with its base-128 varint length.
pub fn encode_frame(payload: &[u8]) -> Result<Vec<u8>, Error> {
    if payload.len() > MAX_FRAME_LEN {
        return Err(Error::FrameTooLarge);
    }
    let mut out = Vec::with_capacity(5 + payload.len());
    let mut n = payload.len() as u32;
    while n >= 0x80 {
        out.push(((n & 0x7f) as u8) | 0x80);
        n >>= 7;
    }
    out.push(n as u8);
    out.extend_from_slice(payload);
    Ok(out)
}

/// Incremental decoder for `varint(len) || payload` frames.
#[derive(Debug, Default)]
pub struct FrameDecoder {
    buf: Vec<u8>,
}

impl FrameDecoder {
    pub fn new() -> Self {
        Self::default()
    }

    /// Append newly received bytes from the stream.
    pub fn push(&mut self, bytes: &[u8]) {
        self.buf.extend_from_slice(bytes);
    }

    /// Try to extract the next complete payload frame from buffered bytes.
    pub fn next_frame(&mut self) -> Result<Option<Vec<u8>>, Error> {
        let Some((len, header_len)) = parse_varint_len(&self.buf)? else {
            return Ok(None);
        };
        if len > MAX_FRAME_LEN {
            return Err(Error::FrameTooLarge);
        }
        let total = header_len + len;
        if self.buf.len() < total {
            return Ok(None);
        }
        let payload = self.buf[header_len..total].to_vec();
        self.buf.drain(..total);
        Ok(Some(payload))
    }
}

fn parse_varint_len(buf: &[u8]) -> Result<Option<(usize, usize)>, Error> {
    let mut value: u64 = 0;
    for (idx, &byte) in buf.iter().enumerate() {
        if idx >= 5 {
            return Err(Error::Protocol("Frame length varint exceeds 5 bytes."));
        }
        if idx == 4 && (byte & 0x80) != 0 {
            return Err(Error::Protocol("Frame length varint exceeds 5 bytes."));
        }
        value |= u64::from(byte & 0x7f) << (idx * 7);
        if (byte & 0x80) == 0 {
            let len = usize::try_from(value)
                .map_err(|_| Error::Protocol("Frame length overflows platform pointer width."))?;
            return Ok(Some((len, idx + 1)));
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::{encode_frame, FrameDecoder, MAX_FRAME_LEN};
    use crate::Error;

    #[test]
    fn round_trips_boundary_lengths() {
        for len in [0usize, 1, 127, 128, 16_383, 16_384, MAX_FRAME_LEN] {
            let payload = vec![0xab; len];
            let wire = encode_frame(&payload).unwrap();
            let mut dec = FrameDecoder::new();
            dec.push(&wire);
            assert_eq!(dec.next_frame().unwrap(), Some(payload));
            assert_eq!(dec.next_frame().unwrap(), None);
        }
        // Check varint 2^21 decoding directly without allocating 2 MiB as valid (should trigger FrameTooLarge).
        let mut dec = FrameDecoder::new();
        // 2^21 = 0x20_0000 -> varint [0x80, 0x80, 0x80, 0x01]
        dec.push(&[0x80, 0x80, 0x80, 0x01]);
        assert_eq!(dec.next_frame(), Err(Error::FrameTooLarge));
    }

    #[test]
    fn rejects_six_byte_varint_and_oversized_frames() {
        let mut dec = FrameDecoder::new();
        dec.push(&[0x80, 0x80, 0x80, 0x80, 0x80, 0x01]);
        assert_eq!(
            dec.next_frame(),
            Err(Error::Protocol("Frame length varint exceeds 5 bytes."))
        );

        let too_big = vec![0u8; MAX_FRAME_LEN + 1];
        assert_eq!(encode_frame(&too_big), Err(Error::FrameTooLarge));
    }

    #[test]
    fn handles_split_reads_across_varint_and_payload() {
        let p1 = b"hello".to_vec();
        let p2 = vec![0x42; 300];
        let mut wire = encode_frame(&p1).unwrap();
        wire.extend(encode_frame(&p2).unwrap());

        let mut dec = FrameDecoder::new();
        let mut decoded = Vec::new();
        for chunk in wire.chunks(1) {
            dec.push(chunk);
            while let Some(frame) = dec.next_frame().unwrap() {
                decoded.push(frame);
            }
        }
        assert_eq!(decoded, vec![p1, p2]);
    }

    #[test]
    fn keeps_truncated_varint_pending() {
        let mut dec = FrameDecoder::new();
        dec.push(&[0x80]);
        assert_eq!(dec.next_frame().unwrap(), None);
        dec.push(&[0x01]); // 128
        dec.push(&[9; 127]);
        assert_eq!(dec.next_frame().unwrap(), None);
        dec.push(&[9]);
        assert_eq!(dec.next_frame().unwrap(), Some(vec![9; 128]));
    }
}
