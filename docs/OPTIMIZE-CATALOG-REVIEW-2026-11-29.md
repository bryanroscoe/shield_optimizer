# Optimize catalog review — 2026-11-29

Assessed two previously unreviewed exact IDs from pinned CleanYourTV commit
`8672e68e8a24c1258e4662cd11daa4ed13795dad`: accepted 0, held 2.
Frequency prioritizes investigation; it is not removal-safety evidence.

## Sony promotions: hold

`com.sony.dtv.promos`: 25 active, 0 commented, 10 note profiles.
The [exact developer listing](https://play.google.com/store/apps/details?id=com.sony.dtv.promos)
identifies My BRAVIA and limited-country availability. Sony's
[offer instructions](https://www.sony.com/electronics/support/articles/00229695)
cover registration and promotional redemption, with offers varying by model and
country. Its [privacy policy](https://static.register.me.sony.com/html/privacy/na/en.html)
also covers requested content/services and technical support. This is more than
a display-name inference, but does not establish optional-only package
components, callers, disable effects or a full recovery contract.

Pinned [VH2:187](https://github.com/Gathin23/cleanyourtv/blob/8672e68e8a24c1258e4662cd11daa4ed13795dad/examples/sony-bravia-4k-vh2/debloat.txt#L187)
calls it a Freeplay tile. The [header:18–22](https://github.com/Gathin23/cleanyourtv/blob/8672e68e8a24c1258e4662cd11daa4ed13795dad/examples/sony-bravia-4k-vh2/debloat.txt#L18-L22)
notes factory-disabled entries retained for enabled units and warns a restore
without a saved record enables them. [UR3:24–26](https://github.com/Gathin23/cleanyourtv/blob/8672e68e8a24c1258e4662cd11daa4ed13795dad/examples/sony-bravia-4k-ur3/debloat.txt#L24-L26)
says the package is absent on the Taiwan KD-55X8000H Android 10 build, while
[KD-55XF7596:20](https://github.com/Gathin23/cleanyourtv/blob/8672e68e8a24c1258e4662cd11daa4ed13795dad/examples/sony-kd-55xf7596/debloat.txt#L20)
says it was already disabled. These observations cannot certify dependencies,
registration/content recovery or applicability across Sony firmware. Hold.

## Anoki ACR opt-in: hold

`tv.anoki.acr.anokiacroptin`: 25 active, 0 commented, 1 note profile.
Anoki's [privacy policy](https://anoki.ai/privacy-terms/en/privacy-policy) and
[US privacy notice](https://anoki.ai/privacy-terms/en/us-states-privacy)
document ACR and a TV settings opt-out. They distinguish viewing-information
consent from Live TVx/Stream TVx advertising choices. Neither identifies this
exact package's components, callers or disable/recovery behavior.

Pinned [JVC LT-43KM4584:23](https://github.com/Gathin23/cleanyourtv/blob/8672e68e8a24c1258e4662cd11daa4ed13795dad/examples/jvc-lt-43km4584/debloat.txt#L23)
explicitly describes consent UI whose disable does not stop native ACR. Its
Android TV 14 UKN7.260716.013 header limits results to initial basic checks;
longer-term/full feature coverage was not established. In contrast,
[Philips R8G:27,45](https://github.com/Gathin23/cleanyourtv/blob/8672e68e8a24c1258e4662cd11daa4ed13795dad/examples/philips-r8g-google-tv/debloat.txt#L27-L45)
describes content fingerprinting on Google TV 14 UKRE.260524.058. Do not infer
that disabling consent UI stops collection or withdraws consent. Exact service
separation, consent persistence, recovery and enforceable firmware scope remain
unresolved. Hold.

## Review scope and validation

Implementation research and exactly one inherited-model read-only reviewer
independently checked both exact identities, primary sources, original pinned
observations, purpose, dependencies, disable/removal consequences, recovery and
applicability. Both agree HOLD until 2026-12-29 or material new evidence.

Only the research ledger and this note change. Existing app lists, accepted
entries, safety/planner authorities, demo fixtures, source pins, MIT notices and
proprietary license are unchanged. No UI behavior changes; screenshots, video
and gallery regeneration are inapplicable. No native builds, hardware control,
packaging, phone selection, billing, deployment or release.

Queue tests (4), source tests (15), provenance check (427 profiles), preservation
of prior decisions and diff checks passed. After these holds, 1,585 active
candidates remain queued, 63 identities held and 88 curated. Hosted substantive
CI is required before merge. Next batch starts with `com.tcl.exhibit`;
skip unchanged holds until due or new evidence.
