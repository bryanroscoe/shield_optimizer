<script lang="ts">
  import { untrack } from "svelte";
  import HelpSheet from "./HelpSheet.svelte";
  import LogView from "./LogView.svelte";
  import { modal } from "../lib/modal";
  // Report a bug, the app's one bug-report path, with three ways out:
  // - Send uploads the description and a short summary to the developer.
  //   Rust builds the summary once (it reads the TV) and keeps it; the
  //   preview redacts the description against it as it is typed and Send
  //   uploads that same summary by id, so what it shows is what goes.
  // - Email opens a draft to the support address with the full private
  //   report. Nothing leaves until the person sends it from their mail app.
  // - GitHub opens the public issue form with the allowlisted public report.
  import { api } from "../lib/api";
  import { session } from "../lib/session.svelte";
  import { formatSupportId, type TelemetrySettings } from "../../../shared/telemetry";
  import {
    BUG_NOTE_MAX,
    BUG_NOTE_WARN,
    SUPPORT_EMAIL,
    bugEmailText,
    bugEmailUrl,
    bugIssueUrl,
    connectionSteps,
    previewText,
    type BugReportSummary,
  } from "../lib/bug-report";
  import { publicConnectionHistory } from "../lib/log";

  let { onClose }: { onClose: () => void } = $props();

  let note = $state("");
  let telemetry = $state<TelemetrySettings | null>(null);
  /// Unknown until the backend answers; Send waits for it rather than
  /// offering an upload this build may not have.
  const canSend = $derived(telemetry?.available === true);
  let sending = $state(false);
  let sent = $state<{ reportId: number | null; shortId: string } | null>(null);
  let error = $state("");
  let message = $state("");

  let previewOpen = $state(false);
  /// Built once per report, when the preview first opens or on Send.
  let summary = $state<BugReportSummary | null>(null);
  let summaryLoad: Promise<BugReportSummary> | null = null;
  /// The description as Send would upload it; undefined until redacted.
  let previewNote = $state<string | null | undefined>(undefined);
  const preview = $derived(
    summary && previewNote !== undefined ? { note: previewNote, text: summary.text } : null,
  );
  let previewError = $state("");
  let previewRequest = 0;
  let previewTimer: ReturnType<typeof setTimeout> | undefined;
  const noteNearLimit = $derived(note.length > BUG_NOTE_WARN);

  const serial = () => (session.isConnected ? session.serial : null);

  $effect(() => {
    void api.telemetrySettings().then(
      (settings) => (telemetry = settings),
      () => (telemetry = null),
    );
    return () => clearTimeout(previewTimer);
  });

  // A summary describes the TV it was built for. A switch, reconnect or lost
  // link drops it, and a build still in flight for the old TV is discarded,
  // so Send never uploads a summary of a TV that is no longer the one shown.
  const connectionKey = () => `${session.serial}:${session.generation}:${session.isConnected}`;
  let summaryFor = connectionKey();
  $effect(() => {
    const key = connectionKey();
    if (key === summaryFor) return;
    summaryFor = key;
    untrack(() => {
      summary = null;
      summaryLoad = null;
      previewNote = undefined;
      previewRequest++;
      if (previewOpen) void loadPreview();
    });
  });

  function ensureSummary(): Promise<BugReportSummary> {
    if (summary) return Promise.resolve(summary);
    if (summaryLoad) return summaryLoad;
    const builtFor = summaryFor;
    const load = api.prepareBugReport(serial(), connectionSteps()).then(
      (result) => {
        if (builtFor !== summaryFor) throw new Error("The TV changed while the report was being built. Try again.");
        return (summary = result);
      },
      (e) => {
        if (summaryLoad === load) summaryLoad = null;
        throw e;
      },
    );
    summaryLoad = load;
    return load;
  }

  async function loadPreview() {
    const request = ++previewRequest;
    previewError = "";
    try {
      const prepared = await ensureSummary();
      const redacted = await api.redactBugNote(prepared.id, note);
      if (request === previewRequest) previewNote = redacted;
    } catch (e) {
      if (request === previewRequest) {
        previewNote = undefined;
        previewError = String(e);
      }
    }
  }

  function togglePreview() {
    previewOpen = !previewOpen;
    if (previewOpen) void loadPreview();
  }

  // An open preview follows the description as it is typed: only the
  // description is redacted again, the summary stays as built.
  function onInput() {
    sent = null;
    if (!previewOpen) return;
    clearTimeout(previewTimer);
    previewTimer = setTimeout(() => void loadPreview(), 350);
  }

  async function send() {
    if (sending || !note.trim() || !canSend) return;
    sending = true;
    error = "";
    message = "";
    sent = null;
    try {
      const prepared = await ensureSummary();
      const result = await api.sendBugReport(prepared.id, note);
      sent = { reportId: result.report_id ?? null, shortId: formatSupportId(result.support_id) };
      note = "";
      previewOpen = false;
      previewRequest++;
      previewNote = undefined;
      summary = null;
      summaryLoad = null;
    } catch (e) {
      // Rust no longer holds that summary: the next Send or preview builds a new one.
      if (/the report changed/.test(String(e))) {
        summary = null;
        summaryLoad = null;
        previewNote = undefined;
        if (previewOpen) void loadPreview();
      }
      error = String(e).replace(/^.*Error:\s*/, "");
    } finally {
      sending = false;
    }
  }

  async function copyId(id: string) {
    try {
      await navigator.clipboard.writeText(id);
      message = "Support ID copied.";
    } catch {
      message = `Couldn't copy. Your Support ID is ${id}.`;
    }
  }

  async function copyText(text: string): Promise<boolean> {
    try {
      await navigator.clipboard.writeText(text);
      return true;
    } catch {
      return false;
    }
  }

  /// A draft to the support address with the description and the private
  /// report. Nothing goes on the clipboard by itself: when the link had to be
  /// cut or no mail app opened, "Copy full report" offers the whole text.
  let emailing = $state(false);
  let emailFullText = $state<string | null>(null);
  async function openEmail() {
    if (emailing) return;
    emailing = true;
    error = "";
    message = "";
    emailFullText = null;
    let report: string;
    try {
      report = await api.collectDiagnostics(serial(), false);
    } catch (e) {
      report = `(The app couldn't build its report: ${String(e)})`;
    }
    const { url, shortened } = bugEmailUrl(note, report);
    const text = bugEmailText(note, report);
    try {
      await api.openUrl(url);
      if (shortened) emailFullText = text;
      message = shortened
        ? "Your mail app opened with a shortened report. To include all of it, copy the full report and paste it into the email."
        : "Your mail app opened. Review the email there, then send it.";
    } catch {
      emailFullText = text;
      error = `No mail app opened. Copy the full report and email it to ${SUPPORT_EMAIL}.`;
    } finally {
      emailing = false;
    }
  }

  async function copyEmailText() {
    if (!emailFullText) return;
    message = "";
    if (await copyText(emailFullText)) {
      error = "";
      message = "Full report copied. It's private: paste it only into your email to the developer.";
    } else {
      error = "Couldn't copy the report. Try again.";
    }
  }

  /// The public form, with the description and the allowlisted public
  /// report filled in. The user still has to submit it.
  async function openGitHub() {
    error = "";
    message = "";
    let diagnostics = "";
    try {
      diagnostics = await api.collectDiagnostics(serial(), true);
      const history = publicConnectionHistory();
      if (history) diagnostics += `\n### Recent connection actions\n\n${history}\n`;
    } catch {
      // The form still opens; the description is the important part.
    }
    try {
      await api.openUrl(bugIssueUrl(note, diagnostics));
      message = "The GitHub form opened. Review it there, then submit it yourself.";
    } catch {
      error = "Couldn't open your browser. Try again, or visit the project's GitHub Issues page.";
    }
  }
</script>

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="sheet-overlay" use:modal={{ onClose }} onclick={onClose}>
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <div
    class="sheet"
    role="dialog"
    aria-modal="true"
    aria-labelledby="bug-report-title"
    tabindex="-1"
    onclick={(e) => e.stopPropagation()}
  >
    <div class="sheet-head">
      <h3 id="bug-report-title">Report a bug</h3>
      <button class="close" onclick={onClose} aria-label="Close"><span class="msr">close</span></button>
    </div>

    <label class="field">
      <span>What went wrong?</span>
      <textarea
        rows="5"
        maxlength={BUG_NOTE_MAX}
        bind:value={note}
        oninput={onInput}
        placeholder="What you did, what you expected, and what happened instead"
        autocomplete="off"
      ></textarea>
    </label>
    <!-- Always rendered, so the first count near the limit is announced. -->
    <p class="count" class:idle={!noteNearLimit} aria-live="polite">
      {#if noteNearLimit}{note.length.toLocaleString()} / {BUG_NOTE_MAX.toLocaleString()} characters{/if}
    </p>

    <div class="routes-head">
      <span class="routes-label">Where it goes</span>
      <HelpSheet title="What each option shares">
        <p>
          <strong>Send</strong>: your description, the app version, this phone's model and Android
          version, your Support ID, and whether automatic reports are on. For the connected TV: its
          make, model, Android version, and the outcome of recent connection steps. No app list,
          TV names, addresses, or serial numbers; addresses and serial numbers in your description
          are removed too. Reports are kept for 30 days and sent even if automatic reports are off.
        </p>
        <p>
          <strong>Email</strong>: a draft in your mail app with your description and the full
          private report: app and phone details, your Support ID, the connected TV's address,
          serial number, properties and Home apps, and the end of this app's debug log, which can
          name your TVs. You can edit it before sending.
        </p>
        <p>
          <strong>GitHub</strong>: a public issue form with your description, the app version, and
          the outcome of recent connection steps. Anyone can read it once you submit it.
        </p>
      </HelpSheet>
    </div>

    {#if telemetry && !canSend}
      <p class="fine">This build can't send reports to the developer. Use email or GitHub instead.</p>
    {:else}
      <div class="route">
        <div class="route-copy">
          <span class="route-title">Send to the developer</span>
          <span class="fine">Your description and a short summary. No TV names, addresses or serial numbers.</span>
        </div>
        <button class="act-btn primary" disabled={!canSend || sending || !note.trim()} onclick={send}>
          <span class="msr" aria-hidden="true">send</span>{sending ? "Sending…" : "Send"}
        </button>
        <button class="preview-toggle" onclick={togglePreview} aria-expanded={previewOpen}>
          {previewOpen ? "Hide" : "Show"} exactly what's sent
          <span class="msr" class:open={previewOpen}>expand_more</span>
        </button>
        {#if previewOpen}
          {#if previewError}
            <p class="alert" role="alert">{previewError}</p>
          {:else if preview}
            <LogView text={previewText(preview)} label="Report preview" maxHeight="40vh" class="route-preview" />
          {:else}
            <p class="fine">Building the preview…</p>
          {/if}
        {/if}
      </div>
    {/if}

    <div class="route">
      <div class="route-copy">
        <span class="route-title">Email</span>
        <span class="fine">
          Opens a draft to <span class="address">{SUPPORT_EMAIL}</span> with the full private report,
          which can include TV names, addresses and serial numbers.
        </span>
      </div>
      <button class="act-btn" disabled={emailing} onclick={openEmail}>
        <span class="msr" aria-hidden="true">mail</span>{emailing ? "Preparing…" : "Open email"}
      </button>
      {#if emailFullText}
        <button class="act-btn" onclick={copyEmailText}>
          <span class="msr" aria-hidden="true">content_copy</span>Copy full report
        </button>
      {/if}
    </div>

    <div class="route">
      <div class="route-copy">
        <span class="route-title">GitHub issue</span>
        <span class="fine">Public. Opens a prefilled form with the public report for you to submit.</span>
      </div>
      <button class="act-btn" onclick={openGitHub}>
        <span class="msr" aria-hidden="true">open_in_new</span>Open GitHub issue
      </button>
    </div>

    {#if sent}
      <div class="sent" role="status">
        <span class="msr" aria-hidden="true">check_circle</span>
        <span>
          Sent{sent.reportId != null ? ` as report #${sent.reportId}` : ""}. Thank you.
          {#if sent.shortId}Your Support ID is <code class="mono">{sent.shortId}</code>.{/if}
        </span>
        {#if sent.shortId}
          <button class="act-btn small" onclick={() => copyId(sent!.shortId)}>
            <span class="msr">content_copy</span>Copy ID
          </button>
        {/if}
      </div>
    {/if}
    {#if error}
      <p class="alert" role="alert">{error}</p>
    {/if}
    {#if message}
      <p class="message" role="status">{message}</p>
    {/if}

  </div>
</div>

<style>
  .sheet-overlay {
    position: fixed;
    inset: 0;
    background: rgba(0, 0, 0, 0.6);
    z-index: 320;
    display: flex;
    align-items: flex-end;
  }
  .sheet {
    width: 100%;
    max-height: 92vh;
    overflow-y: auto;
    overscroll-behavior-y: contain;
    background: var(--surface-2);
    border-top: 1px solid var(--line);
    border-radius: 22px 22px 0 0;
    padding: 20px 20px calc(env(safe-area-inset-bottom) + 20px);
    box-sizing: border-box;
    display: flex;
    flex-direction: column;
    gap: 12px;
    animation: sheetUp 0.25s ease-out;
  }
  .sheet:focus {
    outline: none;
  }
  .sheet-head {
    display: flex;
    align-items: center;
    gap: 10px;
  }
  h3 {
    flex: 1;
    margin: 0;
    font-size: 17px;
  }
  .close {
    border: 0;
    background: transparent;
    color: var(--muted);
    padding: 0;
    min-width: 44px;
    min-height: 44px;
    cursor: pointer;
  }
  .close .msr {
    font-size: 22px;
  }
  .fine,
  .message,
  .alert,
  .count {
    margin: 0;
    font-size: 12px;
    line-height: 1.45;
    color: var(--muted);
  }
  .count {
    text-align: right;
  }
  /* Out of the flex flow while empty, so it adds no gap. */
  .count.idle {
    position: absolute;
  }
  .alert {
    color: var(--danger);
  }
  .message {
    color: var(--text-soft);
  }
  .field {
    display: flex;
    flex-direction: column;
    gap: 6px;
    font-size: 13px;
    font-weight: 600;
    color: var(--text-soft);
  }
  .field textarea {
    width: 100%;
    box-sizing: border-box;
    border-radius: 12px;
    border: 1px solid var(--line);
    background: var(--surface);
    color: var(--text);
    padding: 10px 12px;
    font-family: var(--sans);
    font-size: 14px;
    font-weight: 400;
    resize: vertical;
  }
  .routes-head {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 0 12px;
  }
  .routes-label {
    font-family: var(--mono);
    font-size: 11px;
    font-weight: 600;
    letter-spacing: 0.12em;
    color: var(--muted);
    text-transform: uppercase;
  }
  /* Copy on the left, its button centered beside it; the button drops below
     when the row is too narrow for both. */
  .route {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px 12px;
    padding: 12px;
    border-radius: 14px;
    border: 1px solid var(--line);
    background: var(--surface);
  }
  .route-copy {
    flex: 1 1 160px;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .route-title {
    font-size: 14px;
    font-weight: 600;
    color: var(--text);
  }
  .route > .act-btn {
    flex: 0 1 auto;
    width: auto;
    min-width: 132px;
  }
  .route > .preview-toggle,
  .route > :global(.route-preview),
  .route > .alert,
  .route > .fine {
    flex-basis: 100%;
  }
  .address {
    color: var(--text-soft);
    overflow-wrap: anywhere;
  }
  .preview-toggle {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    align-self: flex-start;
    min-height: 44px;
    padding: 0;
    border: 0;
    background: transparent;
    color: var(--accent);
    font-family: var(--sans);
    font-size: 12px;
    font-weight: 600;
    cursor: pointer;
  }
  .preview-toggle .msr {
    font-size: 16px;
    transition: transform 0.15s ease;
  }
  .preview-toggle .msr.open {
    transform: rotate(180deg);
  }
  .sent {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px 10px;
    padding: 10px 12px;
    border-radius: 12px;
    border: 1px solid color-mix(in srgb, var(--accent) 40%, transparent);
    font-size: 13px;
    line-height: 1.45;
    color: var(--text-soft);
  }
  .sent > span:nth-child(2) {
    flex: 1 1 180px;
  }
  .sent .msr {
    color: var(--accent);
    font-size: 18px;
  }
  .sent code {
    overflow-wrap: anywhere;
    user-select: text;
    -webkit-user-select: text;
  }
  .act-btn {
    flex: 1 1 140px;
    min-height: 46px;
    border: 1px solid var(--line);
    border-radius: 13px;
    background: var(--surface);
    color: var(--text-soft);
    font-family: var(--sans);
    font-size: 13px;
    font-weight: 600;
    cursor: pointer;
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    padding: 0 10px;
  }
  .act-btn.small {
    flex: none;
    min-height: 40px;
    font-size: 12px;
  }
  .act-btn.primary {
    background: var(--accent);
    color: var(--accent-ink);
    border-color: transparent;
  }
  .act-btn:disabled {
    opacity: 0.5;
    cursor: not-allowed;
  }
  .act-btn .msr {
    font-size: 18px;
  }
  @keyframes sheetUp {
    from {
      transform: translateY(100%);
    }
    to {
      transform: translateY(0);
    }
  }
</style>
