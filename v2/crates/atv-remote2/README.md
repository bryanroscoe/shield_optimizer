# `atv-remote2`

Clean-room Rust implementation of the Android TV Remote Protocol v2 (TLS control on TCP port 6466) and Google Polo pairing (TLS on TCP port 6467).

## Architecture

- **Pure protocol & state layer:** `frame`, `proto`, `secret`, and `machine` perform no disk, clock, or socket I/O.
- **Identity & pinning layer:** `identity` manages the persistent RSA-2048 client identity (`client-key.pem` + `client-cert.der`) and verifies every TV TLS connection with an SPKI SHA-256 pin (`r2:<64 lower hex>`) **and** real handshake signature verification (`rustls::crypto::verify_tls12_signature` / `verify_tls13_signature`).
- **Async transport & probes:** `net`, `pairing`, `session`, and `probe` use `tokio-rustls` + `ring` (`default-features = false`, zero `aws-lc-sys`).

## Reference Attribution

The protocol message definitions in `proto/polo.proto` and `proto/remotemessage.proto` are reference summaries derived from Apache-2.0 open specifications and compatible protocol definitions (Google Polo pairing protocol and `androidtvremote2`). They are not compiled by a build script; Rust serializers in `src/proto/` use `quick-protobuf`.

## Pairing Security Note

During pairing on TCP 6467, the TV displays a 6-character hexadecimal code whose first byte is a local check byte (`SHA256(...)[0]`) and whose trailing 2 bytes are a 16-bit nonce. As with Google's own Android TV Remote app, that 16-bit nonce protects against casual typos and passive listeners, not an active on-path LAN attacker racing the active pairing window. Never describe pairing as stronger than a LAN window check. Once paired, reconnects enforce strict SPKI pinning (`IdentityChanged` blocks mismatched keys before any application frame is sent).

## Physical TV / Emulator Verification Checklist (`P0-verify`)

All wire behavior in this crate has been verified against `mock_tv` and captured unit fixtures; the six protocol details below still require confirmation against real hardware traces (Google TV / Shield TV / Sony Google TV) and the Google TV emulator:

1. **`FEATURES` capability mask:** confirm whether real TVs require `615` (`PING | KEY | IME | POWER | VOLUME | APP_LINK`) or `622` as observed in some community captures.
2. **Ping cadence & idle timeout:** confirm the TV's actual ping interval (~5 s) and whether the 45 s idle threshold produces zero false disconnects during playback or screensaver states.
3. **IME text entry (`RemoteImeBatchEdit`):** confirm whether sending text replaces the active field value or appends to it on real TV keyboards/apps.
4. **App deep links (`market://launch?id=<pkg>`):** confirm `RemoteAppLinkLaunchRequest` with `market://launch?id=<pkg>` reliably launches installed apps on Chromecast with Google TV, NVIDIA Shield TV, and Sony/TCL Google TV.
5. **IME blur signaling:** confirm how real TVs signal that a text field lost focus (`RemoteImeShowRequest` / `RemoteImeBatchEdit` empty status vs absence of subsequent focus messages).
6. **Standby reachability:** confirm whether target TV models keep TCP 6466 / `_androidtvremote2._tcp.` reachable while in standby (network standby / Remote Start) and accurately transition `RemoteStart { started }` on wake (`KEYCODE_WAKEUP` = 224).
