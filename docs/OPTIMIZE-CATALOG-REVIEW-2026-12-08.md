# Optimize catalog review — 2026-12-08

Two previously unreviewed exact IDs assessed: accepted 0, held 2.
Source pin: `4f3576552871be4485e3e093220687adbc576028`.
Remote main and this T3-managed checkout started at
`4038f7b0835aa35bdfaa3b25af47fc78e937eda2` (verified over HTTPS).
No open catalog PR, competing active project thread/child or catalog process was
found. Durable manifest records ownership. Free space 39 GiB; checkout 43 MiB.
No native compilation or dependency installation.

## Held exact identities

- `com.sony.dtv.imanual`: 22 active-disable profiles and one commented profile.
  The pinned [BRAVIA GB list](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/sony-bravia-4k-gb/debloat.txt#L94-L96)
  calls it i-Manual. The [KD-55X80J list](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/sony-kd-55x80j/debloat.txt#L97)
  leaves it commented; that China Android 12 context differs from older Android
  7–9 Sony lists. [Sony's support article](https://www.sony.com/electronics/support/articles/00175354)
  uses Help Guide to reach Settings when HOME fails. It does not map that path
  to this exact package on each firmware. The independent reviewer also checked
  [Sony's i-Manual documentation](https://www.sony.com/articleimage/servlet/servlet.FileDownload?file=0155F000007ILOyQAO)
  and [Help Guide navigation](https://helpguide.sony.net/tv/gusltnr1/v1/en-us/01-07-02.html).
  These establish user-facing help functionality, not exact components/callers,
  Settings/HELP dependencies or full disable/uninstall and recovery behavior.
  Losing help is a plausible consequence; losing a recovery route remains an
  unresolved concern rather than a proven effect of this ID on all TVs.
- `com.tcl.copydatatotv`: 22 active-disable, 2 commented and 6 note profiles.
  The [55C815 list](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-55c815/debloat.txt#L64)
  describes a phone-data setup helper; [40S5400A](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-40s5400a/debloat.txt#L224-L225)
  leaves migration as a Vietnam-only optional choice; Hitachi CDH-LE32SMART21
  leaves the data-copy hook commented. The 32S5400A report says already off,
  which is weaker than an isolated disable test. UnionTV reports boot behavior
  and whole-list checks of remote/HDMI/Settings; BeyondTV2 Android 11 includes
  it in kept system plumbing. These differing model/firmware observations are
  retained, not averaged as safety votes. [TCL's Google TV setup guide](https://support.tcl.com/en_US/us-googletv-setup-configuration/set-up-your-tcl-google-tv-device-remote)
  and [Android TV setup guide](https://support.tcl.com/us-androidtv-setup-configuration/614297)
  describe phone-assisted setup, but neither maps this package or establishes
  its setup/account/network contracts. The reviewer's [TCL USB-clone product page](https://www.tcl.com/asia/en/business/tvs/g50k)
  does not identify this package and is not evidence that it implements cloning.
  Complete consequences, recovery and enforceable applicability remain unknown.

The ledger preserves every pinned occurrence and model/OS context. Exact-ID
primary searches did not find implementation evidence; search absence does not
prove absence. Neither a package name nor whole-list reboot reports justify an
action. Generic re-enable requires the package to remain installed and control
to remain accessible; it does not demonstrate complete recovery. Reconsider
2027-01-07 or earlier on material new exact-package evidence. That date is not
acceptance permission. No firmware compatibility certification is claimed.

## Review and validation scope

The implementation agent and exactly one inherited-provider/model read-only
reviewer independently researched these same identities, original observations,
purposes, dependencies, consequences, recovery limits and applicability. Both
agree HOLD. Prior accepted entries and unchanged held decisions were not
re-reviewed, including old-pin holds resurfaced by the source refresh.

Only research bookkeeping changes. No action lists, safety/planner/loader,
fixtures, demos or UI changed, so screenshots, videos and gallery regeneration
are inapplicable. Imported data remains unreviewed/non-actionable; notices and
licenses are untouched. No native packaging, device, release or deployment work.

Validation: queue unit tests, CleanYourTV source tests, pinned provenance check,
prior-ledger preservation and diff whitespace. Substantive hosted CI must pass
before merge. Raw pending queue: 1,833 → 1,831. Next useful unreviewed IDs include
`com.android.cts.ctsshim` and `com.android.backupconfirm`; skip unchanged old holds
until due or new evidence. This bounded batch adds no actionable coverage.
