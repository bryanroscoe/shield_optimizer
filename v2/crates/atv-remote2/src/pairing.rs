//! Async Google Polo pairing session over TLS (TCP 6467).

use std::sync::Arc;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::TcpStream;
use tokio_rustls::client::TlsStream;

use crate::frame::{encode_frame, FrameDecoder};
use crate::identity::{ClientIdentity, Pin, ServerKey};
use crate::machine::pairing::{PairingMachine, PairingStep};
use crate::net::{self, Timeouts};
use crate::proto::{decode_msg, encode_msg, pairing::OuterMessage};
use crate::secret::{pairing_secret, PairingCode};
use crate::{Error, Stage};

/// Active pairing session paused waiting for the user to enter the 6-hex code
/// displayed on the TV.
pub struct PairingSession {
    stream: TlsStream<TcpStream>,
    decoder: FrameDecoder,
    machine: PairingMachine,
    identity: Arc<ClientIdentity>,
    server_key: ServerKey,
    timeouts: Timeouts,
}

impl PairingSession {
    /// Connect to the TV's pairing port, capture and cryptographically verify its
    /// RSA certificate, and complete Polo negotiation up to the TV showing the PIN.
    pub async fn start(
        host: &str,
        port: u16,
        identity: Arc<ClientIdentity>,
        client_name: &str,
        timeouts: Timeouts,
    ) -> Result<(Self, ServerKey), Error> {
        let (stream, server_key) =
            net::connect_tls(host, port, &identity, Pin::Capture, timeouts, false).await?;

        let mut session = Self {
            stream,
            decoder: FrameDecoder::new(),
            machine: PairingMachine::new(),
            identity,
            server_key: server_key.clone(),
            timeouts,
        };

        let first = session.machine.begin(client_name)?;
        session.send_outer(&first).await?;

        let handshake_result = tokio::time::timeout(timeouts.handshake, async {
            while session.machine.step() != PairingStep::AwaitCode {
                let msg = session.read_outer().await?;
                if let Some(reply) = session.machine.on_message(msg)? {
                    session.send_outer(&reply).await?;
                }
            }
            Ok::<_, Error>(())
        })
        .await;

        match handshake_result {
            Ok(Ok(())) => Ok((session, server_key)),
            Ok(Err(e)) => Err(e),
            Err(_) => Err(Error::Timeout(Stage::Pairing)),
        }
    }

    /// Submit the 6-hex code while keeping the session open if the local check
    /// byte fails (`Error::BadCode`, zero bytes written over TLS).
    pub async fn finish_ref(&mut self, code: &PairingCode) -> Result<ServerKey, Error> {
        let digest = pairing_secret(self.identity.rsa_public(), &self.server_key.rsa, code)?;
        let secret_msg = self.machine.build_secret(digest)?;
        self.send_outer(&secret_msg).await?;

        let ack_result = tokio::time::timeout(self.timeouts.code_wait, async {
            while self.machine.step() != PairingStep::Paired {
                let msg = self.read_outer().await?;
                let _ = self.machine.on_message(msg)?;
            }
            Ok::<_, Error>(())
        })
        .await;

        match ack_result {
            Ok(Ok(())) => Ok(self.server_key.clone()),
            Ok(Err(e)) => Err(e),
            Err(_) => Err(Error::Timeout(Stage::CodeWait)),
        }
    }

    /// Consume the session and finish pairing with `code`.
    pub async fn finish(mut self, code: &PairingCode) -> Result<ServerKey, Error> {
        self.finish_ref(code).await
    }

    async fn send_outer(&mut self, msg: &OuterMessage) -> Result<(), Error> {
        let payload = encode_msg(msg)?;
        let frame = encode_frame(&payload)?;
        tokio::time::timeout(self.timeouts.write, async {
            self.stream.write_all(&frame).await?;
            self.stream.flush().await?;
            Ok::<(), std::io::Error>(())
        })
        .await
        .map_err(|_| Error::Timeout(Stage::Pairing))?
        .map_err(|_| Error::Protocol("Failed writing pairing frame to TV."))
    }

    async fn read_outer(&mut self) -> Result<OuterMessage, Error> {
        let mut chunk = [0u8; 4096];
        loop {
            if let Some(payload) = self.decoder.next_frame()? {
                return decode_msg(&payload);
            }
            let n = self
                .stream
                .read(&mut chunk)
                .await
                .map_err(|_| Error::Protocol("Pairing connection read failed."))?;
            if n == 0 {
                return Err(Error::Protocol("TV closed the pairing connection."));
            }
            self.decoder.push(&chunk[..n]);
        }
    }
}
