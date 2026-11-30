# Optimize catalog review — 2026-11-30

Assessed two previously unreviewed exact IDs from pinned CleanYourTV commit
`8672e68e8a24c1258e4662cd11daa4ed13795dad`: accepted 0, held 2.
Frequency prioritizes investigation; it is not removal-safety evidence.

## TCL exhibit: hold

`com.tcl.exhibit`: 24 active, 2 commented, 0 note profiles. TCL documents
[T-Exhibition art features](https://tcl.helpjuice.com/en_US/nxtframe-televisions/t-exhibition-turning-your-tcl-tv-into-a-work-of-art)
and a [Store/Home settings switch](https://support.tcl.com/en_CA/how-to-switch-your-tcl-google-tv-from-store-mode-to-home-mode).
Neither establishes this exact package's components, callers or disable/recovery
contract. A settings switch is not evidence for package removal.

Pinned [C7K:51](https://github.com/Gathin23/cleanyourtv/blob/8672e68e8a24c1258e4662cd11daa4ed13795dad/examples/tcl-65c7k-google-tv/debloat.txt#L51)
calls it a store-demo switcher on Android 14 UTT2.250416.001. In contrast,
[55Q6CX1:36–44](https://github.com/Gathin23/cleanyourtv/blob/8672e68e8a24c1258e4662cd11daa4ed13795dad/examples/tcl-55q6cx1/debloat.txt#L36-L44)
keeps it under DO NOT DISABLE as T-Exhibit ambient picture mode on Android 12
STT2.221228.001 AS35. The
[75P8K:79–86](https://github.com/Gathin23/cleanyourtv/blob/8672e68e8a24c1258e4662cd11daa4ed13795dad/examples/tcl-75p8k/debloat.txt#L79-L86)
commented entry was not tested on that unit. Optional-only scope, consequences
and full recovery remain unresolved. Hold rather than assign family-wide Caution.

## TCL T-Solo: hold

`com.tcl.t_solo`: 24 active, 10 commented, 12 note profiles. TCL's
[audio settings](https://support.tcl.com/en_CA/us-headphones-setup-configuration/tcl-google-tv-audio-settings)
and [Bluetooth guidance](https://support.tcl.com/en_US/can-i-connect-bluetooth-devices-to-google-tv)
describe audio routing, pairing and reconnecting. The independent reviewer also
found TCL's [A300 Pro design page](https://www.tcl.com/global/en/tcl-design/design-works/tcl-a300pro-tv),
which names T-Solo within Art Mode's RELAX listening function. None binds those
features to this exact package's components or establishes isolated disable,
uninstall or recovery behavior.

Pinned [BeyondTV4:8–12](https://github.com/Gathin23/cleanyourtv/blob/8672e68e8a24c1258e4662cd11daa4ed13795dad/examples/tcl-beyondtv4-uk/debloat.txt#L8-L12)
warns about `TV_INPUT_HARDWARE` and HDMI/AV recovery on AR05. This is a source
observation, not independent confirmation that a permission proves dependency.
[G03:125–127,232](https://github.com/Gathin23/cleanyourtv/blob/8672e68e8a24c1258e4662cd11daa4ed13795dad/examples/tcl-g03-google-tv/debloat.txt#L125-L127)
keeps it on AR09 (50S546), while AR11 differs. The
[C7K AU:25–26](https://github.com/Gathin23/cleanyourtv/blob/8672e68e8a24c1258e4662cd11daa4ed13795dad/examples/tcl-65c7k-google-tv/debloat.txt#L25-L26)
only hides its tile. Descriptions range from Bluetooth private listening to a
[promotional service](https://github.com/Gathin23/cleanyourtv/blob/8672e68e8a24c1258e4662cd11daa4ed13795dad/examples/tcl-32l5a/debloat.txt#L18).
Exact callers, input/audio dependencies, recovery and enforceable firmware scope
remain unresolved. Hold.

## Review scope and validation

Implementation research and exactly one inherited-model read-only reviewer
independently checked both exact identities, primary sources, pinned keep and
disable observations, purpose, dependencies, removal consequences, recovery and
applicability. Both agree HOLD until 2026-12-30 or material new evidence. The same
reviewer checks the final diff; no additional reviewer or model API is used.

Only this note and the research ledger change. App lists, accepted entries,
safety/planner authorities, source pins, MIT notices and proprietary license
remain unchanged. No UI changes or new fixture entries: galleries, screenshots
and video are inapplicable. No native build, packaging, hardware, phone selection,
billing, deployment or release.

Queue tests (4), source tests (15), provenance check (427 profiles), prior-ledger
preservation and diff checks passed. After these holds, 1,583 active candidates
remain queued, 65 identities held and 88 curated. Hosted substantive CI is
required before merge. Next batch begins with `com.sony.dtv.demosystemsupport`;
skip unchanged holds until due or new evidence.
