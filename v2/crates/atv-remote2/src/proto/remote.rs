//! Hand-written `quick-protobuf` codecs for `proto/remotemessage.proto`.

use quick_protobuf::sizeofs::{sizeof_int32, sizeof_len, sizeof_varint};
use quick_protobuf::{
    BytesReader, MessageRead, MessageWrite, Result as PbResult, Writer, WriterBackend,
};

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RemoteMessage {
    pub remote_configure: Option<RemoteConfigure>,
    pub remote_set_active: Option<RemoteSetActive>,
    pub remote_error: Option<Box<RemoteError>>,
    pub remote_ping_request: Option<RemotePingRequest>,
    pub remote_ping_response: Option<RemotePingResponse>,
    pub remote_key_inject: Option<RemoteKeyInject>,
    pub remote_ime_key_inject: Option<RemoteImeKeyInject>,
    pub remote_ime_batch_edit: Option<RemoteImeBatchEdit>,
    pub remote_ime_show_request: Option<RemoteImeShowRequest>,
    pub remote_start: Option<RemoteStart>,
    pub remote_set_volume_level: Option<RemoteSetVolumeLevel>,
    pub remote_app_link_launch_request: Option<RemoteAppLinkLaunchRequest>,
}

impl<'a> MessageRead<'a> for RemoteMessage {
    fn from_reader(r: &mut BytesReader, bytes: &'a [u8]) -> PbResult<Self> {
        let mut msg = Self::default();
        while !r.is_eof() {
            match r.next_tag(bytes)? {
                10 => msg.remote_configure = Some(r.read_message::<RemoteConfigure>(bytes)?),
                18 => msg.remote_set_active = Some(r.read_message::<RemoteSetActive>(bytes)?),
                26 => msg.remote_error = Some(Box::new(r.read_message::<RemoteError>(bytes)?)),
                66 => msg.remote_ping_request = Some(r.read_message::<RemotePingRequest>(bytes)?),
                74 => msg.remote_ping_response = Some(r.read_message::<RemotePingResponse>(bytes)?),
                82 => msg.remote_key_inject = Some(r.read_message::<RemoteKeyInject>(bytes)?),
                162 => {
                    msg.remote_ime_key_inject = Some(r.read_message::<RemoteImeKeyInject>(bytes)?)
                }
                170 => {
                    msg.remote_ime_batch_edit = Some(r.read_message::<RemoteImeBatchEdit>(bytes)?)
                }
                178 => {
                    msg.remote_ime_show_request =
                        Some(r.read_message::<RemoteImeShowRequest>(bytes)?)
                }
                322 => msg.remote_start = Some(r.read_message::<RemoteStart>(bytes)?),
                402 => {
                    msg.remote_set_volume_level =
                        Some(r.read_message::<RemoteSetVolumeLevel>(bytes)?)
                }
                722 => {
                    msg.remote_app_link_launch_request =
                        Some(r.read_message::<RemoteAppLinkLaunchRequest>(bytes)?)
                }
                t => {
                    r.read_unknown(bytes, t)?;
                }
            }
        }
        Ok(msg)
    }
}

impl MessageWrite for RemoteMessage {
    fn get_size(&self) -> usize {
        self.remote_configure
            .as_ref()
            .map_or(0, |m| 1 + sizeof_len(m.get_size()))
            + self
                .remote_set_active
                .as_ref()
                .map_or(0, |m| 1 + sizeof_len(m.get_size()))
            + self
                .remote_error
                .as_ref()
                .map_or(0, |m| 1 + sizeof_len(m.get_size()))
            + self
                .remote_ping_request
                .as_ref()
                .map_or(0, |m| 1 + sizeof_len(m.get_size()))
            + self
                .remote_ping_response
                .as_ref()
                .map_or(0, |m| 1 + sizeof_len(m.get_size()))
            + self
                .remote_key_inject
                .as_ref()
                .map_or(0, |m| 1 + sizeof_len(m.get_size()))
            + self
                .remote_ime_key_inject
                .as_ref()
                .map_or(0, |m| 2 + sizeof_len(m.get_size()))
            + self
                .remote_ime_batch_edit
                .as_ref()
                .map_or(0, |m| 2 + sizeof_len(m.get_size()))
            + self
                .remote_ime_show_request
                .as_ref()
                .map_or(0, |m| 2 + sizeof_len(m.get_size()))
            + self
                .remote_start
                .as_ref()
                .map_or(0, |m| 2 + sizeof_len(m.get_size()))
            + self
                .remote_set_volume_level
                .as_ref()
                .map_or(0, |m| 2 + sizeof_len(m.get_size()))
            + self
                .remote_app_link_launch_request
                .as_ref()
                .map_or(0, |m| 2 + sizeof_len(m.get_size()))
    }

    fn write_message<W: WriterBackend>(&self, w: &mut Writer<W>) -> PbResult<()> {
        if let Some(ref m) = self.remote_configure {
            w.write_with_tag(10, |w| w.write_message(m))?;
        }
        if let Some(ref m) = self.remote_set_active {
            w.write_with_tag(18, |w| w.write_message(m))?;
        }
        if let Some(ref m) = self.remote_error {
            w.write_with_tag(26, |w| w.write_message(&**m))?;
        }
        if let Some(ref m) = self.remote_ping_request {
            w.write_with_tag(66, |w| w.write_message(m))?;
        }
        if let Some(ref m) = self.remote_ping_response {
            w.write_with_tag(74, |w| w.write_message(m))?;
        }
        if let Some(ref m) = self.remote_key_inject {
            w.write_with_tag(82, |w| w.write_message(m))?;
        }
        if let Some(ref m) = self.remote_ime_key_inject {
            w.write_with_tag(162, |w| w.write_message(m))?;
        }
        if let Some(ref m) = self.remote_ime_batch_edit {
            w.write_with_tag(170, |w| w.write_message(m))?;
        }
        if let Some(ref m) = self.remote_ime_show_request {
            w.write_with_tag(178, |w| w.write_message(m))?;
        }
        if let Some(ref m) = self.remote_start {
            w.write_with_tag(322, |w| w.write_message(m))?;
        }
        if let Some(ref m) = self.remote_set_volume_level {
            w.write_with_tag(402, |w| w.write_message(m))?;
        }
        if let Some(ref m) = self.remote_app_link_launch_request {
            w.write_with_tag(722, |w| w.write_message(m))?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RemoteDeviceInfo {
    pub model: Option<String>,
    pub vendor: Option<String>,
    pub unknown1: Option<i32>,
    pub unknown2: Option<String>,
    pub package_name: Option<String>,
    pub app_version: Option<String>,
}

impl<'a> MessageRead<'a> for RemoteDeviceInfo {
    fn from_reader(r: &mut BytesReader, bytes: &'a [u8]) -> PbResult<Self> {
        let mut msg = Self::default();
        while !r.is_eof() {
            match r.next_tag(bytes)? {
                10 => msg.model = Some(r.read_string(bytes)?.to_string()),
                18 => msg.vendor = Some(r.read_string(bytes)?.to_string()),
                24 => msg.unknown1 = Some(r.read_int32(bytes)?),
                34 => msg.unknown2 = Some(r.read_string(bytes)?.to_string()),
                42 => msg.package_name = Some(r.read_string(bytes)?.to_string()),
                50 => msg.app_version = Some(r.read_string(bytes)?.to_string()),
                t => {
                    r.read_unknown(bytes, t)?;
                }
            }
        }
        Ok(msg)
    }
}

impl MessageWrite for RemoteDeviceInfo {
    fn get_size(&self) -> usize {
        self.model.as_ref().map_or(0, |s| 1 + sizeof_len(s.len()))
            + self.vendor.as_ref().map_or(0, |s| 1 + sizeof_len(s.len()))
            + self.unknown1.as_ref().map_or(0, |v| 1 + sizeof_int32(*v))
            + self
                .unknown2
                .as_ref()
                .map_or(0, |s| 1 + sizeof_len(s.len()))
            + self
                .package_name
                .as_ref()
                .map_or(0, |s| 1 + sizeof_len(s.len()))
            + self
                .app_version
                .as_ref()
                .map_or(0, |s| 1 + sizeof_len(s.len()))
    }

    fn write_message<W: WriterBackend>(&self, w: &mut Writer<W>) -> PbResult<()> {
        if let Some(ref s) = self.model {
            w.write_with_tag(10, |w| w.write_string(s))?;
        }
        if let Some(ref s) = self.vendor {
            w.write_with_tag(18, |w| w.write_string(s))?;
        }
        if let Some(v) = self.unknown1 {
            w.write_with_tag(24, |w| w.write_int32(v))?;
        }
        if let Some(ref s) = self.unknown2 {
            w.write_with_tag(34, |w| w.write_string(s))?;
        }
        if let Some(ref s) = self.package_name {
            w.write_with_tag(42, |w| w.write_string(s))?;
        }
        if let Some(ref s) = self.app_version {
            w.write_with_tag(50, |w| w.write_string(s))?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RemoteConfigure {
    pub code1: Option<i32>,
    pub device_info: Option<RemoteDeviceInfo>,
}

impl<'a> MessageRead<'a> for RemoteConfigure {
    fn from_reader(r: &mut BytesReader, bytes: &'a [u8]) -> PbResult<Self> {
        let mut msg = Self::default();
        while !r.is_eof() {
            match r.next_tag(bytes)? {
                8 => msg.code1 = Some(r.read_int32(bytes)?),
                18 => msg.device_info = Some(r.read_message::<RemoteDeviceInfo>(bytes)?),
                t => {
                    r.read_unknown(bytes, t)?;
                }
            }
        }
        Ok(msg)
    }
}

impl MessageWrite for RemoteConfigure {
    fn get_size(&self) -> usize {
        self.code1.as_ref().map_or(0, |v| 1 + sizeof_int32(*v))
            + self
                .device_info
                .as_ref()
                .map_or(0, |m| 1 + sizeof_len(m.get_size()))
    }

    fn write_message<W: WriterBackend>(&self, w: &mut Writer<W>) -> PbResult<()> {
        if let Some(v) = self.code1 {
            w.write_with_tag(8, |w| w.write_int32(v))?;
        }
        if let Some(ref m) = self.device_info {
            w.write_with_tag(18, |w| w.write_message(m))?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RemoteSetActive {
    pub active: Option<i32>,
}

impl<'a> MessageRead<'a> for RemoteSetActive {
    fn from_reader(r: &mut BytesReader, bytes: &'a [u8]) -> PbResult<Self> {
        let mut msg = Self::default();
        while !r.is_eof() {
            match r.next_tag(bytes)? {
                8 => msg.active = Some(r.read_int32(bytes)?),
                t => {
                    r.read_unknown(bytes, t)?;
                }
            }
        }
        Ok(msg)
    }
}

impl MessageWrite for RemoteSetActive {
    fn get_size(&self) -> usize {
        self.active.as_ref().map_or(0, |v| 1 + sizeof_int32(*v))
    }

    fn write_message<W: WriterBackend>(&self, w: &mut Writer<W>) -> PbResult<()> {
        if let Some(v) = self.active {
            w.write_with_tag(8, |w| w.write_int32(v))?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RemoteError {
    pub value: Option<bool>,
    pub message: Option<RemoteMessage>,
}

impl<'a> MessageRead<'a> for RemoteError {
    fn from_reader(r: &mut BytesReader, bytes: &'a [u8]) -> PbResult<Self> {
        let mut msg = Self::default();
        while !r.is_eof() {
            match r.next_tag(bytes)? {
                8 => msg.value = Some(r.read_bool(bytes)?),
                18 => msg.message = Some(r.read_message::<RemoteMessage>(bytes)?),
                t => {
                    r.read_unknown(bytes, t)?;
                }
            }
        }
        Ok(msg)
    }
}

impl MessageWrite for RemoteError {
    fn get_size(&self) -> usize {
        self.value
            .as_ref()
            .map_or(0, |b| 1 + sizeof_varint(*b as u64))
            + self
                .message
                .as_ref()
                .map_or(0, |m| 1 + sizeof_len(m.get_size()))
    }

    fn write_message<W: WriterBackend>(&self, w: &mut Writer<W>) -> PbResult<()> {
        if let Some(v) = self.value {
            w.write_with_tag(8, |w| w.write_bool(v))?;
        }
        if let Some(ref m) = self.message {
            w.write_with_tag(18, |w| w.write_message(m))?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RemotePingRequest {
    pub val1: Option<i32>,
    pub val2: Option<i32>,
}

impl<'a> MessageRead<'a> for RemotePingRequest {
    fn from_reader(r: &mut BytesReader, bytes: &'a [u8]) -> PbResult<Self> {
        let mut msg = Self::default();
        while !r.is_eof() {
            match r.next_tag(bytes)? {
                8 => msg.val1 = Some(r.read_int32(bytes)?),
                16 => msg.val2 = Some(r.read_int32(bytes)?),
                t => {
                    r.read_unknown(bytes, t)?;
                }
            }
        }
        Ok(msg)
    }
}

impl MessageWrite for RemotePingRequest {
    fn get_size(&self) -> usize {
        self.val1.as_ref().map_or(0, |v| 1 + sizeof_int32(*v))
            + self.val2.as_ref().map_or(0, |v| 1 + sizeof_int32(*v))
    }

    fn write_message<W: WriterBackend>(&self, w: &mut Writer<W>) -> PbResult<()> {
        if let Some(v) = self.val1 {
            w.write_with_tag(8, |w| w.write_int32(v))?;
        }
        if let Some(v) = self.val2 {
            w.write_with_tag(16, |w| w.write_int32(v))?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RemotePingResponse {
    pub val1: Option<i32>,
}

impl<'a> MessageRead<'a> for RemotePingResponse {
    fn from_reader(r: &mut BytesReader, bytes: &'a [u8]) -> PbResult<Self> {
        let mut msg = Self::default();
        while !r.is_eof() {
            match r.next_tag(bytes)? {
                8 => msg.val1 = Some(r.read_int32(bytes)?),
                t => {
                    r.read_unknown(bytes, t)?;
                }
            }
        }
        Ok(msg)
    }
}

impl MessageWrite for RemotePingResponse {
    fn get_size(&self) -> usize {
        self.val1.as_ref().map_or(0, |v| 1 + sizeof_int32(*v))
    }

    fn write_message<W: WriterBackend>(&self, w: &mut Writer<W>) -> PbResult<()> {
        if let Some(v) = self.val1 {
            w.write_with_tag(8, |w| w.write_int32(v))?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RemoteKeyInject {
    pub key_code: Option<i32>,
    pub direction: Option<i32>,
}

impl<'a> MessageRead<'a> for RemoteKeyInject {
    fn from_reader(r: &mut BytesReader, bytes: &'a [u8]) -> PbResult<Self> {
        let mut msg = Self::default();
        while !r.is_eof() {
            match r.next_tag(bytes)? {
                8 => msg.key_code = Some(r.read_int32(bytes)?),
                16 => msg.direction = Some(r.read_enum(bytes)?),
                t => {
                    r.read_unknown(bytes, t)?;
                }
            }
        }
        Ok(msg)
    }
}

impl MessageWrite for RemoteKeyInject {
    fn get_size(&self) -> usize {
        self.key_code.as_ref().map_or(0, |v| 1 + sizeof_int32(*v))
            + self
                .direction
                .as_ref()
                .map_or(0, |v| 1 + sizeof_varint(*v as u64))
    }

    fn write_message<W: WriterBackend>(&self, w: &mut Writer<W>) -> PbResult<()> {
        if let Some(v) = self.key_code {
            w.write_with_tag(8, |w| w.write_int32(v))?;
        }
        if let Some(v) = self.direction {
            w.write_with_tag(16, |w| w.write_enum(v))?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RemoteTextFieldStatus {
    pub counter_field: Option<i32>,
    pub value: Option<String>,
    pub start: Option<i32>,
    pub end: Option<i32>,
    pub int5: Option<i32>,
    pub label: Option<String>,
}

impl<'a> MessageRead<'a> for RemoteTextFieldStatus {
    fn from_reader(r: &mut BytesReader, bytes: &'a [u8]) -> PbResult<Self> {
        let mut msg = Self::default();
        while !r.is_eof() {
            match r.next_tag(bytes)? {
                8 => msg.counter_field = Some(r.read_int32(bytes)?),
                18 => msg.value = Some(r.read_string(bytes)?.to_string()),
                24 => msg.start = Some(r.read_int32(bytes)?),
                32 => msg.end = Some(r.read_int32(bytes)?),
                40 => msg.int5 = Some(r.read_int32(bytes)?),
                50 => msg.label = Some(r.read_string(bytes)?.to_string()),
                t => {
                    r.read_unknown(bytes, t)?;
                }
            }
        }
        Ok(msg)
    }
}

impl MessageWrite for RemoteTextFieldStatus {
    fn get_size(&self) -> usize {
        self.counter_field
            .as_ref()
            .map_or(0, |v| 1 + sizeof_int32(*v))
            + self.value.as_ref().map_or(0, |s| 1 + sizeof_len(s.len()))
            + self.start.as_ref().map_or(0, |v| 1 + sizeof_int32(*v))
            + self.end.as_ref().map_or(0, |v| 1 + sizeof_int32(*v))
            + self.int5.as_ref().map_or(0, |v| 1 + sizeof_int32(*v))
            + self.label.as_ref().map_or(0, |s| 1 + sizeof_len(s.len()))
    }

    fn write_message<W: WriterBackend>(&self, w: &mut Writer<W>) -> PbResult<()> {
        if let Some(v) = self.counter_field {
            w.write_with_tag(8, |w| w.write_int32(v))?;
        }
        if let Some(ref s) = self.value {
            w.write_with_tag(18, |w| w.write_string(s))?;
        }
        if let Some(v) = self.start {
            w.write_with_tag(24, |w| w.write_int32(v))?;
        }
        if let Some(v) = self.end {
            w.write_with_tag(32, |w| w.write_int32(v))?;
        }
        if let Some(v) = self.int5 {
            w.write_with_tag(40, |w| w.write_int32(v))?;
        }
        if let Some(ref s) = self.label {
            w.write_with_tag(50, |w| w.write_string(s))?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RemoteEditInfo {
    pub insert: Option<i32>,
    pub text_field_status: Option<RemoteTextFieldStatus>,
}

impl<'a> MessageRead<'a> for RemoteEditInfo {
    fn from_reader(r: &mut BytesReader, bytes: &'a [u8]) -> PbResult<Self> {
        let mut msg = Self::default();
        while !r.is_eof() {
            match r.next_tag(bytes)? {
                8 => msg.insert = Some(r.read_int32(bytes)?),
                18 => msg.text_field_status = Some(r.read_message::<RemoteTextFieldStatus>(bytes)?),
                t => {
                    r.read_unknown(bytes, t)?;
                }
            }
        }
        Ok(msg)
    }
}

impl MessageWrite for RemoteEditInfo {
    fn get_size(&self) -> usize {
        self.insert.as_ref().map_or(0, |v| 1 + sizeof_int32(*v))
            + self
                .text_field_status
                .as_ref()
                .map_or(0, |m| 1 + sizeof_len(m.get_size()))
    }

    fn write_message<W: WriterBackend>(&self, w: &mut Writer<W>) -> PbResult<()> {
        if let Some(v) = self.insert {
            w.write_with_tag(8, |w| w.write_int32(v))?;
        }
        if let Some(ref m) = self.text_field_status {
            w.write_with_tag(18, |w| w.write_message(m))?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RemoteImeBatchEdit {
    pub ime_counter: Option<i32>,
    pub field_counter: Option<i32>,
    pub edit_info: Vec<RemoteEditInfo>,
}

impl<'a> MessageRead<'a> for RemoteImeBatchEdit {
    fn from_reader(r: &mut BytesReader, bytes: &'a [u8]) -> PbResult<Self> {
        let mut msg = Self::default();
        while !r.is_eof() {
            match r.next_tag(bytes)? {
                8 => msg.ime_counter = Some(r.read_int32(bytes)?),
                16 => msg.field_counter = Some(r.read_int32(bytes)?),
                26 => msg.edit_info.push(r.read_message::<RemoteEditInfo>(bytes)?),
                t => {
                    r.read_unknown(bytes, t)?;
                }
            }
        }
        Ok(msg)
    }
}

impl MessageWrite for RemoteImeBatchEdit {
    fn get_size(&self) -> usize {
        self.ime_counter
            .as_ref()
            .map_or(0, |v| 1 + sizeof_int32(*v))
            + self
                .field_counter
                .as_ref()
                .map_or(0, |v| 1 + sizeof_int32(*v))
            + self
                .edit_info
                .iter()
                .map(|m| 1 + sizeof_len(m.get_size()))
                .sum::<usize>()
    }

    fn write_message<W: WriterBackend>(&self, w: &mut Writer<W>) -> PbResult<()> {
        if let Some(v) = self.ime_counter {
            w.write_with_tag(8, |w| w.write_int32(v))?;
        }
        if let Some(v) = self.field_counter {
            w.write_with_tag(16, |w| w.write_int32(v))?;
        }
        for m in &self.edit_info {
            w.write_with_tag(26, |w| w.write_message(m))?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RemoteImeShowRequest {
    pub remote_text_field_status: Option<RemoteTextFieldStatus>,
}

impl<'a> MessageRead<'a> for RemoteImeShowRequest {
    fn from_reader(r: &mut BytesReader, bytes: &'a [u8]) -> PbResult<Self> {
        let mut msg = Self::default();
        while !r.is_eof() {
            match r.next_tag(bytes)? {
                18 => {
                    msg.remote_text_field_status =
                        Some(r.read_message::<RemoteTextFieldStatus>(bytes)?)
                }
                t => {
                    r.read_unknown(bytes, t)?;
                }
            }
        }
        Ok(msg)
    }
}

impl MessageWrite for RemoteImeShowRequest {
    fn get_size(&self) -> usize {
        self.remote_text_field_status
            .as_ref()
            .map_or(0, |m| 1 + sizeof_len(m.get_size()))
    }

    fn write_message<W: WriterBackend>(&self, w: &mut Writer<W>) -> PbResult<()> {
        if let Some(ref m) = self.remote_text_field_status {
            w.write_with_tag(18, |w| w.write_message(m))?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RemoteAppInfo {
    pub app_package: Option<String>,
}

impl<'a> MessageRead<'a> for RemoteAppInfo {
    fn from_reader(r: &mut BytesReader, bytes: &'a [u8]) -> PbResult<Self> {
        let mut msg = Self::default();
        while !r.is_eof() {
            match r.next_tag(bytes)? {
                98 => msg.app_package = Some(r.read_string(bytes)?.to_string()),
                t => {
                    r.read_unknown(bytes, t)?;
                }
            }
        }
        Ok(msg)
    }
}

impl MessageWrite for RemoteAppInfo {
    fn get_size(&self) -> usize {
        self.app_package
            .as_ref()
            .map_or(0, |s| 1 + sizeof_len(s.len()))
    }

    fn write_message<W: WriterBackend>(&self, w: &mut Writer<W>) -> PbResult<()> {
        if let Some(ref s) = self.app_package {
            w.write_with_tag(98, |w| w.write_string(s))?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RemoteImeKeyInject {
    pub app_info: Option<RemoteAppInfo>,
    pub text_field_status: Option<RemoteTextFieldStatus>,
}

impl<'a> MessageRead<'a> for RemoteImeKeyInject {
    fn from_reader(r: &mut BytesReader, bytes: &'a [u8]) -> PbResult<Self> {
        let mut msg = Self::default();
        while !r.is_eof() {
            match r.next_tag(bytes)? {
                10 => msg.app_info = Some(r.read_message::<RemoteAppInfo>(bytes)?),
                18 => msg.text_field_status = Some(r.read_message::<RemoteTextFieldStatus>(bytes)?),
                t => {
                    r.read_unknown(bytes, t)?;
                }
            }
        }
        Ok(msg)
    }
}

impl MessageWrite for RemoteImeKeyInject {
    fn get_size(&self) -> usize {
        self.app_info
            .as_ref()
            .map_or(0, |m| 1 + sizeof_len(m.get_size()))
            + self
                .text_field_status
                .as_ref()
                .map_or(0, |m| 1 + sizeof_len(m.get_size()))
    }

    fn write_message<W: WriterBackend>(&self, w: &mut Writer<W>) -> PbResult<()> {
        if let Some(ref m) = self.app_info {
            w.write_with_tag(10, |w| w.write_message(m))?;
        }
        if let Some(ref m) = self.text_field_status {
            w.write_with_tag(18, |w| w.write_message(m))?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RemoteStart {
    pub started: Option<bool>,
}

impl<'a> MessageRead<'a> for RemoteStart {
    fn from_reader(r: &mut BytesReader, bytes: &'a [u8]) -> PbResult<Self> {
        let mut msg = Self::default();
        while !r.is_eof() {
            match r.next_tag(bytes)? {
                8 => msg.started = Some(r.read_bool(bytes)?),
                t => {
                    r.read_unknown(bytes, t)?;
                }
            }
        }
        Ok(msg)
    }
}

impl MessageWrite for RemoteStart {
    fn get_size(&self) -> usize {
        self.started
            .as_ref()
            .map_or(0, |b| 1 + sizeof_varint(*b as u64))
    }

    fn write_message<W: WriterBackend>(&self, w: &mut Writer<W>) -> PbResult<()> {
        if let Some(v) = self.started {
            w.write_with_tag(8, |w| w.write_bool(v))?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RemoteSetVolumeLevel {
    pub unknown1: Option<u32>,
    pub unknown2: Option<u32>,
    pub player_model: Option<String>,
    pub unknown4: Option<u32>,
    pub unknown5: Option<u32>,
    pub volume_max: Option<u32>,
    pub volume_level: Option<u32>,
    pub volume_muted: Option<bool>,
}

impl<'a> MessageRead<'a> for RemoteSetVolumeLevel {
    fn from_reader(r: &mut BytesReader, bytes: &'a [u8]) -> PbResult<Self> {
        let mut msg = Self::default();
        while !r.is_eof() {
            match r.next_tag(bytes)? {
                8 => msg.unknown1 = Some(r.read_uint32(bytes)?),
                16 => msg.unknown2 = Some(r.read_uint32(bytes)?),
                26 => msg.player_model = Some(r.read_string(bytes)?.to_string()),
                32 => msg.unknown4 = Some(r.read_uint32(bytes)?),
                40 => msg.unknown5 = Some(r.read_uint32(bytes)?),
                48 => msg.volume_max = Some(r.read_uint32(bytes)?),
                56 => msg.volume_level = Some(r.read_uint32(bytes)?),
                64 => msg.volume_muted = Some(r.read_bool(bytes)?),
                t => {
                    r.read_unknown(bytes, t)?;
                }
            }
        }
        Ok(msg)
    }
}

impl MessageWrite for RemoteSetVolumeLevel {
    fn get_size(&self) -> usize {
        self.unknown1
            .as_ref()
            .map_or(0, |m| 1 + sizeof_varint(*m as u64))
            + self
                .unknown2
                .as_ref()
                .map_or(0, |m| 1 + sizeof_varint(*m as u64))
            + self
                .player_model
                .as_ref()
                .map_or(0, |s| 1 + sizeof_len(s.len()))
            + self
                .unknown4
                .as_ref()
                .map_or(0, |m| 1 + sizeof_varint(*m as u64))
            + self
                .unknown5
                .as_ref()
                .map_or(0, |m| 1 + sizeof_varint(*m as u64))
            + self
                .volume_max
                .as_ref()
                .map_or(0, |m| 1 + sizeof_varint(*m as u64))
            + self
                .volume_level
                .as_ref()
                .map_or(0, |m| 1 + sizeof_varint(*m as u64))
            + self
                .volume_muted
                .as_ref()
                .map_or(0, |b| 1 + sizeof_varint(*b as u64))
    }

    fn write_message<W: WriterBackend>(&self, w: &mut Writer<W>) -> PbResult<()> {
        if let Some(v) = self.unknown1 {
            w.write_with_tag(8, |w| w.write_uint32(v))?;
        }
        if let Some(v) = self.unknown2 {
            w.write_with_tag(16, |w| w.write_uint32(v))?;
        }
        if let Some(ref s) = self.player_model {
            w.write_with_tag(26, |w| w.write_string(s))?;
        }
        if let Some(v) = self.unknown4 {
            w.write_with_tag(32, |w| w.write_uint32(v))?;
        }
        if let Some(v) = self.unknown5 {
            w.write_with_tag(40, |w| w.write_uint32(v))?;
        }
        if let Some(v) = self.volume_max {
            w.write_with_tag(48, |w| w.write_uint32(v))?;
        }
        if let Some(v) = self.volume_level {
            w.write_with_tag(56, |w| w.write_uint32(v))?;
        }
        if let Some(v) = self.volume_muted {
            w.write_with_tag(64, |w| w.write_bool(v))?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RemoteAppLinkLaunchRequest {
    pub app_link: Option<String>,
}

impl<'a> MessageRead<'a> for RemoteAppLinkLaunchRequest {
    fn from_reader(r: &mut BytesReader, bytes: &'a [u8]) -> PbResult<Self> {
        let mut msg = Self::default();
        while !r.is_eof() {
            match r.next_tag(bytes)? {
                10 => msg.app_link = Some(r.read_string(bytes)?.to_string()),
                t => {
                    r.read_unknown(bytes, t)?;
                }
            }
        }
        Ok(msg)
    }
}

impl MessageWrite for RemoteAppLinkLaunchRequest {
    fn get_size(&self) -> usize {
        self.app_link
            .as_ref()
            .map_or(0, |s| 1 + sizeof_len(s.len()))
    }

    fn write_message<W: WriterBackend>(&self, w: &mut Writer<W>) -> PbResult<()> {
        if let Some(ref s) = self.app_link {
            w.write_with_tag(10, |w| w.write_string(s))?;
        }
        Ok(())
    }
}
