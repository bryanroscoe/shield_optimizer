//! Hand-written `quick-protobuf` codecs for `proto/polo.proto`.

use quick_protobuf::sizeofs::{sizeof_len, sizeof_varint};
use quick_protobuf::{
    BytesReader, MessageRead, MessageWrite, Result as PbResult, Writer, WriterBackend,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum PoloStatus {
    Ok = 200,
    Error = 400,
    BadConfiguration = 401,
    BadSecret = 402,
}

impl From<i32> for PoloStatus {
    fn from(v: i32) -> Self {
        match v {
            200 => Self::Ok,
            401 => Self::BadConfiguration,
            402 => Self::BadSecret,
            _ => Self::Error,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum RoleType {
    Input = 1,
    Output = 2,
}

impl From<i32> for RoleType {
    fn from(v: i32) -> Self {
        match v {
            2 => Self::Output,
            _ => Self::Input,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum EncodingType {
    Unknown = 0,
    Alphanumeric = 1,
    Numeric = 2,
    Hexadecimal = 3,
    Qrcode = 4,
}

impl From<i32> for EncodingType {
    fn from(v: i32) -> Self {
        match v {
            1 => Self::Alphanumeric,
            2 => Self::Numeric,
            3 => Self::Hexadecimal,
            4 => Self::Qrcode,
            _ => Self::Unknown,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct OuterMessage {
    pub protocol_version: Option<u32>,
    pub status: Option<i32>,
    pub pairing_request: Option<PairingRequest>,
    pub pairing_request_ack: Option<PairingRequestAck>,
    pub options: Option<Options>,
    pub configuration: Option<Configuration>,
    pub configuration_ack: Option<ConfigurationAck>,
    pub secret: Option<Secret>,
    pub secret_ack: Option<SecretAck>,
}

impl<'a> MessageRead<'a> for OuterMessage {
    fn from_reader(r: &mut BytesReader, bytes: &'a [u8]) -> PbResult<Self> {
        let mut msg = Self::default();
        while !r.is_eof() {
            match r.next_tag(bytes)? {
                8 => msg.protocol_version = Some(r.read_uint32(bytes)?),
                16 => msg.status = Some(r.read_enum(bytes)?),
                82 => msg.pairing_request = Some(r.read_message::<PairingRequest>(bytes)?),
                90 => msg.pairing_request_ack = Some(r.read_message::<PairingRequestAck>(bytes)?),
                162 => msg.options = Some(r.read_message::<Options>(bytes)?),
                242 => msg.configuration = Some(r.read_message::<Configuration>(bytes)?),
                250 => msg.configuration_ack = Some(r.read_message::<ConfigurationAck>(bytes)?),
                322 => msg.secret = Some(r.read_message::<Secret>(bytes)?),
                330 => msg.secret_ack = Some(r.read_message::<SecretAck>(bytes)?),
                t => {
                    r.read_unknown(bytes, t)?;
                }
            }
        }
        Ok(msg)
    }
}

impl MessageWrite for OuterMessage {
    fn get_size(&self) -> usize {
        self.protocol_version
            .as_ref()
            .map_or(0, |m| 1 + sizeof_varint(*m as u64))
            + self
                .status
                .as_ref()
                .map_or(0, |m| 1 + sizeof_varint(*m as u64))
            + self
                .pairing_request
                .as_ref()
                .map_or(0, |m| 1 + sizeof_len(m.get_size()))
            + self
                .pairing_request_ack
                .as_ref()
                .map_or(0, |m| 1 + sizeof_len(m.get_size()))
            + self
                .options
                .as_ref()
                .map_or(0, |m| 2 + sizeof_len(m.get_size()))
            + self
                .configuration
                .as_ref()
                .map_or(0, |m| 2 + sizeof_len(m.get_size()))
            + self
                .configuration_ack
                .as_ref()
                .map_or(0, |m| 2 + sizeof_len(m.get_size()))
            + self
                .secret
                .as_ref()
                .map_or(0, |m| 2 + sizeof_len(m.get_size()))
            + self
                .secret_ack
                .as_ref()
                .map_or(0, |m| 2 + sizeof_len(m.get_size()))
    }

    fn write_message<W: WriterBackend>(&self, w: &mut Writer<W>) -> PbResult<()> {
        if let Some(v) = self.protocol_version {
            w.write_with_tag(8, |w| w.write_uint32(v))?;
        }
        if let Some(v) = self.status {
            w.write_with_tag(16, |w| w.write_enum(v))?;
        }
        if let Some(ref m) = self.pairing_request {
            w.write_with_tag(82, |w| w.write_message(m))?;
        }
        if let Some(ref m) = self.pairing_request_ack {
            w.write_with_tag(90, |w| w.write_message(m))?;
        }
        if let Some(ref m) = self.options {
            w.write_with_tag(162, |w| w.write_message(m))?;
        }
        if let Some(ref m) = self.configuration {
            w.write_with_tag(242, |w| w.write_message(m))?;
        }
        if let Some(ref m) = self.configuration_ack {
            w.write_with_tag(250, |w| w.write_message(m))?;
        }
        if let Some(ref m) = self.secret {
            w.write_with_tag(322, |w| w.write_message(m))?;
        }
        if let Some(ref m) = self.secret_ack {
            w.write_with_tag(330, |w| w.write_message(m))?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PairingRequest {
    pub service_name: Option<String>,
    pub client_name: Option<String>,
}

impl<'a> MessageRead<'a> for PairingRequest {
    fn from_reader(r: &mut BytesReader, bytes: &'a [u8]) -> PbResult<Self> {
        let mut msg = Self::default();
        while !r.is_eof() {
            match r.next_tag(bytes)? {
                10 => msg.service_name = Some(r.read_string(bytes)?.to_string()),
                18 => msg.client_name = Some(r.read_string(bytes)?.to_string()),
                t => {
                    r.read_unknown(bytes, t)?;
                }
            }
        }
        Ok(msg)
    }
}

impl MessageWrite for PairingRequest {
    fn get_size(&self) -> usize {
        self.service_name
            .as_ref()
            .map_or(0, |s| 1 + sizeof_len(s.len()))
            + self
                .client_name
                .as_ref()
                .map_or(0, |s| 1 + sizeof_len(s.len()))
    }

    fn write_message<W: WriterBackend>(&self, w: &mut Writer<W>) -> PbResult<()> {
        if let Some(ref s) = self.service_name {
            w.write_with_tag(10, |w| w.write_string(s))?;
        }
        if let Some(ref s) = self.client_name {
            w.write_with_tag(18, |w| w.write_string(s))?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PairingRequestAck {
    pub server_name: Option<String>,
}

impl<'a> MessageRead<'a> for PairingRequestAck {
    fn from_reader(r: &mut BytesReader, bytes: &'a [u8]) -> PbResult<Self> {
        let mut msg = Self::default();
        while !r.is_eof() {
            match r.next_tag(bytes)? {
                10 => msg.server_name = Some(r.read_string(bytes)?.to_string()),
                t => {
                    r.read_unknown(bytes, t)?;
                }
            }
        }
        Ok(msg)
    }
}

impl MessageWrite for PairingRequestAck {
    fn get_size(&self) -> usize {
        self.server_name
            .as_ref()
            .map_or(0, |s| 1 + sizeof_len(s.len()))
    }

    fn write_message<W: WriterBackend>(&self, w: &mut Writer<W>) -> PbResult<()> {
        if let Some(ref s) = self.server_name {
            w.write_with_tag(10, |w| w.write_string(s))?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Encoding {
    pub encoding_type: Option<i32>,
    pub symbol_length: Option<u32>,
}

impl<'a> MessageRead<'a> for Encoding {
    fn from_reader(r: &mut BytesReader, bytes: &'a [u8]) -> PbResult<Self> {
        let mut msg = Self::default();
        while !r.is_eof() {
            match r.next_tag(bytes)? {
                8 => msg.encoding_type = Some(r.read_enum(bytes)?),
                16 => msg.symbol_length = Some(r.read_uint32(bytes)?),
                t => {
                    r.read_unknown(bytes, t)?;
                }
            }
        }
        Ok(msg)
    }
}

impl MessageWrite for Encoding {
    fn get_size(&self) -> usize {
        self.encoding_type
            .as_ref()
            .map_or(0, |m| 1 + sizeof_varint(*m as u64))
            + self
                .symbol_length
                .as_ref()
                .map_or(0, |m| 1 + sizeof_varint(*m as u64))
    }

    fn write_message<W: WriterBackend>(&self, w: &mut Writer<W>) -> PbResult<()> {
        if let Some(v) = self.encoding_type {
            w.write_with_tag(8, |w| w.write_enum(v))?;
        }
        if let Some(v) = self.symbol_length {
            w.write_with_tag(16, |w| w.write_uint32(v))?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Options {
    pub input_encodings: Vec<Encoding>,
    pub output_encodings: Vec<Encoding>,
    pub preferred_role: Option<i32>,
}

impl<'a> MessageRead<'a> for Options {
    fn from_reader(r: &mut BytesReader, bytes: &'a [u8]) -> PbResult<Self> {
        let mut msg = Self::default();
        while !r.is_eof() {
            match r.next_tag(bytes)? {
                10 => msg.input_encodings.push(r.read_message::<Encoding>(bytes)?),
                18 => msg
                    .output_encodings
                    .push(r.read_message::<Encoding>(bytes)?),
                24 => msg.preferred_role = Some(r.read_enum(bytes)?),
                t => {
                    r.read_unknown(bytes, t)?;
                }
            }
        }
        Ok(msg)
    }
}

impl MessageWrite for Options {
    fn get_size(&self) -> usize {
        self.input_encodings
            .iter()
            .map(|m| 1 + sizeof_len(m.get_size()))
            .sum::<usize>()
            + self
                .output_encodings
                .iter()
                .map(|m| 1 + sizeof_len(m.get_size()))
                .sum::<usize>()
            + self
                .preferred_role
                .as_ref()
                .map_or(0, |m| 1 + sizeof_varint(*m as u64))
    }

    fn write_message<W: WriterBackend>(&self, w: &mut Writer<W>) -> PbResult<()> {
        for m in &self.input_encodings {
            w.write_with_tag(10, |w| w.write_message(m))?;
        }
        for m in &self.output_encodings {
            w.write_with_tag(18, |w| w.write_message(m))?;
        }
        if let Some(v) = self.preferred_role {
            w.write_with_tag(24, |w| w.write_enum(v))?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Configuration {
    pub encoding: Option<Encoding>,
    pub client_role: Option<i32>,
}

impl<'a> MessageRead<'a> for Configuration {
    fn from_reader(r: &mut BytesReader, bytes: &'a [u8]) -> PbResult<Self> {
        let mut msg = Self::default();
        while !r.is_eof() {
            match r.next_tag(bytes)? {
                10 => msg.encoding = Some(r.read_message::<Encoding>(bytes)?),
                16 => msg.client_role = Some(r.read_enum(bytes)?),
                t => {
                    r.read_unknown(bytes, t)?;
                }
            }
        }
        Ok(msg)
    }
}

impl MessageWrite for Configuration {
    fn get_size(&self) -> usize {
        self.encoding
            .as_ref()
            .map_or(0, |m| 1 + sizeof_len(m.get_size()))
            + self
                .client_role
                .as_ref()
                .map_or(0, |m| 1 + sizeof_varint(*m as u64))
    }

    fn write_message<W: WriterBackend>(&self, w: &mut Writer<W>) -> PbResult<()> {
        if let Some(ref m) = self.encoding {
            w.write_with_tag(10, |w| w.write_message(m))?;
        }
        if let Some(v) = self.client_role {
            w.write_with_tag(16, |w| w.write_enum(v))?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ConfigurationAck {}

impl<'a> MessageRead<'a> for ConfigurationAck {
    fn from_reader(r: &mut BytesReader, bytes: &'a [u8]) -> PbResult<Self> {
        while !r.is_eof() {
            let t = r.next_tag(bytes)?;
            r.read_unknown(bytes, t)?;
        }
        Ok(Self {})
    }
}

impl MessageWrite for ConfigurationAck {
    fn get_size(&self) -> usize {
        0
    }

    fn write_message<W: WriterBackend>(&self, _w: &mut Writer<W>) -> PbResult<()> {
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Secret {
    pub secret: Option<Vec<u8>>,
}

impl<'a> MessageRead<'a> for Secret {
    fn from_reader(r: &mut BytesReader, bytes: &'a [u8]) -> PbResult<Self> {
        let mut msg = Self::default();
        while !r.is_eof() {
            match r.next_tag(bytes)? {
                10 => msg.secret = Some(r.read_bytes(bytes)?.to_vec()),
                t => {
                    r.read_unknown(bytes, t)?;
                }
            }
        }
        Ok(msg)
    }
}

impl MessageWrite for Secret {
    fn get_size(&self) -> usize {
        self.secret.as_ref().map_or(0, |b| 1 + sizeof_len(b.len()))
    }

    fn write_message<W: WriterBackend>(&self, w: &mut Writer<W>) -> PbResult<()> {
        if let Some(ref b) = self.secret {
            w.write_with_tag(10, |w| w.write_bytes(b))?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SecretAck {
    pub secret: Option<Vec<u8>>,
}

impl<'a> MessageRead<'a> for SecretAck {
    fn from_reader(r: &mut BytesReader, bytes: &'a [u8]) -> PbResult<Self> {
        let mut msg = Self::default();
        while !r.is_eof() {
            match r.next_tag(bytes)? {
                10 => msg.secret = Some(r.read_bytes(bytes)?.to_vec()),
                t => {
                    r.read_unknown(bytes, t)?;
                }
            }
        }
        Ok(msg)
    }
}

impl MessageWrite for SecretAck {
    fn get_size(&self) -> usize {
        self.secret.as_ref().map_or(0, |b| 1 + sizeof_len(b.len()))
    }

    fn write_message<W: WriterBackend>(&self, w: &mut Writer<W>) -> PbResult<()> {
        if let Some(ref b) = self.secret {
            w.write_with_tag(10, |w| w.write_bytes(b))?;
        }
        Ok(())
    }
}
