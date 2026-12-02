// More › Report a bug. The report itself is built and redacted in Rust
// (`prepare_bug_report`, `redact_bug_note`, `send_bug_report`); this only gathers what the
// frontend alone knows, the recent connection steps, and builds the GitHub
// fallback link.

import { getFrontendLog } from "./log";

export const BUG_NOTE_MAX = 4000;
/// The counter appears this close to the limit.
export const BUG_NOTE_WARN = BUG_NOTE_MAX - 400;

export interface ConnectionStep {
  command: string;
  ok: boolean;
}

/// The summary Send uploads, built once by `prepare_bug_report`. Send
/// names it by `id`; the text itself never goes back to Rust.
export interface BugReportSummary {
  id: number;
  text: string;
  bytes: number;
}

export interface BugReportPreview {
  /// The description as it will be sent, after redaction. Null when empty.
  note: string | null;
  text: string;
}

export interface BugReportResult {
  support_id: string;
  bytes: number;
  report_id: number | null;
}

/// The same steps the public report lists. Rust drops anything else.
const CONNECTION_COMMANDS = new Set(["wireless_discover", "wireless_pair", "wireless_connect", "wireless_status"]);

/// The last eight connection steps: the command and whether it worked,
/// never its arguments or message.
export function connectionSteps(): ConnectionStep[] {
  return getFrontendLog()
    .filter((entry) => CONNECTION_COMMANDS.has(entry.command))
    .slice(-8)
    .map((entry) => ({ command: entry.command, ok: entry.ok }));
}

/// The text Send uploads, as the preview shows it.
export function previewText(preview: BugReportPreview): string {
  const note = preview.note ? `### Description\n\n${preview.note}\n\n` : "";
  return `${note}${preview.text}`;
}

const ISSUE_BASE =
  "https://github.com/bryanroscoe/shield_optimizer/issues/new" +
  `?template=bug_report.yml&title=${encodeURIComponent("Bug: ")}`;
/// Well under the ~8 KB GitHub accepts in a URL.
const PREFILL_LIMIT = 6000;

/// The GitHub bug form with the description in "What happened" and the
/// public report in "Diagnostics", dropping whatever doesn't fit. The form
/// still has to be submitted by the user.
export function bugIssueUrl(note: string, diagnostics: string): string {
  const what = note.trim() ? `&what-happened=${encodeURIComponent(note.trim())}` : "";
  const diag = diagnostics.trim() ? `&diagnostics=${encodeURIComponent(diagnostics)}` : "";
  for (const url of [`${ISSUE_BASE}${what}${diag}`, `${ISSUE_BASE}${what}`, `${ISSUE_BASE}${diag}`]) {
    if (url.length <= PREFILL_LIMIT) return url;
  }
  return ISSUE_BASE;
}

/// The owner-approved public support and privacy contact (DATA-INVENTORY.md),
/// the same address the privacy policy and tester guide give.
export const SUPPORT_EMAIL = "bryanroscoe+atv@gmail.com";
/// Android hands any length to the mail app, but long mailto links get cut
/// or refused by some of them. Kept near GitHub's prefill size.
const MAILTO_LIMIT = 7000;
const EMAIL_SUBJECT = "ATV Optimizer (Android) bug report";
const SHORTENED = "\n\n[Report shortened to fit in an email link.]";

/// Each code point percent-encoded. A lone surrogate, which encodeURIComponent
/// refuses, becomes U+FFFD.
function encodedPieces(text: string): string[] {
  const pieces: string[] = [];
  for (const ch of text) {
    try {
      pieces.push(encodeURIComponent(ch));
    } catch {
      pieces.push("%EF%BF%BD");
    }
  }
  return pieces;
}

/// The longest start of `text` whose encoding fits `budget`, cut at the end
/// of a line when one is in the last fifth of it.
function encodedPrefix(text: string, budget: number): string {
  if (budget <= 0) return "";
  const pieces = encodedPieces(text);
  let used = 0;
  let count = 0;
  let lastBreak = -1;
  for (; count < pieces.length; count++) {
    if (used + pieces[count].length > budget) break;
    used += pieces[count].length;
    if (pieces[count] === "%0A") lastBreak = count;
  }
  if (count < pieces.length && lastBreak > count * 0.8) count = lastBreak;
  return pieces.slice(0, count).join("");
}

export interface BugEmail {
  url: string;
  /// True when part of the report (or the description) didn't fit.
  shortened: boolean;
}

/// A mailto link to the support address with the description and the private
/// report in the body. Whatever doesn't fit is cut, and the body says so;
/// the sheet then offers the full text (`bugEmailText`) behind a Copy button.
export function bugEmailUrl(note: string, report: string): BugEmail {
  const head = `mailto:${SUPPORT_EMAIL}?subject=${encodeURIComponent(EMAIL_SUBJECT)}&body=`;
  const description = note.trim() ? `${note.trim()}\n\n` : "";
  const full = encodedPieces(`${description}${report.trim()}\n`).join("");
  if (head.length + full.length <= MAILTO_LIMIT) return { url: head + full, shortened: false };

  const marker = encodedPieces(SHORTENED).join("");
  const budget = MAILTO_LIMIT - head.length - marker.length;
  const descriptionPart = encodedPrefix(description, budget);
  const reportPart = encodedPrefix(report.trim(), budget - descriptionPart.length);
  return { url: head + descriptionPart + reportPart + marker, shortened: true };
}

/// The plain text the email carries, for "Copy full report" when the link is
/// cut or no mail app opens.
export function bugEmailText(note: string, report: string): string {
  const description = note.trim() ? `${note.trim()}\n\n` : "";
  return `${description}${report.trim()}\n`;
}
