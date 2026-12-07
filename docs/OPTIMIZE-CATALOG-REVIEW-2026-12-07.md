# Optimize catalog review — 2026-12-07

Two previously unreviewed exact IDs assessed: accepted 0, held 2.
Source pin: `4f3576552871be4485e3e093220687adbc576028`.
T3-managed branch starts at remote main `70da8e17b057f3e62e6655882bcec4a8d09b9373`,
verified over HTTPS after SSH timed out. No competing catalog PR, active catalog
thread/child or process was found; the durable manifest records sole ownership.
Free space: 31 GiB; existing checkout: 43 MiB. No native or dependency growth.

## Homwee Help and Store: hold

All 23 profiles containing each ID use active disable lines, with zero commented
or prose occurrences of these exact IDs. Original neighboring comments and
model/OS context were read. The ledger preserves all occurrence URLs and profile
context. Frequency and owner choices prioritize research, never establish safety.

- `com.homwee.help`: the pinned
  [RCA list](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/rca-ai-pont/debloat.txt#L88-L93)
  calls it an e-manual; ENGY and Impex also describe an e-manual. This suggests
  loss of on-TV help, but does not establish the complete component/caller map,
  Settings integration, disable/uninstall effects or restoration limits.
- `com.homwee.store`: the pinned
  [KUNFT list](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/kunft-k8415h40f/debloat.txt#L40-L53)
  reports a vendor store declaring a retail-demo receiver and service; the
  [BPL list](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/bpl-32h-e5341/debloat.txt#L49-L52)
  also describes store and retail-demo behavior, separate from Play Store.
  These observations do not establish the full installer/updater/demo contract
  or recovery after disabling or uninstalling it.

[BenQ's E55-750 specifications](https://www.benq.com/zh-tw/tv/4k-qled/e55-750/spec.html)
identify Google TV and Google Play Store. They do not map these Homwee IDs or
establish that either vendor package is optional. Exact-ID and vendor searches
found source/derivative lists but no primary implementation/removal contract.
Search failure is not proof no such evidence exists. The independent reviewer
also checked [CHiQ's app guide](https://www.chiq.com.au/blogs/tv/how-to-add-apps-to-chiq-tv-smart-features-guide)
and [TV FAQ](https://www.chiq.com.au/pages/faq-tv); generic app installation
and recovery guidance does not resolve these IDs. Factory reset erases data and
is not a package-specific recovery guarantee.

Observed contexts include Android 11 and 14 across Changhong-derived brands.
KUNFT reports same-day reboot checks without multi-day soak; BPL reports three
reboots and an empty crash buffer. These whole-list disable observations do not
establish uninstall or full recovery behavior. Reboot reports and similar
hardware names cannot certify all firmware. The
KUNFT list keeps vendor updaters, while DEXP context retains `com.homwee.upgrade`
for RuStore installation. Those distinct IDs are not aliases or proof of Store's
independence. No generic re-enable/undo instruction proves complete recovery.
Both IDs remain held pending exact primary components/callers, dependency,
removal/recovery and enforceable-scope evidence. Reconsider 2027-01-06 or earlier
on material new evidence; the date does not authorize acceptance.

## Review and validation scope

The implementation agent and exactly one inherited-provider/model read-only
reviewer independently researched these same two IDs, original observations,
purpose, dependencies, consequences, recovery and applicability. Both agree HOLD.
Unchanged prior accepts and holds were not re-reviewed. Old-pin holds resurfaced
in the raw queue remain untouched.

Only research bookkeeping changes. App lists, loader/planner/safety, demos,
fixtures, UI, imported snapshot, source notices and licenses are unchanged.
Screenshots, galleries and video are inapplicable; no actionable coverage changed.
No native packaging, hardware, release or deployment claims.

Local checks: queue tests, source tests, provenance, prior-ledger preservation
and diff whitespace. Hosted substantive CI is required before merge.
Raw pending candidates: 1,835 → 1,833. Next useful previously unreviewed gap:
`com.sony.dtv.imanual`; due older holds remain separately eligible. This is a
bounded research batch, not a claim that the remaining catalog is reviewed.
