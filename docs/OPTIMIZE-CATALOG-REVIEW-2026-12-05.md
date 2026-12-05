# Optimize catalog review — 2026-12-05

Two previously unreviewed exact identities assessed: accepted 0, held 2.
Source pin: `b3ba652f81ef752d45ac93a950dd9256a09b3ada` (529 profiles).
Implementation checkout and fetched main matched
`edde9723ca7f6d171cbf46a59bd289525a004c32`. No open catalog PR,
competing active catalog thread/child or catalog process was found. Ownership
is recorded in the durable task manifest; 55 GiB free, checkout 43 MiB.

## Sony vendor protocol: hold

`com.sony.dtv.b2b.vendorprotocol`: 24 active, 2 commented-out and 17 note
profiles. All exact occurrences, neighboring comments and model/OS metadata
were inspected from the pinned imported originals. Frequency is triage only.

- [BRAVIA 4K GB](https://github.com/Gathin23/cleanyourtv/blob/b3ba652f81ef752d45ac93a950dd9256a09b3ada/examples/sony-bravia-4k-gb/debloat.txt#L90-L91) reports a Node.js SDDP broadcaster of model/MAC/IP for Control4-style home automation, with a re-enable warning for people using it.
- [KD-55XF7596](https://github.com/Gathin23/cleanyourtv/blob/b3ba652f81ef752d45ac93a950dd9256a09b3ada/examples/sony-kd-55xf7596/debloat.txt#L133) keeps it because the owner uses home automation; GB-US also leaves it commented out. These are retained observations, not votes for removal.
- [KD-55X8000C China Android 7](https://github.com/Gathin23/cleanyourtv/blob/b3ba652f81ef752d45ac93a950dd9256a09b3ada/examples/sony-kd-55x8000c/debloat.txt#L78-L81) associates it with the Node runtime. Other profiles label it hotel/B2B control. The complete component/caller graph is unknown.
- [KD-55X80J China Android 12](https://github.com/Gathin23/cleanyourtv/blob/b3ba652f81ef752d45ac93a950dd9256a09b3ada/examples/sony-kd-55x80j/debloat.txt#L26-L27) reports factory-disabled and shell cannot toggle. Other firmware also ships it disabled; that does not establish the effect of disabling an enabled installation or successful recovery.

[Sony's primary monitor settings documentation](https://pro-bravia.sony.net/setup/device-settings/classic/)
describes Control4 integration and enabling its setting when used. It does not
map the exact package to isolated components or guarantee disable/uninstall and
recovery behavior. No exact-ID primary implementation or enforceable optional-only
firmware scope was established. Hold pending that evidence.

## Google-named launcher customizer: hold

`com.google.android.leanbacklauncher.partnercustomizer`: 23 active,
0 commented-out and 17 note profiles. All exact occurrences and original context
were inspected; none is equated with the MediaTek or Smartdevice IDs.

The [AOSP sample manifest](https://android.googlesource.com/device/sample/+/9e155c8e6d3e4ef2d8e72645c0c254fa5863c18b/apps/LeanbackCustomizer/AndroidManifest.xml)
uses this exact package ID and receives partner-customization/package changes.
Its [receiver implementation](https://android.googlesource.com/device/sample/+/9e155c8e6d3e4ef2d8e72645c0c254fa5863c18b/apps/LeanbackCustomizer/src/com/android/leanbacklauncher/partnercustomizer/PartnerReceiver.java)
posts partner-row notifications for TED and Play Movies. This establishes sample
functionality, not equivalence to deployed OEM code under the same ID.

- [CHiQ AI PONT Android 11, RTO2.250508.001](https://github.com/Gathin23/cleanyourtv/blob/b3ba652f81ef752d45ac93a950dd9256a09b3ada/examples/chiq-ai-pont/debloat.txt#L1-L18) reports a `tvlauncher.widget` provider dependency: after reboot, `com.mediatek.tv.service` crash-loops and Input/other remote hotkeys stop working without it. Keep warnings recur on RCA Android 14 and other AI PONT-family profiles; do not broaden a sample-based assessment to those builds.
- [JVC UK sadang](https://github.com/Gathin23/cleanyourtv/blob/b3ba652f81ef752d45ac93a950dd9256a09b3ada/examples/jvc-uk-4k-sadang/debloat.txt#L87-L91) reports an earlier disable without visible failure but explicitly keeps it pending logcat inspection. That is uncertainty, not a verified contradiction of the reboot dependency.
- [Hisense hamamatsucho](https://github.com/Gathin23/cleanyourtv/blob/b3ba652f81ef752d45ac93a950dd9256a09b3ada/examples/hisense-hismart-2k-atv4-hamamatsucho/debloat.txt#L19-L21) loses stock Inputs, Wi-Fi and notification icons; Input key/Settings still work there. [Panasonic TH-40HS550K](https://github.com/Gathin23/cleanyourtv/blob/b3ba652f81ef752d45ac93a950dd9256a09b3ada/examples/panasonic-th-40hs550k/debloat.txt#L28-L30) likewise loses stock Inputs/Wi-Fi icons. Owners using replacement launchers may accept this, but it is not generally optional-only functionality.

Complete vendor callers, disable/uninstall effects and recovery remain unresolved.
A generic re-enable or whole-list undo does not establish recovery of all affected
functions. Current common/family scope cannot enforce the firmware exclusions.
Hold; no Caution action is added.

## Review and validation scope

Implementation research and exactly one inherited-provider/model independent
read-only reviewer cover the same two identities, all pinned observations,
primary evidence, dependencies, removal/recovery and applicability. Both agents agree HOLD for both packages; the reviewer found no actionable
final diff findings and verified preservation of every prior ledger decision. Reconsider on 2027-01-04
or when material new evidence arrives. Older decisions remain intact, including
older-pin holds that resurface in the queue; due holds remain eligible for future
bounded work rather than being silently reassessed here.

This batch changes only the research ledger and this note. App lists, loader,
planner, safety, demos, fixtures, UI, licenses and source snapshot are unchanged;
existing galleries are unaffected. Screenshots and video are inapplicable to
non-actionable bookkeeping. No native packaging, hardware, release or deploy.
Local checks cover queue/source tests, provenance, prior-ledger preservation and
diff whitespace. Full hosted checks are the merge gate, not inferred from local
checks. Raw pending active candidates fall from 1,832 to 1,830; next previously
unreviewed identity is `com.sony.dtv.bivlinfo`.
