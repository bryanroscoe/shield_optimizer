//! Pure state machine for the Android TV Remote v2 control session (port 6466).

use std::time::{Duration, Instant};

use crate::proto::remote::{
    RemoteAppLinkLaunchRequest, RemoteConfigure, RemoteDeviceInfo, RemoteEditInfo,
    RemoteImeBatchEdit, RemoteKeyInject, RemoteMessage, RemotePingResponse, RemoteSetActive,
    RemoteTextFieldStatus,
};
use crate::{
    CloseReason, DeviceInfo, Error, KeyDirection, Power, TextField, TvDeviceInfo, TvState, Volume,
};

/// Capability mask advertised during `RemoteConfigure` / `RemoteSetActive`:
/// PING (1) | KEY (2) | IME (4) | POWER (32) | VOLUME (64) | APP_LINK (512) = 615.
/// Voice is omitted by design (P0-verify: compare against 622 on physical hardware).
pub const FEATURES: i32 = 1 | 2 | 4 | 32 | 64 | 512;

/// Maximum UTF-8 scalar length allowed for a single IME batch edit.
pub const MAX_TEXT_CHARS: usize = 1000;

/// Result of feeding an inbound [`RemoteMessage`] into [`ControlMachine`].
#[derive(Debug, Default)]
pub struct StepOutcome {
    pub outgoing: Vec<RemoteMessage>,
    pub state_changed: bool,
}

/// Pure Remote v2 control session state machine.
#[derive(Debug)]
pub struct ControlMachine {
    state: TvState,
    last_inbound: Instant,
    ime_counter: i32,
    field_counter: i32,
    negotiated_features: i32,
    me: DeviceInfo,
}

impl ControlMachine {
    pub fn new(now: Instant, me: DeviceInfo) -> Self {
        Self {
            state: TvState::default(),
            last_inbound: now,
            ime_counter: 0,
            field_counter: 0,
            negotiated_features: FEATURES,
            me,
        }
    }

    pub fn state(&self) -> &TvState {
        &self.state
    }

    pub fn negotiated_features(&self) -> i32 {
        self.negotiated_features
    }

    /// Process one inbound message from the TV, returning any immediate replies
    /// (Configure, SetActive, PingResponse) and whether observable state changed.
    pub fn on_message(&mut self, msg: RemoteMessage, now: Instant) -> StepOutcome {
        self.last_inbound = now;
        let mut outcome = StepOutcome::default();

        if let Some(cfg) = msg.remote_configure {
            if let Some(tv_features) = cfg.code1 {
                let intersected = tv_features & FEATURES;
                if intersected != 0 {
                    self.negotiated_features = intersected;
                }
            }
            if let Some(info) = cfg.device_info {
                let tv_info = TvDeviceInfo {
                    model: info.model.filter(|s| !s.is_empty()),
                    vendor: info.vendor.filter(|s| !s.is_empty()),
                };
                if self.state.device.as_ref() != Some(&tv_info) {
                    self.state.device = Some(tv_info);
                    outcome.state_changed = true;
                }
            }
            outcome.outgoing.push(RemoteMessage {
                remote_configure: Some(RemoteConfigure {
                    code1: Some(self.negotiated_features),
                    device_info: Some(RemoteDeviceInfo {
                        model: Some(self.me.model.clone()),
                        vendor: Some(self.me.vendor.clone()),
                        unknown1: Some(1),
                        unknown2: Some("1".to_string()),
                        package_name: Some(self.me.package_name.clone()),
                        app_version: Some(self.me.app_version.clone()),
                    }),
                }),
                ..RemoteMessage::default()
            });
        }

        if msg.remote_set_active.is_some() {
            if !self.state.ready {
                self.state.ready = true;
                outcome.state_changed = true;
            }
            outcome.outgoing.push(RemoteMessage {
                remote_set_active: Some(RemoteSetActive {
                    active: Some(self.negotiated_features),
                }),
                ..RemoteMessage::default()
            });
        }

        if let Some(ping) = msg.remote_ping_request {
            outcome.outgoing.push(RemoteMessage {
                remote_ping_response: Some(RemotePingResponse { val1: ping.val1 }),
                ..RemoteMessage::default()
            });
        }

        if let Some(start) = msg.remote_start {
            let next_power = match start.started {
                Some(true) => Power::On,
                Some(false) => Power::Standby,
                None => Power::Unknown,
            };
            if self.state.power != next_power {
                self.state.power = next_power;
                outcome.state_changed = true;
            }
        }

        if let Some(vol) = msg.remote_set_volume_level {
            let next_vol = Volume {
                level: vol.volume_level.unwrap_or(0),
                max: vol.volume_max.unwrap_or(0),
                muted: vol.volume_muted.unwrap_or(false),
            };
            if self.state.volume != Some(next_vol) {
                self.state.volume = Some(next_vol);
                outcome.state_changed = true;
            }
        }

        if let Some(show) = msg.remote_ime_show_request {
            match show.remote_text_field_status {
                Some(status) => {
                    if let Some(fc) = status.counter_field {
                        self.field_counter = fc;
                    }
                    let next_field = Some(TextField {
                        label: status.label.filter(|s| !s.is_empty()),
                    });
                    if self.state.text_field != next_field {
                        self.state.text_field = next_field;
                        outcome.state_changed = true;
                    }
                }
                None => {
                    if self.state.text_field.is_some() {
                        self.state.text_field = None;
                        outcome.state_changed = true;
                    }
                }
            }
        }

        if let Some(edit) = msg.remote_ime_batch_edit {
            if let Some(ic) = edit.ime_counter {
                self.ime_counter = ic;
            }
            if let Some(fc) = edit.field_counter {
                self.field_counter = fc;
            }
            if let Some(last_status) = edit
                .edit_info
                .into_iter()
                .rev()
                .find_map(|info| info.text_field_status)
            {
                if let Some(fc) = last_status.counter_field {
                    self.field_counter = fc;
                }
                let next_field = Some(TextField {
                    label: last_status.label.filter(|s| !s.is_empty()),
                });
                if self.state.text_field != next_field {
                    self.state.text_field = next_field;
                    outcome.state_changed = true;
                }
            }
        }

        if let Some(inject) = msg.remote_ime_key_inject {
            if let Some(app_pkg) = inject.app_info.and_then(|a| a.app_package) {
                let next_app = (!app_pkg.is_empty()).then_some(app_pkg);
                if self.state.current_app != next_app {
                    self.state.current_app = next_app;
                    outcome.state_changed = true;
                }
            }
            if let Some(status) = inject.text_field_status {
                if let Some(fc) = status.counter_field {
                    self.field_counter = fc;
                }
            }
        }

        if let Some(err) = msg.remote_error {
            tracing::warn!(
                remote_error_value = ?err.value,
                "TV sent RemoteError; keeping session open"
            );
        }

        outcome
    }

    /// Check whether `timeout` has elapsed without any inbound frame from the TV.
    pub fn check_idle(&self, now: Instant, timeout: Duration) -> Option<CloseReason> {
        (now.saturating_duration_since(self.last_inbound) >= timeout)
            .then_some(CloseReason::PingTimeout)
    }

    /// Build a `RemoteKeyInject` frame when the session is ready.
    pub fn build_key(&self, key_code: u32, dir: KeyDirection) -> Result<RemoteMessage, Error> {
        if !self.state.ready {
            return Err(Error::NotReady);
        }
        let key_code =
            i32::try_from(key_code).map_err(|_| Error::InvalidInput("Keycode out of range."))?;
        let direction = match dir {
            KeyDirection::Down => 1,
            KeyDirection::Up => 2,
            KeyDirection::Short => 3,
        };
        Ok(RemoteMessage {
            remote_key_inject: Some(RemoteKeyInject {
                key_code: Some(key_code),
                direction: Some(direction),
            }),
            ..RemoteMessage::default()
        })
    }

    /// Build a `RemoteImeBatchEdit` frame if ready and a text field is focused.
    pub fn build_text(&mut self, text: &str) -> Result<RemoteMessage, Error> {
        if !self.state.ready {
            return Err(Error::NotReady);
        }
        if self.state.text_field.is_none() {
            return Err(Error::NoTextField);
        }
        if text.is_empty() {
            return Err(Error::InvalidInput("Text cannot be empty."));
        }
        if text.chars().count() > MAX_TEXT_CHARS {
            return Err(Error::InvalidInput("Text exceeds 1000 characters."));
        }
        if text.chars().any(char::is_control) {
            return Err(Error::InvalidInput(
                "Text cannot contain control characters.",
            ));
        }

        self.ime_counter = self.ime_counter.wrapping_add(1);
        let end = i32::try_from(text.chars().count().saturating_sub(1)).unwrap_or(0);
        Ok(RemoteMessage {
            remote_ime_batch_edit: Some(RemoteImeBatchEdit {
                ime_counter: Some(self.ime_counter),
                field_counter: Some(self.field_counter),
                edit_info: vec![RemoteEditInfo {
                    insert: Some(1),
                    text_field_status: Some(RemoteTextFieldStatus {
                        counter_field: Some(self.field_counter),
                        value: Some(text.to_string()),
                        start: Some(end),
                        end: Some(end),
                        int5: None,
                        label: None,
                    }),
                }],
            }),
            ..RemoteMessage::default()
        })
    }

    /// Build a `RemoteAppLinkLaunchRequest` frame when ready.
    pub fn build_app_link(&self, link: &str) -> Result<RemoteMessage, Error> {
        if !self.state.ready {
            return Err(Error::NotReady);
        }
        if link.is_empty() || link.len() > 2048 {
            return Err(Error::InvalidInput(
                "App link is empty or exceeds 2048 bytes.",
            ));
        }
        Ok(RemoteMessage {
            remote_app_link_launch_request: Some(RemoteAppLinkLaunchRequest {
                app_link: Some(link.to_string()),
            }),
            ..RemoteMessage::default()
        })
    }

    /// Mark state as closed so watchers observe shutdown.
    pub fn mark_closed(&mut self, reason: CloseReason) {
        self.state.closed = Some(reason);
        self.state.ready = false;
    }
}
