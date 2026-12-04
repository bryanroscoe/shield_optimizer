# ATV Optimizer for desktop

ATV Optimizer for **macOS, Windows, and Linux** is completely free with no paid tier. It shares the same audited Rust safety engine as the Android app and connects over Wi-Fi using built-in Rust ADB — no terminal, separate `adb` install, or scripting required.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="../v2/screenshots/gallery.gif" />
    <source media="(prefers-color-scheme: light)" srcset="../v2/screenshots/gallery-light.gif" />
    <img alt="ATV Optimizer desktop walkthrough (demo data)" src="../v2/screenshots/gallery.gif" />
  </picture>
  <br />
  <sub>Walkthrough shows demo data, not a live TV.</sub>
</p>

## Install

### macOS: Homebrew (recommended)

```sh
brew tap bryanroscoe/shield-optimizer
brew install --cask atv-optimizer
```

Homebrew clears the macOS quarantine flag automatically, so the app opens with a normal double-click. Upgrade with `brew upgrade --cask atv-optimizer`, or use in-app updates.

### Direct installers (macOS, Windows, Linux)

Download the latest stable `v2-*` release from [**Releases**](https://github.com/bryanroscoe/shield_optimizer/releases) (`v0.*` releases contain the legacy PowerShell script):

| OS | File |
|---|---|
| **Windows** | `.msi` or `_x64-setup.exe` |
| **macOS** | `_universal.dmg` (Apple Silicon + Intel) |
| **Linux** | `.AppImage`, `.deb`, `.rpm`, or `_x86_64.flatpak` |

### First launch

macOS builds are **ad-hoc signed and not notarized**, and Windows builds are unsigned, so your OS may show a one-time warning on first launch (updater artifacts are separately signed with Ed25519):

- **macOS** (`.dmg` only; Homebrew skips this): on macOS 15+ click **Done**, then open **System Settings → Privacy & Security → Open Anyway**, or run:
  ```sh
  xattr -dr com.apple.quarantine "/Applications/ATV Optimizer.app"
  ```
  Also click **Allow** when macOS 15+ asks whether ATV Optimizer can find devices on your **Local Network**.
- **Windows** (SmartScreen): click **More info → Run anyway**.
- **Linux**: run `chmod +x ATV.Optimizer*.AppImage` for the AppImage. For Flatpak, run `flatpak install --user ATV.Optimizer_*_x86_64.flatpak` (Flatpak does not self-update; install newer `.flatpak` bundles the same way).

## Desktop troubleshooting

### macOS Local Network permission

If nothing is found on macOS — even when entering a TV's IP address directly — macOS is likely blocking local network access:

1. Open **System Settings → Privacy & Security → Local Network**.
2. Turn **ATV Optimizer** on. If it already looks on, toggle it off and back on. If it appears more than once, enable every entry.
3. Return to ATV Optimizer and click **Scan LAN**.

### Built-in ADB vs. Google platform-tools (USB)

- **Built-in ADB is network-only.** It connects directly to TVs over Wi-Fi/Ethernet and shares keys with platform-tools in both directions.
- **USB debugging or fallback:** switch to **Google platform-tools** in **Settings → ADB → ADB engine** (or from the connection screen). Switching takes effect immediately, and you can switch back anytime.
- **macOS + Google platform-tools:** after an app update, macOS cuts off an `adb` server left running by an older build. The app detects and restarts it automatically; you can also click **Restart ADB** manually.

### Saved TVs & Wake-on-LAN

Network TVs are saved after their first connection and dialled directly on launch so sleeping boxes still show up. If a saved TV says **Didn't answer**, wake it and click **Connect**. When the app knows the TV's MAC address, **Connect** sends a Wake-on-LAN packet first and retries for about 30 seconds (many TVs ignore WoL while asleep, especially on Wi-Fi). Launch never sends WoL automatically.

### Pair PIN on desktop

With Android 11+ Wireless debugging, enter the pairing **IP:port** and 6-digit code from **Pair device with pairing code** in **Pair PIN**. Desktop attempts to discover and connect to the TV's separate connect port automatically; if it cannot find it, go back to the TV's main **Wireless debugging** screen and enter the connect **IP:port** under **Add by IP**.

For general TV debugging setup and connection help, see [Connection troubleshooting](TROUBLESHOOTING.md).

## Upgrading from Shield Optimizer (pre-2.5.0)

ATV Optimizer was previously named **Shield Optimizer** (same app and update channel). Starting in 2.5.0 it uses the new name for its data folder and app identifier; first launch copies your settings, snapshots and logs automatically and leaves the old copies intact.

- **Windows:** the `-setup.exe` installer (and in-app updates of a setup install) removes a leftover "Shield Optimizer" entry. The `.msi` does not — remove the old entry from Add/Remove Programs yourself.
- **macOS:** `Shield Optimizer.app` renames itself to `ATV Optimizer.app` on quit. If you end up with both, drag `Shield Optimizer.app` to the Trash.
- **Homebrew:** the cask is now `atv-optimizer`; `shield-optimizer` continues to work and `brew upgrade` moves you over.
