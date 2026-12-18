//! Pure `quick-protobuf` message serializers/deserializers for Polo pairing
//! and Android TV Remote v2 control.

pub mod pairing;
pub mod remote;

use crate::Error;
use quick_protobuf::{BytesReader, MessageRead, MessageWrite, Writer};

/// Serialize any protobuf message into bytes.
pub fn encode_msg<M: MessageWrite>(msg: &M) -> Result<Vec<u8>, Error> {
    let mut buf = Vec::with_capacity(msg.get_size());
    let mut writer = Writer::new(&mut buf);
    msg.write_message(&mut writer)
        .map_err(|_| Error::Protocol("Failed to encode protobuf message."))?;
    Ok(buf)
}

/// Deserialize any protobuf message from bytes, skipping unknown fields.
pub fn decode_msg<'a, M: MessageRead<'a>>(bytes: &'a [u8]) -> Result<M, Error> {
    let mut reader = BytesReader::from_bytes(bytes);
    M::from_reader(&mut reader, bytes)
        .map_err(|_| Error::Protocol("Malformed protobuf payload from TV."))
}
