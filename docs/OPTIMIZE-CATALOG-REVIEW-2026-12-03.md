# Optimize catalog review — 2026-12-03

Assessed two previously unreviewed exact IDs: accepted 0, held 2. Source pin:
`b3ba652f81ef752d45ac93a950dd9256a09b3ada` (529 profiles), merged in PR #456.
The former source-refresh owner is settled; no open catalog PR or competing
catalog process was found. This batch uses one T3-managed implementation checkout.

## Smartdevice e-manual: hold

`com.Smartdevice.emanual`: 29 active, 1 commented, 2 note profiles. All occurrences
and original surrounding comments were inspected. Many lists call it an on-screen
manual, but that is upstream description, not independently established identity.
The pinned [Skyworth SW-22HK NF list](https://github.com/Gathin23/cleanyourtv/blob/b3ba652f81ef752d45ac93a950dd9256a09b3ada/examples/skyworth-sw-22hk-nf/debloat.txt#L15-L17)
reports that the input-driver guard skipped it because dumpsys lacked a permission
block. It stays enabled and commented at line 37. This is inability to inspect,
not evidence that it actually is an input driver. The context is SW6H / MediaTek
m7332, Android TV 11, firmware RTT2.220103.001; the SW-22SA sister profile is Android
14, so the shared device code cannot establish interchangeable behavior.

[Sharp's official manual](https://global.sharp/restricted/support/aquos/emanual/asia/pdf/gu/android11/eng/gu_eng.pdf)
documents TV functions and settings but supplies no exact package mapping or
package-disable guarantee. Exact-ID searches yielded derived debloat catalog pages,
not vendor component/caller documentation. No exact primary identity, dependencies,
disable consequences, recovery or enforceable firmware scope was established.
Do not turn that uncertainty into an optional Caution suggestion.

## Android HTMLViewer: hold

`com.android.htmlviewer`: 28 active, 1 commented, 4 note profiles. The
[AOSP Android 13 manifest](https://android.googlesource.com/platform/packages/apps/HTMLViewer.git/+/refs/tags/android-13.0.0_r63/AndroidManifest.xml)
establishes the exact package and exported VIEW handler for HTML/plain text.
The pinned [implementation](https://android.googlesource.com/platform/packages/apps/HTMLViewer/+/894f009785d395a9dfa08fa521f941552c509017/src/com/android/htmlviewer/HTMLViewerActivity.java)
uses WebView, blocks network loads and JavaScript, and handles compressed files.
It is not the system WebView provider.

Crucially, [AOSP TV Settings LicenseActivity](https://android.googlesource.com/platform/packages/apps/TvSettings/+/33e2d5bae6eea7e9582498aa9a07fb50c38f1ed9/Settings/src/com/android/tv/settings/about/LicenseActivity.java)
explicitly targets this package to show license notices; a missing handler leads
to its unavailable error. Disabling can therefore remove a Settings function in
this implementation. This source evidence does not certify every vendor image.
Complete vendor callers, target build behavior and recovery remain unverified.

Pinned source conflicts remain intact: [Challenger R3:17–18](https://github.com/Gathin23/cleanyourtv/blob/b3ba652f81ef752d45ac93a950dd9256a09b3ada/examples/challenger-r3/debloat.txt#L17-L18)
and [Sony VU2:31–32](https://github.com/Gathin23/cleanyourtv/blob/b3ba652f81ef752d45ac93a950dd9256a09b3ada/examples/sony-bravia-vu2/debloat.txt#L31-L32)
report guard skips when permission inspection fails. Challenger is Android 11;
VU2 spans Android 11/14. TCL Q7C leaves the package commented at line 119;
Xiaomi AESP0 describes owner-choice disable at line 97. Neither frequency nor
whole-list restore instructions establish safe isolated removal or recovery.
The [Tornado list:64–69](https://github.com/Gathin23/cleanyourtv/blob/b3ba652f81ef752d45ac93a950dd9256a09b3ada/examples/tornado-65ua1400e/debloat.txt#L64-L69)
reports overriding the guard for six packages including HTMLViewer; HDMI was
checked before those six, not immediately after. This is not post-disable HDMI
verification. Its second unit lacks the e-manual entirely (lines 21–24), which
does not prove removal safety on a unit where it is installed.

## Review and validation scope

Implementation research and exactly one inherited-model read-only independent
reviewer assess the same two identities, primary sources, pinned observations,
dependencies, consequences, recovery and applicability. Both must agree before
promotion; no entries are promoted. Reconsider holds on 2027-01-02 or material
new evidence. Prior ledger decisions are preserved verbatim, including their pins.

The refreshed pin causes the queue tool to resurface older-pin holds; these are
not automatically new evidence and were skipped manually. After this batch the
raw queue contains 1,834 active candidates, including older-pin held identities.
Next useful unreviewed candidate: `com.mediatek.android.leanbacklauncher.partnercustomizer`.
Compare changed observations before reopening any prior hold.

Only the research ledger and this note change. No loader, safety, planner, app
list, demo, fixture, UI, license or source data changes. Galleries, screenshots
and videos do not apply. Queue/source tests, provenance and exact prior-ledger
preservation are the affected local checks; hosted substantive CI is required
before merge. No native packaging, hardware test, deployment or release.
