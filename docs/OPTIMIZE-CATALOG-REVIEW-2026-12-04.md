# Optimize catalog review — 2026-12-04

Two previously unreviewed exact identities assessed: accepted 0, held 2.
Source pin: `b3ba652f81ef752d45ac93a950dd9256a09b3ada` (529 profiles).
Current main and the clean T3-managed implementation checkout matched
`3d4ed9dc6ba6568d36dfad323d22711382331de7`. No open catalog PR,
competing active catalog thread/child or catalog process was found; durable
ownership was recorded before editing. Capacity was 55 GiB free.

## MediaTek launcher customizer: hold

`com.mediatek.android.leanbacklauncher.partnercustomizer`: 25 active,
3 commented-out and 14 note profiles. All exact occurrences, neighboring
comments and model/OS context were inspected in the pinned imported originals.

- [Cecotec Shandao lines 25–27](https://github.com/Gathin23/cleanyourtv/blob/b3ba652f81ef752d45ac93a950dd9256a09b3ada/examples/cecotec-shandao/debloat.txt#L25-L27) retains the exact ID, reporting a widget-provider dependency, tv.service crash loops after reboot and lost Input/remote hotkeys. Its cross-reference to CHiQ Android 11 actually describes the Google-named package there; do not silently equate these identities or treat the cross-reference as proof for this exact ID.
- [CHiQ GTVU65 lines 69–72](https://github.com/Gathin23/cleanyourtv/blob/b3ba652f81ef752d45ac93a950dd9256a09b3ada/examples/chiq-gtvu65/debloat.txt#L69-L72) instead says this MediaTek implementation provides config rather than widget, with Input and tv.service working after reboot on its Google TV 14 build. These observations cannot establish the same behavior on another firmware.
- [OnePlus Cebu line 61](https://github.com/Gathin23/cleanyourtv/blob/b3ba652f81ef752d45ac93a950dd9256a09b3ada/examples/oneplus-tv-cebu/debloat.txt#L61) keeps it for stock Inputs/Wi-Fi icons. [CANDY line 42](https://github.com/Gathin23/cleanyourtv/blob/b3ba652f81ef752d45ac93a950dd9256a09b3ada/examples/candy-android-tv-dvb/debloat.txt#L42) reports losing the stock Wi-Fi icon.
- [Tuvio lines 44–47 and 115–118](https://github.com/Gathin23/cleanyourtv/blob/b3ba652f81ef752d45ac93a950dd9256a09b3ada/examples/tuvio-td43ufbcv5/debloat.txt#L44-L47) reports no visible loss but firmware re-enabling the package at every reboot; it stays commented out. That does not establish persistent disable or recovery elsewhere.

## Smartdevice launcher customizer: hold

`com.smartdevice.leanbacklauncher.customizer`: 25 active, 0 commented-out,
1 note profiles. The original descriptions mostly identify stock-home partner
rows or a Shop tab. However, [Noblex Shinjuku lines 22–23](https://github.com/Gathin23/cleanyourtv/blob/b3ba652f81ef752d45ac93a950dd9256a09b3ada/examples/noblex-shinjuku/debloat.txt#L22-L23)
reports losing Inputs and Wi-Fi icons from the stock top bar; its alternative
launcher makes this acceptable to that owner, not necessarily to our users.
The profile is Skyworth-built MediaTek m5621 / Android TV 11.
[Panasonic SW4H line 52](https://github.com/Gathin23/cleanyourtv/blob/b3ba652f81ef752d45ac93a950dd9256a09b3ada/examples/panasonic-4ktv-0su/debloat.txt#L52)
describes rows and the Shop tab; [Skyworth SW-22HK NF line 32](https://github.com/Gathin23/cleanyourtv/blob/b3ba652f81ef752d45ac93a950dd9256a09b3ada/examples/skyworth-sw-22hk-nf/debloat.txt#L32)
describes injected rows on Android TV 11. Other SW6H profiles run Android 14;
a shared board or description does not certify interchangeable behavior.

## Primary evidence, agreement and limits

Exact-ID searches by implementation and independent reviewer found upstream
observations and derived lists, without exact developer/vendor implementation
or a recovery contract. The [AOSP Google sample receiver](https://android.googlesource.com/device/sample/+/android-5.1.1_r4/apps/LeanbackCustomizer/src/com/google/android/leanbacklauncher/partnercustomizer/PartnerReceiver.java)
shows a system customization mechanism for partner-row notifications. Its Google
package is a different identity from both candidates; it cannot establish their
components, callers, or optional-only behavior. No aliasing is justified.

Both agents agree HOLD. Exact vendor components/callers, complete disable and
uninstall consequences, recovery and enforceable firmware scope remain unknown.
Whole-list undo and general Android re-enable behavior do not prove that every
lost vendor function recovers. Reconsider on 2027-01-03 or material new evidence.
Frequency is triage only; neither Caution suggestions nor compatibility claims
are added. Prior decisions, pins and upstream comments remain intact.

Implementation research and exactly one inherited-provider/model read-only
reviewer cover the same two identities, primary evidence, all pinned occurrences,
dependencies, consequences, recovery and applicability; the reviewer also checks
the final diff. No other agents, paid APIs or hardware work are used.

The raw queue falls from 1,834 to 1,832 active candidates. It still resurfaces
older-pin holds; unchanged holds were skipped manually. Next useful previously
unreviewed ID: `com.sony.dtv.b2b.vendorprotocol`.

The catalog scope changes only this note and research ledger. No app lists, safety/planner/loader,
source snapshot, licenses, demos, fixtures or UI change; existing gallery evidence
is unaffected and screenshots/video are inapplicable. Affected local validation
covers queue/source tests, provenance and prior-ledger preservation; substantive
hosted CI is required before merge. No native packaging, deployment or release.

## CI follow-up

Two hosted attempts failed the pre-existing mobile row-centering assertion
(700/701 mobile tests passed). Its details box was captured before several
asynchronous browser calls and compared with a later choice box. The test now
measures both centers in one browser evaluation and prints the coordinates on
failure, keeping the same two-pixel tolerance. No runtime CSS or UI changes.
The original and corrected full parity suite each passed 17 tests locally;
hosted checks on the corrected head remain the acceptance gate. This is a
measurement correction, not hardware or cross-platform acceptance evidence.
