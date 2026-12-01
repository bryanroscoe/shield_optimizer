# Optimize catalog review — 2026-12-01

Assessed two previously unreviewed exact IDs from pinned CleanYourTV commit
`8672e68e8a24c1258e4662cd11daa4ed13795dad`: accepted 0, held 2.
Frequency prioritizes investigation; it is not removal-safety evidence.

## Sony demo system support: hold

`com.sony.dtv.demosystemsupport`: 22 active, 0 commented, 0 note profiles.
The pinned [VH2 list:175–178](https://github.com/Gathin23/cleanyourtv/blob/8672e68e8a24c1258e4662cd11daa4ed13795dad/examples/sony-bravia-4k-vh2/debloat.txt#L175-L178)
groups it with demo/shop packages. That profile spans EU, North American and
Asia-Pacific units with Android 12 build STT2.230505.001.S136; observations and
recovery instructions for a whole list do not prove this package is isolated.
[Sony's official guidance](https://www.sony.com/electronics/support/articles/00050389)
documents switching Demo mode and Picture reset mode off through Retail mode
settings, with menu differences by Android version. It does not identify this
package's components or callers, or guarantee package disabling/uninstallation
has the same effect. Exact dependencies, removal consequences, recovery and
enforceable model/firmware scope remain unresolved. Hold.

## Sony IDD agent: hold

`com.sonyericsson.idd.agent`: 21 active, 0 commented, 1 note profiles.
Pinned [VH2:169–172](https://github.com/Gathin23/cleanyourtv/blob/8672e68e8a24c1258e4662cd11daa4ed13795dad/examples/sony-bravia-4k-vh2/debloat.txt#L169-L172)
groups it with telemetry; [X9000H CN:32–33](https://github.com/Gathin23/cleanyourtv/blob/8672e68e8a24c1258e4662cd11daa4ed13795dad/examples/sony-x9000h-cn/debloat.txt#L32-L33)
reports that native IDD daemons continue after package disable on China Android
12 firmware. Package state alone therefore cannot establish telemetry cessation.

Sony's [professional-display privacy documentation](https://pro-bravia.sony.net/setup/device-settings/classic/)
describes Google usage/diagnostic sharing, not this exact Sony TV implementation.
Neither a phone usage-reporting description nor a TV settings switch proves
isolated package functionality, dependency safety or recovery.

Material evidence after the pin: [firsthand upstream issue #3608](https://github.com/Gathin23/cleanyourtv/issues/3608)
reports that disabling this package alone breaks USB Ethernet on
BRAVIA_VH2_M_PA Android 12 STT2.230505.001.S136 682241, with re-enabling reported
to restore connectivity. This is a single-unit reporter observation, not vendor
confirmation or our hardware test. It conflicts with treating all active disables
as safety evidence. Exact callers, firmware scope and complete recovery remain
unverified; current loader scope cannot enforce such a firmware exclusion. Hold.

## Review scope and validation

Implementation research and exactly one inherited-model read-only reviewer
independently assessed both exact IDs, primary vendor documentation, all pinned
occurrences and surrounding observations, dependencies, removal consequences,
recovery limits and applicability. Both agree HOLD through 2026-12-31 or material
new evidence. The same reviewer checks the final diff; no extra reviewers.

Only this note and the research ledger change. Accepted app entries, source
snapshot/pins, MIT notices, proprietary license and safety/planner authorities
remain unchanged. No new actionable entries or UI/fixture changes: galleries,
screenshots and videos do not apply. No native build, hardware control, phone
selection, billing, deployment or release.

Queue tests (4), source tests (15), provenance check (427 profiles), prior-ledger
preservation and diff checks are the affected local validation. Hosted
substantive CI is required before merge. After these holds, 1,581 active
candidates remain queued, 67 identities held and 88 curated. Next batch begins
with `com.sony.dtv.b2b.vendorprotocol`; skip unchanged holds until due/new evidence.
