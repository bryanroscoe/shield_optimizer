---
name: ui-copy
description: Rules for user-visible text in ATV Optimizer. Use when adding, changing or reviewing any text a user reads in either app (labels, helper text, dialogs, toasts, errors, tooltips, aria-labels), the Play listing or What's new, the README or the changelog. Covers what to cut, what never to cut, where explanations go, the glossary, error shape and the AI tells seen in this repo. `npm run copy:lint` in v2 checks the parts a machine can judge.
---

# UI copy

The standard: direct, short declarative sentences. UI text names the thing or the action in
a few words. Cut every line the reader doesn't need.

## 1. Should the line exist?

Ask in order, and stop at the first yes:

1. Does the label, button or badge already say it? Delete the line.
2. Is it a subtitle that restates its heading ("Updated to v2.6.1" / "Here's what changed.")? Delete.
3. Does it explain how the screen works or where things live ("this screen tells you when…")? Delete, or move it behind help.
4. Is it a status note ("New:", "This is experimental", "not built yet")? Delete. A badge (`Beta`, `Experimental`) already says it.
5. Is it an explanation the reader needs only sometimes? Move it behind help (section 3).

Prefer deleting to rewriting. A rewrite that keeps every clause is not a fix.

## 2. Never cut

- **Consequences before a destructive action**: what is lost, whether it can be undone, what
  Restore can't bring back. They stay in the confirmation or next to the button.
- **Privacy and sharing disclosures**: what a report, upload or share contains and who gets it.
- **Honest uncertainty**: "Unknown" is not "Safe". An app that matches no rule is Unknown. An
  unverified TV stays unverified; a device that can't be queried claims nothing. Never turn
  "can't confirm" into "isn't", or "may" into "will".
- **Billing terms**: price, one-time purchase, what Pro unlocks, what stays free.

Changing these needs the exact meaning preserved. If the meaning would move, leave it and ask Bryan.

## 3. Where explanations go

| App | On demand | Before an action | Short hint on a badge or icon |
|---|---|---|---|
| Desktop (`v2/src`) | `HelpTip` (label plus `?` popover), `HelpDetails` (disclosure) | `confirmAction()` in `src/lib/confirm.ts`, `ApprovalDialog`, `RunPlanDialog` | `use:tip` (`src/lib/tip.ts`) or `data-tip` |
| Android (`v2/mobile/src`) | `HelpSheet` (`?` link to a bottom sheet) | `ConfirmDialog` | `title` / `aria-label` |
| Both | `RemovalHelp`, `AppColumnHelp` (desktop), `BrandSetupHelp` / `BrandSetupGuide` | | |

Help works by click, tap and keyboard. Hover-only text isn't help.

## 4. Glossary

One word per thing, the same in both apps.

| Use | Not | Notes |
|---|---|---|
| TV | device (on the phone) | Desktop says "device" only for something that may not be a TV (a phone, an unknown USB device). |
| Home app | home app, default launcher | The app the Home button opens. "launcher" is any app built to be one; "stock launcher" is the TV's own. "home screen" (lowercase) is the screen itself. |
| Play Store | Google Play Store | Where apps come back from. "Google Play" means billing and the listing only. |
| Re-enable | reenable, enable again, turn back on | |
| Remove | — | Covers both Disable and Uninstall. Name the exact one when it matters. |
| Snapshot | backup (for a setup) | A saved list of disabled apps and settings. A **backup** is an APK copy. |
| Emergency recovery | Panic recovery | Feature name: capital E, lowercase r. |
| Safe to remove, Caution, High risk, Protected, Unknown | Safe, Risky, Unreviewed | The safety labels, verbatim (`src/lib/safety.ts`, `mobile/src/lib/safety.ts`). |
| Network debugging, Wireless debugging, Developer options | Network Debugging, ADB debugging | Android's own names, sentence case. Network debugging is Shield and older TVs; Wireless debugging is Android 11+ with a pairing code. |
| Allow | approve, authorize, accept | The TV's "Allow debugging?" prompt. |
| Couldn't … | Could not, Failed to, Unable to | "can't" is for what is impossible, not for what failed. |
| anytime | at any time, any time | |
| Wi-Fi, email, OK | WiFi, e-mail, Okay | |
| click (desktop), tap (phone) | | |
| the app, ATV Optimizer | we, our, us | The app doesn't speak as "we". |
| Support ID | support code, user ID | |
| Pro, free disable | premium, trial | |

Straight quotes and apostrophes (`"`, `'`), never curly. `…` for work in progress ("Scanning…").

## 5. Errors

What happened, then what to do, in two short sentences. Put the raw text behind Details
(`ErrorNotice` in both apps does this; codes and sentences live in `v2/shared/errors.ts`).

- Good: "The pairing code didn't match. Open the pairing screen on the TV again for a fresh code."
- Bad: "Failed to pair — error: wrong PIN." (no next step, "Failed to", em dash)
- A detail after the sentence goes after a colon: "Couldn't read RAM use at 14:02: timeout".

## 6. AI tells seen in this repo

These were common here before the first copy pass. The lint flags them.

- **Em dash joining two clauses**: "No matches — export from the app first". Use a period, colon or comma.
- **Reassurance tails**: "You can re-enable it from the list above at any time." Say the action: "Re-enable it from the list above anytime."
- **"We"/"our" voice**: "Our safety verdict", "Names we can't tie to an installed app". Name the app or state the fact.
- **Status notes**: "New: code pairing.", "This is experimental (Beta): …" next to an Experimental badge.
- **Narrating the UI**: "this screen tells you when Android refuses one".
- **Subtitles that restate the heading**: "Updated to v2.6.1" over "Here's what changed."
- **"Make sure", "Note:", "Tip:" lead-ins**: say the instruction ("Check that the TV is on.").
- **Jargon of the implementation**: "Every change verifies live readback" → "Each change is read back from the TV".
- **Feature lists with every item**: "Control navigation, media playback, volume, app launch links, wake/power, and text entry … using Android TV Remote v2 without enabling Developer options" under a subtitle that already says "No Developer options needed".
- Never: exclamation marks, "simply", "just", "please", "successfully", "easily".

## 7. Before and after (from this repo)

| Before | After | Why |
|---|---|---|
| Updated to v2.6.1 / Here's what changed. | Updated to v2.6.1 | Subtitle restated the heading |
| New: code pairing. If it fails, turn on Network debugging … | If code pairing fails, turn on Network debugging … | Status note |
| Tip: save a snapshot first (Snapshot tab) to record today's setup. | Save a snapshot first (Snapshot tab) to record today's setup. | Lead-in |
| No matches — export from the app first, then search again. | No matches. Export from the app first, then search again. | Em dash joining clauses |
| This APK comes from outside the Play Store — install it only if you trust the source. | This APK comes from outside the Play Store. Install it only if you trust the source. | Em dash; the warning keeps its meaning |
| You can re-enable the stock launcher from this list at any time. | Re-enable the stock launcher from this list anytime. | Reassurance tail, glossary |
| Our suggestion: Disable | Suggestion: Disable | "We" voice |
| We can't confirm this is on the Play Store. | ATV Optimizer can't confirm this is on the Play Store. | "We" voice; the uncertainty stays |
| We haven't verified this TV model yet. | This TV model isn't verified yet. | "We" voice |
| Fire TV doesn't have the Google Play Store. | Fire TV has no Play Store. | Glossary |
| Could not open the source. | Couldn't open the source. | Glossary |
| Your Shield remote will beep so you can find it. Make sure the TV is on. | Your Shield remote will beep. The TV needs to be on. | "Make sure", restated the title "Ring the remote?" |
| Each note is the list author's, not reviewed by us. | Each note is the list author's, not reviewed by ATV Optimizer. | "We" voice |
| Connected, but this device reported it isn't an Android TV, so it doesn't open by default. Use Open anyway if you still want to try the tools. | Connected, but this device reported it isn't an Android TV, so it doesn't open by default. | The Open anyway button is right there |

## 8. Check

```
cd v2 && npm run copy:lint              # new findings fail; fixed ones must leave the baseline
cd v2 && npm run copy:lint -- --prune   # after fixing a baselined line
cd v2 && npm run copy:baseline          # rewrite the baseline from the code, after a rebase
cd v2 && npm run copy:lint -- --dump    # every extracted string, for an inventory
```

The baseline (`v2/scripts/copy-lint-baseline.json`) only shrinks. Fix new copy instead of
baselining it. `copy:baseline` is for rebasing over another branch's copy changes, and any
growth it writes shows up in the diff for review.

The lint judges only what a machine can: banned words and phrases, the glossary, em dashes,
helper text over 140 characters outside help, a description that restates its label, and the
voice. Everything else in this file is on you. Tests and e2e scenarios that select by text
change only where the text they name changed; never loosen an assertion to fit new copy.
Also update demo fixtures (`src/lib/demo-mock.ts`, `mobile/src/lib/demo-mock.ts`), docs that
quote the string, and the screenshot galleries when a captured screen changes.
