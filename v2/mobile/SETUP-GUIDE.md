# Set up ATV Optimizer for Android

ATV Optimizer is a free download on Google Play. It connects to your Android TV or Google TV over Wi-Fi, so you don't need a PC. This guide covers installing the app, connecting your TV, what to try first and how to tell me what happened.

## What you need

- An Android phone or tablet with Google Play, on Android 7.0 or later.
- An Android TV, Google TV or NVIDIA SHIELD you own or are authorized to manage, on the same Wi-Fi/local network as the phone. Fire TV is unsupported.
- The TV remote nearby. Know how to reach the TV's settings before changing anything.

## Install

1. **Check your Google account.** Open the Play Store on your phone and tap your profile picture to see which account it uses. If the phone has more than one account, switch there. Pro purchases and restores follow that account.
2. **Install from Google Play.** Open [ATV Optimizer on Google Play](https://play.google.com/store/apps/details?id=com.atvoptimizer.mobile) and install it.

If Google Play says the app isn't available, see [Troubleshooting](#troubleshooting). Only install ATV Optimizer from Google Play. Never install an ATV Optimizer APK from a third-party site.

## Connect your TV

For remote controls alone, tap **Use as a remote**, choose a compatible TV and enter the code shown on it. Leave Developer options off. If you also connect over ADB to another TV, Remote names the TV the other tabs control.

For Apps, Optimize, Diagnostics and Tweaks, connect over ADB.

1. Enable Developer options on the TV (typically Settings → About → select the build number repeatedly).
2. Enable the TV's available Network debugging or Wireless debugging setting. Names and support vary by TV/firmware.
3. Open ATV Optimizer and select the TV. Check the model before continuing. Approve the debugging authorization prompt **on the TV**.
4. If you need a code, enter the pairing port and code from the TV's pairing dialog. After pairing, scan again or enter the separate connection port on the TV's main Wireless debugging screen. Keep the pairing code private.
5. If discovery finds nothing, use the app's connection help. Confirm both devices are on the same local network and that guest-network/client isolation is not blocking them.

Automatic reconnects use the saved key. If the TV needs permission again, tap the saved TV or **Retry** and check the prompt on the TV.

Wireless debugging grants control of your TV. Enable it only on a trusted network, authorize only devices you recognize, and disable debugging when you no longer need it.

## What to try first

- **Connect:** connect to your TV as above. Note anything that didn't work the first time.
- **Home and Apps:** open the Home tab (the dashboard) and the Apps tab. Check that what they show belongs to your TV, and that apps the app doesn't recognize are labeled Unknown, never Safe.
- **Remote:** try navigation and Back while watching the TV. Leave power and reboot controls alone until the ordinary controls work. The two menus at the top pick the TV and the connection: Auto, Wi-Fi remote or ADB. With the Wi-Fi remote alone, anything that needs ADB is dimmed; tap it to connect.
- **Find Emergency recovery:** before changing anything, find More → Emergency recovery. It re-enables apps and is always free; it doesn't reverse every setting or Home-app change.
- **Reconnect:** close the app completely and reopen it, then try after a short network drop. Tell me if the app restarts, picks the wrong TV, reconnects unexpectedly or shows stale results.

Before you change an app: review the warning and preview, change one reversible nonessential item at a time, then verify the result and undo it. Never disable the last working Home app. Stop immediately if the TV becomes unstable or the selected TV is ambiguous.

## Send feedback

- **In the app:** **More → Report a bug** (before you connect: **Report a bug** under Support and privacy on the connection screen). One sheet offers three ways to send it: **Send** uploads your description and a short summary with no TV names, addresses or serial numbers; **Email** opens a draft with the full private report; **GitHub issue** opens a public, prefilled form that you submit yourself.
- **Email:** **bryanroscoe+atv@gmail.com**. Bugs, confusing screens and ideas all help.
- **GitHub:** https://github.com/bryanroscoe/shield_optimizer/issues

Useful details: the app version (**More → About**, **Support and privacy** on the connection screen, or Android Settings → Apps → ATV Optimizer at the bottom), your phone model and Android version, your TV model and its Android version, what you did, what you expected, what happened, and when (with your time zone). For connection issues, say whether it was discovery, authorization, code pairing or reconnect. Include the app's Support ID if you're asking about a report or data deletion.

Remove private TV names, network addresses, serial numbers, pairing codes, Pro codes, Google-account details and payment/order information from public issues. Send only the minimum needed through the private support channel. Never send passwords or verification codes.

Privacy and data deletion: https://atv-optimizer-telemetry.bryanroscoe.workers.dev/privacy

Project information: https://bryanroscoe.com/atv-optimizer/

## What's free and what Pro adds

Free: connecting, previewing your TV's Optimize plan, trying 1 free disable on a Safe to remove app, Optimize Restore, the remote, the app list and app details, diagnostics, files and APK backups, re-enabling apps and More → Emergency recovery.

Pro adds applying the full Optimize plan, disabling and uninstalling apps, launcher switching, changing tweaks, Snapshots and the expert Shell. It's a one-time Google Play purchase, US $4.99 or the local price shown in Google Play, with no subscription.

### Free Pro offer

The free Pro offer for the first 12 testers has ended. Codes already sent still work: [redeem yours below](#redeem-a-pro-promo-code). Ko-fi supporters can still get a code; see [Get the Android app](https://github.com/bryanroscoe/shield_optimizer#get-the-android-app) in the project README.

## Redeem a Pro promo code

1. On your Android phone, use the Google account your Play Store uses, the one you installed ATV Optimizer with. Open the link in your promo-code email, or choose one of these routes if you have just the code.
   - **In ATV Optimizer:** Open **More → Licensing**, then tap **Buy Pro** to open Google Play checkout. Tap the listed payment method or the arrow next to it and choose **Redeem code**.
   - **In the Play Store:** Tap your profile picture, then **Payments & subscriptions → Redeem code**.
2. Paste the code if it isn't already filled in, tap **Redeem**, then check the Google account and follow the prompts. If you started in the app, confirm the purchase only after Google Play shows a zero total. Cancel if it shows a charge.
3. Open ATV Optimizer within three days of redemption so the app can confirm it with Google Play. Check **More → Licensing** for **Current plan: Pro**. If it still shows **Free**, check the Play Store account and tap **More → Restore purchases**.

Each code works once. Keep it private. See the [public redemption guide with Google Play screenshots](https://bryanroscoe.com/atv-optimizer/testing/#redeem-code).

## Troubleshooting

**Google Play says the app isn't available, or it won't install.**
- Phone too old: the app needs Android 7.0 or later.
- Device not compatible: Google Play offers it only to phones and tablets it supports.
- Wrong account: sign in to the Play Store with the account you mean to use, and switch accounts there if the phone has several.
- Still stuck? Email me the exact message Google Play shows. Don't install an APK from anywhere else.

**No TVs found.** Put the phone and the TV on the same Wi-Fi, with the TV awake. A guest network, client isolation on the router or a VPN on the phone hides the TV. Check debugging is still on in Developer options. A SHIELD or older TV using Network debugging often doesn't show up in a scan: choose **Enter IP address manually** and use port 5555. On Google TV with Android 11 or later, open **Pair device with pairing code** on the TV, then scan again or type the address and port it shows.

**"Allow debugging?" never shows on the TV.** Read the app's error message. "The TV refused the connection", "Couldn't reach the TV" or "The TV took too long to answer" mean the phone never reached the TV, so there's nothing to approve: check the address, port, network and that debugging is on. "The TV connection timed out during setup" means the phone reached the TV and waited for approval: look at the TV, choose **Always allow**, then **Allow**, and connect again. Some SHIELDs hold on to an old prompt; the app suggests restarting the TV.

**The pairing code doesn't work.** Each code allows one try and stops working when the TV's pairing screen closes. The pairing port is different from the connect port. Reopen **Pair device with pairing code** on the TV for a fresh code.

**The connection dropped.** A banner with **Retry** and **Switch TV** appears when the TV stops answering, after a restart, a network change or when the TV sleeps. Wake the TV and tap **Retry**.

**I turned something off and the TV misbehaves.** **More → Emergency recovery** turns every disabled app back on, and it's always free. If the Home screen is gone, fix it from the phone while it's still connected, before restarting the TV: Wireless debugging can switch itself off after a restart. Emergency recovery doesn't undo settings changes or reinstall an uninstalled app.

**I paid for Pro or redeemed a code, but the app still says Free.** Tap **More → Restore purchases**. The phone's Play Store has to be on the Google account that paid or redeemed the code. A pending payment unlocks once Google completes it.

Something else? Email **bryanroscoe+atv@gmail.com**.

## For the developer

The public version of this guide is https://bryanroscoe.com/atv-optimizer/testing/ (source: the bryanroscoe.com repository; the URL kept its tester-era path); keep the two in step.

Every `mobile-v*` tag still releases to Internal testing and the closed track `alpha` first. The tester Google Group stays open, so anyone in it gets each build once Google approves it, before production does. Production gets a release only when you promote a tested one with the release workflow's mode `promote`, over the Play API ([RELEASE.md, Production releases](RELEASE.md#production-releases)): run the release checks on the Internal or closed-track copy first. This guide is preparation, not a claim that those checks passed.

Purchase tests run only on accounts in Play Console's **License testing**, with Google's test payment methods, following the [purchase test script](RELEASE.md#purchase-test-script-license-tester-closed-or-internal-track-build-installed-from-play). The reviewer access code is reserved for Google.
