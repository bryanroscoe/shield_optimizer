//! Async Android TV Remote v2 control session actor (TCP 6466).

use std::sync::{Arc, Mutex};
use std::time::Instant;

use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _, ReadHalf, WriteHalf};
use tokio::net::TcpStream;
use tokio::sync::{mpsc, oneshot, watch};
use tokio_rustls::client::TlsStream;

use crate::frame::{encode_frame, FrameDecoder};
use crate::identity::{ClientIdentity, Fingerprint, Pin};
use crate::machine::ControlMachine;
use crate::net::{self, map_rustls_error, Timeouts};
use crate::proto::remote::RemoteMessage;
use crate::proto::{decode_msg, encode_msg};
use crate::{CloseReason, DeviceInfo, Error, KeyDirection, Stage, TvState};

enum SessionCmd {
    Key {
        code: u32,
        dir: KeyDirection,
        reply: oneshot::Sender<Result<(), Error>>,
    },
    Text {
        text: String,
        reply: oneshot::Sender<Result<(), Error>>,
    },
    AppLink {
        link: String,
        reply: oneshot::Sender<Result<(), Error>>,
    },
    Close(oneshot::Sender<()>),
}

/// Live TLS control session owning its socket and heartbeat/ping actor task.
pub struct RemoteSession {
    cmd_tx: mpsc::Sender<SessionCmd>,
    state_rx: watch::Receiver<TvState>,
    join: Mutex<Option<tokio::task::JoinHandle<()>>>,
}

impl RemoteSession {
    /// Connect to `host:port`, enforce the pinned server SPKI + TLS signature,
    /// complete `RemoteConfigure` / `RemoteSetActive`, and spawn the session actor.
    pub async fn connect(
        host: &str,
        port: u16,
        identity: Arc<ClientIdentity>,
        pin: Fingerprint,
        me: DeviceInfo,
        timeouts: Timeouts,
    ) -> Result<Self, Error> {
        let (stream, _server_key) =
            net::connect_tls(host, port, &identity, Pin::Exact(pin), timeouts).await?;

        let (mut reader, mut writer) = tokio::io::split(stream);
        let mut decoder = FrameDecoder::new();
        let mut machine = ControlMachine::new(Instant::now(), me);
        let mut tv_code1: Option<i32> = None;
        let mut tv_active: Option<i32> = None;

        let startup = tokio::time::timeout(timeouts.handshake, async {
            while !machine.state().ready {
                let msg = read_control_frame(&mut reader, &mut decoder, true).await?;
                if let Some(code1) = msg.remote_configure.as_ref().and_then(|c| c.code1) {
                    tv_code1 = Some(code1);
                }
                if let Some(active) = msg.remote_set_active.as_ref().and_then(|a| a.active) {
                    tv_active = Some(active);
                }
                let outcome = machine.on_message(msg, Instant::now());
                for out in outcome.outgoing {
                    write_control_frame(&mut writer, &out, timeouts.write).await?;
                }
            }
            Ok::<_, Error>(())
        })
        .await;

        match startup {
            Ok(Ok(())) => {
                tracing::info!(
                    tv_code1 = ?tv_code1,
                    tv_active = ?tv_active,
                    negotiated = machine.negotiated_features(),
                    idle_secs = timeouts.idle.as_secs(),
                    "atv-remote2 control session ready"
                );
            }
            Ok(Err(e)) => return Err(e),
            Err(_) => return Err(Error::Timeout(Stage::Control)),
        }

        let (state_tx, state_rx) = watch::channel(machine.state().clone());
        let (cmd_tx, cmd_rx) = mpsc::channel(32);

        let join = tokio::spawn(run_actor(
            reader, writer, decoder, machine, timeouts, cmd_rx, state_tx,
        ));

        Ok(Self {
            cmd_tx,
            state_rx,
            join: Mutex::new(Some(join)),
        })
    }

    pub async fn key(&self, keycode: u32, dir: KeyDirection) -> Result<(), Error> {
        let (tx, rx) = oneshot::channel();
        self.cmd_tx
            .send(SessionCmd::Key {
                code: keycode,
                dir,
                reply: tx,
            })
            .await
            .map_err(|_| Error::Closed(self.closed_reason()))?;
        rx.await.map_err(|_| Error::Closed(self.closed_reason()))?
    }

    pub async fn text(&self, text: &str) -> Result<(), Error> {
        let (tx, rx) = oneshot::channel();
        self.cmd_tx
            .send(SessionCmd::Text {
                text: text.to_string(),
                reply: tx,
            })
            .await
            .map_err(|_| Error::Closed(self.closed_reason()))?;
        rx.await.map_err(|_| Error::Closed(self.closed_reason()))?
    }

    pub async fn app_link(&self, link: &str) -> Result<(), Error> {
        let (tx, rx) = oneshot::channel();
        self.cmd_tx
            .send(SessionCmd::AppLink {
                link: link.to_string(),
                reply: tx,
            })
            .await
            .map_err(|_| Error::Closed(self.closed_reason()))?;
        rx.await.map_err(|_| Error::Closed(self.closed_reason()))?
    }

    pub fn state(&self) -> watch::Receiver<TvState> {
        self.state_rx.clone()
    }

    pub async fn close(self) {
        let (tx, rx) = oneshot::channel();
        if self.cmd_tx.send(SessionCmd::Close(tx)).await.is_ok() {
            let _ = rx.await;
        }
        let handle = self.join.lock().expect("join mutex").take();
        if let Some(handle) = handle {
            let _ = handle.await;
        }
    }

    fn closed_reason(&self) -> CloseReason {
        self.state_rx
            .borrow()
            .closed
            .unwrap_or(CloseReason::ClosedByClient)
    }
}

async fn run_actor(
    mut reader: ReadHalf<TlsStream<TcpStream>>,
    mut writer: WriteHalf<TlsStream<TcpStream>>,
    mut decoder: FrameDecoder,
    mut machine: ControlMachine,
    timeouts: Timeouts,
    mut cmd_rx: mpsc::Receiver<SessionCmd>,
    state_tx: watch::Sender<TvState>,
) {
    let mut chunk = [0u8; 4096];
    let mut deadline = tokio::time::Instant::now() + timeouts.idle;

    let close_reason = loop {
        while let Ok(Some(payload)) = decoder.next_frame() {
            match decode_msg::<RemoteMessage>(&payload) {
                Ok(msg) => {
                    let outcome = machine.on_message(msg, Instant::now());
                    deadline = tokio::time::Instant::now() + timeouts.idle;
                    for out in outcome.outgoing {
                        if let Err(e) = write_control_frame(&mut writer, &out, timeouts.write).await
                        {
                            let reason = match e {
                                Error::Protocol(p) => CloseReason::Protocol(p),
                                _ => CloseReason::Io,
                            };
                            tracing::warn!(
                                ?reason,
                                "atv-remote2 reply write failed; closing session"
                            );
                            machine.mark_closed(reason);
                            let _ = state_tx.send(machine.state().clone());
                            return;
                        }
                    }
                    if outcome.state_changed {
                        let _ = state_tx.send(machine.state().clone());
                    }
                }
                Err(_) => {
                    let reason = CloseReason::Protocol("Malformed protobuf control frame.");
                    tracing::warn!(?reason, "atv-remote2 decode failed; closing session");
                    machine.mark_closed(reason);
                    let _ = state_tx.send(machine.state().clone());
                    return;
                }
            }
        }

        // Poll socket reads before the idle timer so pings queued while the OS
        // briefly froze the process always refresh `last_inbound` first.
        tokio::select! {
            biased;
            read_res = reader.read(&mut chunk) => {
                match read_res {
                    Ok(0) => break CloseReason::ClosedByPeer,
                    Ok(n) => {
                        decoder.push(&chunk[..n]);
                        loop {
                            match decoder.next_frame() {
                                Ok(Some(payload)) => match decode_msg::<RemoteMessage>(&payload) {
                                    Ok(msg) => {
                                        let outcome = machine.on_message(msg, Instant::now());
                                        deadline = tokio::time::Instant::now() + timeouts.idle;
                                        for out in outcome.outgoing {
                                            if let Err(e) = write_control_frame(&mut writer, &out, timeouts.write).await {
                                                let reason = match e {
                                                    Error::Protocol(p) => CloseReason::Protocol(p),
                                                    _ => CloseReason::Io,
                                                };
                                                tracing::warn!(?reason, "atv-remote2 reply write failed; closing session");
                                                machine.mark_closed(reason);
                                                let _ = state_tx.send(machine.state().clone());
                                                return;
                                            }
                                        }
                                        if outcome.state_changed {
                                            let _ = state_tx.send(machine.state().clone());
                                        }
                                    }
                                    Err(Error::Protocol(p)) => {
                                        let reason = CloseReason::Protocol(p);
                                        tracing::warn!(?reason, "atv-remote2 decode failed; closing session");
                                        machine.mark_closed(reason);
                                        let _ = state_tx.send(machine.state().clone());
                                        return;
                                    }
                                    Err(_) => {
                                        let reason = CloseReason::Protocol("Control decode failed.");
                                        tracing::warn!(?reason, "atv-remote2 decode failed; closing session");
                                        machine.mark_closed(reason);
                                        let _ = state_tx.send(machine.state().clone());
                                        return;
                                    }
                                },
                                Ok(None) => break,
                                Err(Error::FrameTooLarge) => {
                                    let reason = CloseReason::Protocol("Control frame exceeded 64 KiB.");
                                    tracing::warn!(?reason, "atv-remote2 frame error; closing session");
                                    machine.mark_closed(reason);
                                    let _ = state_tx.send(machine.state().clone());
                                    return;
                                }
                                Err(Error::Protocol(p)) => {
                                    let reason = CloseReason::Protocol(p);
                                    tracing::warn!(?reason, "atv-remote2 frame error; closing session");
                                    machine.mark_closed(reason);
                                    let _ = state_tx.send(machine.state().clone());
                                    return;
                                }
                                Err(_) => {
                                    let reason = CloseReason::Protocol("Control framing error.");
                                    tracing::warn!(?reason, "atv-remote2 frame error; closing session");
                                    machine.mark_closed(reason);
                                    let _ = state_tx.send(machine.state().clone());
                                    return;
                                }
                            }
                        }
                    }
                    Err(err) => {
                        tracing::warn!(io_kind = ?err.kind(), "atv-remote2 read failed");
                        break CloseReason::Io;
                    }
                }
            }
            cmd = cmd_rx.recv() => {
                match cmd {
                    Some(SessionCmd::Key { code, dir, reply }) => {
                        let built = machine.build_key(code, dir);
                        let (res, should_close) = send_outbound(&mut writer, built, timeouts.write).await;
                        let _ = reply.send(res);
                        if let Some(reason) = should_close {
                            break reason;
                        }
                    }
                    Some(SessionCmd::Text { text, reply }) => {
                        let built = machine.build_text(&text);
                        let (res, should_close) = send_outbound(&mut writer, built, timeouts.write).await;
                        let _ = reply.send(res);
                        if let Some(reason) = should_close {
                            break reason;
                        }
                    }
                    Some(SessionCmd::AppLink { link, reply }) => {
                        let built = machine.build_app_link(&link);
                        let (res, should_close) = send_outbound(&mut writer, built, timeouts.write).await;
                        let _ = reply.send(res);
                        if let Some(reason) = should_close {
                            break reason;
                        }
                    }
                    Some(SessionCmd::Close(done)) => {
                        let _ = writer.shutdown().await;
                        let _ = done.send(());
                        break CloseReason::ClosedByClient;
                    }
                    None => break CloseReason::ClosedByClient,
                }
            }
            _ = tokio::time::sleep_until(deadline) => {
                if let Some(reason) = machine.check_idle(Instant::now(), timeouts.idle) {
                    break reason;
                }
                deadline = tokio::time::Instant::now() + timeouts.idle;
            }
        }
    };

    if close_reason == CloseReason::ClosedByClient {
        tracing::info!(reason = ?close_reason, "atv-remote2 control session closed");
    } else {
        tracing::warn!(reason = ?close_reason, "atv-remote2 control session closed");
    }
    machine.mark_closed(close_reason);
    let _ = state_tx.send(machine.state().clone());
}

async fn send_outbound(
    writer: &mut WriteHalf<TlsStream<TcpStream>>,
    built: Result<RemoteMessage, Error>,
    write_timeout: std::time::Duration,
) -> (Result<(), Error>, Option<CloseReason>) {
    let msg = match built {
        Ok(m) => m,
        Err(e) => return (Err(e), None),
    };
    match write_control_frame(writer, &msg, write_timeout).await {
        Ok(()) => (Ok(()), None),
        Err(err) => (Err(err), Some(CloseReason::Io)),
    }
}

async fn write_control_frame(
    writer: &mut WriteHalf<TlsStream<TcpStream>>,
    msg: &RemoteMessage,
    write_timeout: std::time::Duration,
) -> Result<(), Error> {
    let payload = encode_msg(msg)?;
    let frame = encode_frame(&payload)?;
    tokio::time::timeout(write_timeout, async {
        writer.write_all(&frame).await?;
        writer.flush().await?;
        Ok::<(), std::io::Error>(())
    })
    .await
    .map_err(|_| Error::Closed(CloseReason::Io))?
    .map_err(|_| Error::Closed(CloseReason::Io))
}

async fn read_control_frame(
    reader: &mut ReadHalf<TlsStream<TcpStream>>,
    decoder: &mut FrameDecoder,
    initial_handshake: bool,
) -> Result<RemoteMessage, Error> {
    let mut chunk = [0u8; 4096];
    loop {
        if let Some(payload) = decoder.next_frame()? {
            return decode_msg(&payload);
        }
        match reader.read(&mut chunk).await {
            Ok(0) => {
                return Err(if initial_handshake {
                    // TLS 1.3 peer rejecting our client certificate after Finished often closes immediately.
                    Error::TlsRefused
                } else {
                    Error::Closed(CloseReason::ClosedByPeer)
                });
            }
            Ok(n) => decoder.push(&chunk[..n]),
            Err(err) => {
                if let Some(rustls_err) = err
                    .get_ref()
                    .and_then(|e| e.downcast_ref::<rustls::Error>())
                {
                    return Err(map_rustls_error(rustls_err));
                }
                return Err(if initial_handshake {
                    Error::TlsRefused
                } else {
                    Error::Closed(CloseReason::Io)
                });
            }
        }
    }
}
