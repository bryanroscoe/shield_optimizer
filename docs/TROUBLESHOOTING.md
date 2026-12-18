# Connection troubleshooting

Help for finding your TV, approving debugging, and pairing on Android 11+. For macOS Local Network, Google platform-tools, USB debugging, Wake-on-LAN, or upgrading from Shield Optimizer, see the [Desktop guide](DESKTOP.md#desktop-troubleshooting).

## Can't find your TV?

- **Same trusted local network.** Make sure your phone or computer and your TV are on the same trusted Wi-Fi/LAN. Guest networks and router "AP / client isolation" block devices from reaching each other.
- **Turn on debugging on the TV.** See [Before you start](../README.md#before-you-start). Both apps include brand-by-brand menu steps for 19 TV makers inside the connection help sheet.
- **How discovery works:**
  - **Android app:** discovers TVs advertised over mDNS on your local network. For older TVs that don't advertise over mDNS (such as legacy port-5555 Network debugging), enter the TV's IP address manually.
  - **Desktop app:** sweeps your local subnet on port 5555 *and* listens for mDNS announcements (used by Android 11+ Wireless debugging).
- **Computer on more than one network (desktop).** Scan LAN sweeps up to four networks your computer's network adapters are on, the default gateway's first. VPN, virtual machine, bridge and container adapters are left out. If your TV is on one of those, or a scan reaches a network you don't want checked, pick the network in **Settings › ADB › Scan LAN networks**. With a full-tunnel VPN on, the VPN's network is normally skipped, but a VPN adapter that looks like ordinary Ethernet and holds the default gateway can still be swept as the gateway's network (as in earlier versions); pick your home network in Settings to avoid that. `ATV_OPTIMIZER_SUBNET` (for example `192.168.1`) overrides the setting for one launch.
- **Wake a sleeping TV.** Saved TVs are dialled directly on launch. If a saved TV says **Didn't answer**, wake it with its physical remote and tap/click **Connect**.
- **Different device at the same IP.** Saved TVs match on verified hardware ID (`ro.serialno`), never IP address alone. If DHCP assigns an old IP to a different device, the app shows **Different device** instead of silently connecting to the wrong TV.

## "Not allowed yet" / approving debugging

A TV that has never trusted your phone or computer appears as **Not allowed yet**. Scanning never pops an authorization dialog on the TV.

1. Tap/click **Connect** or **Request approval** on the TV's row.
2. On the TV, confirm you recognize the device, check **Always allow** if you want the TV to remember it, and choose **Allow** on the "Allow debugging?" (or "Allow USB debugging?") prompt.
3. Desktop waits up to 10 minutes (**Cancel** stops waiting). TVs that already trust Google's `adb` on that computer connect without asking again.

## Android 11+ Wireless debugging (Pair PIN)

Newer Android TV / Google TV devices use **Wireless debugging**, which listens on a random port that changes every time Wireless debugging is toggled.

1. On the TV, open **Settings → Developer Options → Wireless debugging → Pair device with pairing code**.
2. In ATV Optimizer, open **Pair PIN** and enter the **IP:port** and 6-digit code shown in the pairing dialog. Keep pairing codes private.
3. **Connecting after pairing:**
   - **Android app:** pairing trusts your phone but does not connect on its own. Go back to the TV's main **Wireless debugging** screen and either scan again or enter the separate **IP:port** shown there to connect.
   - **Desktop app:** built-in ADB attempts to discover and connect to the separate connect port automatically; if it asks for the port, enter the IP:port from the TV's main **Wireless debugging** screen under **Add by IP**.

## Finishing up (security)

Network and Wireless debugging grant control over your TV, and legacy port-5555 debugging may be unencrypted. Only enable debugging on a trusted local network, authorize only devices you recognize, and **turn Network / Wireless debugging back off** in the TV's Developer Options when you finish. You can revoke all trusted devices anytime via **Revoke USB debugging authorizations** in the TV's Developer Options (removing a saved TV in the app does not revoke its keys on the TV).
