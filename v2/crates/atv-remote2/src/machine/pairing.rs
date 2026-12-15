//! Pure state machine for the Polo pairing exchange on port 6467.

use crate::proto::pairing::{
    Configuration, Encoding, EncodingType, Options, OuterMessage, PairingRequest, PoloStatus,
    RoleType, Secret,
};
use crate::Error;

const PROTOCOL_VERSION: u32 = 2;
const HEX_CODE_LEN: u32 = 6;

/// Current stage of the Polo pairing state machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PairingStep {
    Init,
    AwaitPairingAck,
    AwaitOptions,
    AwaitConfigAck,
    AwaitCode,
    AwaitSecretAck,
    Paired,
}

/// Pure Polo client state machine.
#[derive(Debug)]
pub struct PairingMachine {
    step: PairingStep,
}

impl PairingMachine {
    pub fn new() -> Self {
        Self {
            step: PairingStep::Init,
        }
    }

    pub fn step(&self) -> PairingStep {
        self.step
    }

    /// Build the initial `PairingRequest` and advance to `AwaitPairingAck`.
    pub fn begin(&mut self, client_name: &str) -> Result<OuterMessage, Error> {
        if self.step != PairingStep::Init {
            return Err(Error::Protocol("Pairing already started."));
        }
        self.step = PairingStep::AwaitPairingAck;
        Ok(outer(OuterMessage {
            pairing_request: Some(PairingRequest {
                service_name: Some("atvremote".to_string()),
                client_name: Some(client_name.to_string()),
            }),
            ..OuterMessage::default()
        }))
    }

    /// Consume one inbound `OuterMessage` during handshake up to `AwaitCode` or `Paired`.
    pub fn on_message(&mut self, msg: OuterMessage) -> Result<Option<OuterMessage>, Error> {
        check_status(&msg)?;

        match self.step {
            PairingStep::AwaitPairingAck => {
                if msg.pairing_request_ack.is_none() {
                    return Err(Error::Protocol("Expected PairingRequestAck from TV."));
                }
                self.step = PairingStep::AwaitOptions;
                Ok(Some(outer(OuterMessage {
                    options: Some(Options {
                        input_encodings: vec![Encoding {
                            encoding_type: Some(EncodingType::Hexadecimal as i32),
                            symbol_length: Some(HEX_CODE_LEN),
                        }],
                        output_encodings: vec![],
                        preferred_role: Some(RoleType::Input as i32),
                    }),
                    ..OuterMessage::default()
                })))
            }
            PairingStep::AwaitOptions => {
                let opts = msg
                    .options
                    .ok_or(Error::Protocol("Expected Options from TV."))?;
                // Accept when TV either echoes encoding capability or sends empty output encodings.
                let supports_hex = opts.output_encodings.is_empty()
                    || opts
                        .input_encodings
                        .iter()
                        .chain(opts.output_encodings.iter())
                        .any(|e| {
                            e.encoding_type == Some(EncodingType::Hexadecimal as i32)
                                && e.symbol_length.unwrap_or(HEX_CODE_LEN) == HEX_CODE_LEN
                        });
                if !supports_hex {
                    return Err(Error::Protocol("TV does not support 6-hex pairing codes."));
                }
                self.step = PairingStep::AwaitConfigAck;
                Ok(Some(outer(OuterMessage {
                    configuration: Some(Configuration {
                        encoding: Some(Encoding {
                            encoding_type: Some(EncodingType::Hexadecimal as i32),
                            symbol_length: Some(HEX_CODE_LEN),
                        }),
                        client_role: Some(RoleType::Input as i32),
                    }),
                    ..OuterMessage::default()
                })))
            }
            PairingStep::AwaitConfigAck => {
                if msg.configuration_ack.is_none() {
                    return Err(Error::Protocol("Expected ConfigurationAck from TV."));
                }
                self.step = PairingStep::AwaitCode;
                Ok(None)
            }
            PairingStep::AwaitSecretAck => {
                if msg.secret_ack.is_none() {
                    return Err(Error::Protocol("Expected SecretAck from TV."));
                }
                self.step = PairingStep::Paired;
                Ok(None)
            }
            PairingStep::Init | PairingStep::AwaitCode | PairingStep::Paired => Err(
                Error::Protocol("Unexpected pairing message for current state."),
            ),
        }
    }

    /// Build the outgoing `Secret` frame once the caller verified the check byte
    /// locally, and advance to `AwaitSecretAck`.
    pub fn build_secret(&mut self, secret: [u8; 32]) -> Result<OuterMessage, Error> {
        if self.step != PairingStep::AwaitCode {
            return Err(Error::Protocol(
                "Pairing session is not waiting for a code.",
            ));
        }
        self.step = PairingStep::AwaitSecretAck;
        Ok(outer(OuterMessage {
            secret: Some(Secret {
                secret: Some(secret.to_vec()),
            }),
            ..OuterMessage::default()
        }))
    }
}

impl Default for PairingMachine {
    fn default() -> Self {
        Self::new()
    }
}

fn outer(mut msg: OuterMessage) -> OuterMessage {
    msg.protocol_version = Some(PROTOCOL_VERSION);
    msg.status = Some(PoloStatus::Ok as i32);
    msg
}

fn check_status(msg: &OuterMessage) -> Result<(), Error> {
    let status = msg.status.unwrap_or(PoloStatus::Ok as i32);
    if status == PoloStatus::Ok as i32 {
        return Ok(());
    }
    if status == PoloStatus::BadSecret as i32 {
        return Err(Error::CodeRejected);
    }
    Err(Error::PairingRefused(status as u32))
}
