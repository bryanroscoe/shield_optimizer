<script module lang="ts">
  export type NoticeInline =
    | { kind: "text" | "code"; text: string }
    | { kind: "link"; text: string; href: string };
  export type NoticeBlock =
    | { kind: "heading"; level: number; inline: NoticeInline[] }
    | { kind: "paragraph"; inline: NoticeInline[] }
    | { kind: "list"; ordered: boolean; items: NoticeInline[][] }
    | { kind: "code"; text: string }
    | { kind: "table"; head: NoticeInline[][] | null; rows: NoticeInline[][][] };

  const NOTICE_INLINE = /`([^`]+)`|\[([^\]]+)\]\(([^)\s]+)\)|<(https?:\/\/[^>\s]+)>/g;

  function noticeInline(text: string): NoticeInline[] {
    const parts: NoticeInline[] = [];
    let last = 0;
    for (const m of text.matchAll(NOTICE_INLINE)) {
      const at = m.index ?? 0;
      if (at > last) parts.push({ kind: "text", text: text.slice(last, at) });
      if (m[1] !== undefined) {
        parts.push({ kind: "code", text: m[1] });
      } else {
        const label = (m[2] ?? m[4]).replaceAll("`", "");
        const href = m[3] ?? m[4];
        parts.push(/^https?:\/\//i.test(href) ? { kind: "link", text: label, href } : { kind: "text", text: label });
      }
      last = at + m[0].length;
    }
    if (last < text.length) parts.push({ kind: "text", text: text.slice(last) });
    return parts;
  }

  function tableCells(line: string): string[] {
    return line.trim().replace(/^\|/, "").replace(/\|$/, "").split("|").map((c) => c.trim());
  }

  // Spelled in pieces: Vite's dependency scanner strips HTML comments from a
  // .svelte file before parsing its script, and literal markers here cut the
  // script short and fail the scan (tests/optimize-deps.test.mjs).
  const COMMENT_OPEN = "<" + "!--";
  const COMMENT_CLOSE = "--" + ">";

  /// The generated third-party notices are Markdown with a little HTML (a
  /// generator comment, <details>/<summary>). This only splits them into
  /// blocks of plain text; the template renders every block as text, so
  /// nothing in the document can become markup. Generator comments and
  /// maintainer instructions are dropped.
  export function parseNotices(markdown: string): NoticeBlock[] {
    const lines = markdown.replace(/\r\n?/g, "\n").split("\n");
    const blocks: NoticeBlock[] = [];
    let paragraph: string[] = [];
    const flush = () => {
      const text = paragraph.join(" ").trim();
      paragraph = [];
      if (text && !/^Regenerate this document\b/i.test(text)) blocks.push({ kind: "paragraph", inline: noticeInline(text) });
    };
    for (let i = 0; i < lines.length; i++) {
      let line = lines[i];
      const fence = line.match(/^\s*(`{3,}|~{3,})/);
      if (fence) {
        flush();
        const code: string[] = [];
        while (++i < lines.length && !lines[i].trimStart().startsWith(fence[1])) code.push(lines[i]);
        blocks.push({ kind: "code", text: code.join("\n") });
        continue;
      }
      if (line.includes(COMMENT_OPEN)) {
        line = line.replace(/<!-{2}[\s\S]*?-{2}>/g, "");
        const open = line.indexOf(COMMENT_OPEN);
        if (open >= 0) {
          // A comment that runs onto later lines.
          let end = i + 1;
          while (end < lines.length && !lines[end].includes(COMMENT_CLOSE)) end++;
          line = line.slice(0, open) + (end < lines.length ? lines[end].slice(lines[end].indexOf(COMMENT_CLOSE) + 3) : "");
          i = end;
        }
      }
      const trimmed = line.trim();
      if (!trimmed) {
        flush();
        continue;
      }
      const summary = trimmed.match(/^<summary>(.*?)(?:<\/summary>)?$/i);
      if (summary) {
        flush();
        if (summary[1].trim()) blocks.push({ kind: "heading", level: 4, inline: noticeInline(summary[1].trim()) });
        continue;
      }
      if (/^<\/?[a-z][a-z0-9-]*(\s[^>]*)?>$/i.test(trimmed)) {
        flush();
        continue;
      }
      const heading = trimmed.match(/^(#{1,6})\s+(.*?)(?:\s+#+)?$/);
      if (heading) {
        flush();
        blocks.push({ kind: "heading", level: Math.min(heading[1].length, 4), inline: noticeInline(heading[2]) });
        continue;
      }
      if (trimmed.startsWith("|")) {
        flush();
        const rows: string[][] = [];
        for (; i < lines.length && lines[i].trim().startsWith("|"); i++) rows.push(tableCells(lines[i]));
        i--;
        const divider = rows.length > 1 && rows[1].every((c) => /^:?-{3,}:?$/.test(c));
        blocks.push({
          kind: "table",
          head: divider ? rows[0].map(noticeInline) : null,
          rows: rows.slice(divider ? 2 : 0).map((r) => r.map(noticeInline)),
        });
        continue;
      }
      const item = trimmed.match(/^([-*+]|\d+[.)])\s+(.*)$/);
      if (item) {
        flush();
        const ordered = /\d/.test(item[1]);
        const items: NoticeInline[][] = [];
        for (; i < lines.length; i++) {
          const next = lines[i].trim().match(/^([-*+]|\d+[.)])\s+(.*)$/);
          if (!next || /\d/.test(next[1]) !== ordered) break;
          items.push(noticeInline(next[2]));
        }
        i--;
        blocks.push({ kind: "list", ordered, items });
        continue;
      }
      paragraph.push(trimmed);
    }
    flush();
    return blocks;
  }
</script>

<script lang="ts">
  import { version as appVersion } from "../../src-tauri/tauri.conf.json";
  import HelpSheet from "../components/HelpSheet.svelte";
  import { onMount } from "svelte";
  import { session } from "../lib/session.svelte";
  import { router } from "../lib/router.svelte";
  import { currentTarget, sameTv, targetState, type TvTarget } from "../lib/tvTarget";
  import {
    appReviewRecords,
    clearUnknownDiagnostics,
    getUnknownDiagnosticsSnapshot,
    removeSentUnknownDiagnostics,
    sentAppReviewRecords,
    unknownDiagnosticsError,
  } from "../lib/unknownDiagnostics";
  import { unreviewedAppInfo, type UnreviewedAppInfo } from "../lib/unreviewedApps";
  import { adbGate } from "../lib/adbGate.svelte";
  import { api } from "../lib/api";
  import { billing, FREE_RECOVERY_PROMISE, RESTORE_HINT } from "../lib/billing.svelte";
  import { preferences } from "../lib/preferences.svelte";
  import { remote2 } from "../lib/remote2.svelte";
  import { tvMode } from "../lib/tvMode.svelte";
  import type { Screen } from "../lib/router.svelte";
  import type { LicenseInfo, RebootMode, RecoveryResult } from "../lib/types";
  import type {
    AppReviewPreview,
    AppReviewResult,
    UnknownDiagnosticReason,
    UnknownDiagnosticReport,
  } from "../lib/unknownDiagnostics";
  import BottomTabs from "../components/BottomTabs.svelte";
  import BugReportSheet from "../components/BugReportSheet.svelte";
  import LogView from "../components/LogView.svelte";
  import ConfirmDialog from "../components/ConfirmDialog.svelte";
  import ErrorNotice from "../components/ErrorNotice.svelte";
  import SaleNote from "../components/SaleNote.svelte";
  import FindRemoteButton from "../components/FindRemoteButton.svelte";
  import SupportReports from "../components/SupportReports.svelte";
  import TipJar from "../components/TipJar.svelte";
  import Toast from "../components/Toast.svelte";
  import WhatsNewSheet from "../components/WhatsNewSheet.svelte";
  import { BUNDLED_WHATS_NEW } from "../lib/whatsNewNotes";

  let { onDisconnect, navigate }: {
    onDisconnect: () => void;
    navigate: (screen: Screen) => void;
  } = $props();

  const disconnectName = $derived(
    session.connectedDevice ? session.deviceLabel : (remote2.active?.name ?? ""),
  );

  let licenseKey = $state("");
  let activating = $state(false);
  let licenseError = $state("");
  let license = $state<LicenseInfo | null>(null);
  let tvModeConfirmOpen = $state(false);
  let whatsNewOpen = $state(false);
  const bundledReleases = BUNDLED_WHATS_NEW;

  let toast = $state("");
  let toastType = $state<"success" | "error" | "info">("info");
  let toastTimer: ReturnType<typeof setTimeout> | undefined;
  function showToast(msg: string, type: "success" | "error" | "info" = "info") {
    toast = msg;
    toastType = type;
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => (toast = ""), 3500);
  }

  onMount(async () => {
    refreshDiagnosticsSummary();
    await session.loadEntitlement();
    await billing.load();
    await loadLicense();
    void billing.refresh();
  });

  const playConfirmed = $derived.by(() => {
    const play = billing.status?.play;
    if (play?.state !== "owned" || !play.cached) return "";
    const d = new Date(play.verified_at_ms);
    return Number.isNaN(d.getTime())
      ? ""
      : `Google Play couldn't be reached; last confirmed ${d.toLocaleDateString(undefined, { year: "numeric", month: "short", day: "numeric" })}.`;
  });

  // Details of the signed license behind Pro. Null on Free, and null on Pro if
  // the backend has no record (an older persisted activation, for instance) —
  // the card falls back to the plain thank-you line in that case.
  async function loadLicense() {
    try {
      license = await api.licenseInfo();
    } catch {
      license = null;
    }
  }

  // Pro activation goes through the backend's activate_license and updates the
  // shared entitlement.
  async function activate() {
    const key = licenseKey.trim();
    if (!key || activating) return;
    activating = true;
    licenseError = "";
    try {
      const ent = await session.activatePro(key);
      if (ent === "pro") {
        showToast("Pro unlocked. Thank you.", "success");
        licenseKey = "";
        // The key is now a Pro source; without a fresh status the source line
        // and license details stay hidden until the next resume.
        await Promise.all([loadLicense(), billing.load()]);
      } else {
        licenseError = "That license key wasn't accepted. Check it and try again.";
        showToast(licenseError, "error");
      }
    } catch (e) {
      // The backend rejects a key with the verifier's user-facing reason
      // (malformed / bad signature / expired / unknown key) — show it verbatim
      // rather than a generic failure.
      licenseError = String(e).replace(/^.*Error:\s*/, "");
      showToast(licenseError, "error");
    } finally {
      activating = false;
    }
  }

  function formatDate(iso: string): string {
    const d = new Date(`${iso}T00:00:00`);
    return Number.isNaN(d.getTime())
      ? iso
      : d.toLocaleDateString(undefined, { year: "numeric", month: "short", day: "numeric" });
  }

  // Detail screens reachable from here, grouped by what they touch. Pro tools
  // show a lock for free users; the screen itself still handles the LOCKED
  // paywall on any write.
  type Tool = { screen: Screen; icon: string; title: string; desc: string; pro: boolean };
  const toolGroups: { label: string; tools: Tool[] }[] = [
    {
      label: "Your TV",
      tools: [
        { screen: "devices", icon: "devices_other", title: "Devices", desc: "Switch, rename, or add a TV", pro: false },
        { screen: "files", icon: "sync_alt", title: "Files", desc: "Browse the TV and copy files both ways", pro: false },
        { screen: "sideload", icon: "android", title: "Install APK", desc: "Install an APK from this phone", pro: false },
        { screen: "backups", icon: "cloud_sync", title: "Backups", desc: "Back up and restore an app's APK", pro: false },
        { screen: "logs", icon: "receipt_long", title: "Device logs", desc: "Read recent system logs", pro: false },
        { screen: "shell", icon: "terminal", title: "Shell", desc: "Run adb shell commands on the TV", pro: true },
      ],
    },
    {
      label: "Tuning",
      tools: [
        { screen: "optimize", icon: "auto_fix_high", title: "Optimize", desc: "Review and disable apps you don't use", pro: true },
        { screen: "launcher", icon: "home", title: "Launcher", desc: "Set a custom home screen", pro: true },
        { screen: "snapshots", icon: "photo_camera_back", title: "Snapshots", desc: "Record a setup and re-apply it later", pro: true },
      ],
    },
    {
      label: "Help",
      tools: [
        { screen: "catalog", icon: "search", title: "Device & app catalog", desc: "Browse device profiles and app notes", pro: false },
        { screen: "riskguide", icon: "help", title: "Safety tiers & actions", desc: "What each tier and action means", pro: false },
      ],
    },
  ];

  // Report a bug opens a sheet over More rather than a screen of its own.
  let bugReportOpen = $state(false);

  // Emergency recovery: `pm enable` every disabled package. This is the undo
  // for a debloat that went too far; it never uninstalls or installs anything.
  let recoveryConfirm = $state(false);
  let recovering = $state(false);
  // Recovery runs on the connection it was confirmed for, and its result keeps
  // that TV's name so it is never read as the state of a TV that replaced it.
  let recoveryTarget = $state<TvTarget | null>(null);
  let recovery = $state<(RecoveryResult & { target: TvTarget }) | null>(null);
  // Results stay this TV's across a reconnect to the same TV; another TV
  // never reads them as its own.
  const isCurrent = (target: TvTarget) => session.isConnected && sameTv(target);
  const recoveryIsCurrent = $derived(recovery !== null && isCurrent(recovery.target));

  function confirmRecovery() {
    if (!session.isConnected) return;
    recoveryTarget = currentTarget();
    recoveryConfirm = true;
  }

  async function runRecovery() {
    recoveryConfirm = false;
    const target = recoveryTarget;
    recoveryTarget = null;
    if (recovering || !target) return;
    const state = targetState(target);
    if (state !== "current") {
      showToast(
        state === "reconnected"
          ? "The TV reconnected, so nothing was re-enabled. Confirm Emergency recovery again."
          : state === "offline"
            ? "The TV isn't responding. Nothing was re-enabled."
            : "The TV connection changed. Nothing was re-enabled.",
        "error",
      );
      return;
    }
    recovering = true;
    recovery = null;
    try {
      const result = await api.panicRecovery(target.serial);
      recovery = { ...result, target };
      session.invalidateAll();
      if (isCurrent(target)) {
        showToast(result.message || `Re-enabled ${result.restored.length} apps.`, result.failed.length ? "info" : "success");
      }
    } catch (e) {
      if (isCurrent(target)) showToast(String(e), "error");
    } finally {
      recovering = false;
    }
  }

  // Advanced reboot targets. Recovery and bootloader are for troubleshooting;
  // both drop the ADB connection.
  let rebootTarget = $state<RebootMode | null>(null);
  let rebooting = $state(false);
  const rebootLabels: Record<RebootMode, string> = {
    normal: "Restart",
    recovery: "Recovery mode",
    bootloader: "Bootloader",
  };

  async function runReboot() {
    const mode = rebootTarget;
    rebootTarget = null;
    if (!mode || rebooting || !session.serial) return;
    rebooting = true;
    const target = currentTarget();
    try {
      const r = await api.rebootDevice(target.serial, mode);
      showToast(r.ok ? `${rebootLabels[mode]} command sent.` : r.message || "Reboot failed.", r.ok ? "success" : "error");
      if (r.ok && await session.finishReboot(target)) router.reset("onboarding");
    } catch (e) {
      showToast(String(e), "error");
    } finally {
      rebooting = false;
    }
  }

  let disconnectConfirm = $state(false);

  // Third-party notices are a few hundred KB, so the module is imported only
  // when the user opens the card.
  let showNotices = $state(false);
  let notices = $state<NoticeBlock[] | null>(null);
  let noticesError = $state("");
  let noticesLoading = $state(false);
  async function toggleNotices() {
    showNotices = !showNotices;
    if (!showNotices || notices) return;
    noticesLoading = true;
    noticesError = "";
    try {
      const mod = await import("../lib/notices.generated");
      notices = parseNotices(mod.THIRD_PARTY_NOTICES);
    } catch (e) {
      noticesError = `Couldn't load notices: ${String(e)}`;
    } finally {
      noticesLoading = false;
    }
  }

  async function openNoticeLink(event: MouseEvent, href: string) {
    event.preventDefault();
    try {
      await api.openUrl(href);
    } catch {
      showToast("Couldn't open the link. Try again.", "error");
    }
  }

  let diagnosticsCount = $state(0);
  let diagnosticsStorageError = $state("");
  let diagnosticsPreview = $state<UnknownDiagnosticReport | null>(null);
  let diagnosticsCopyFailed = $state(false);
  let diagnosticsClearConfirm = $state(false);
  let appInfo = $state<Record<string, UnreviewedAppInfo>>({});
  let appReview = $state<AppReviewPreview | null>(null);
  let appReviewError = $state("");
  let appReviewSending = $state(false);
  let appReviewSent = $state<AppReviewResult | null>(null);
  let appReviewRequest = 0;

  const reviewRows = $derived(
    (diagnosticsPreview?.records ?? []).filter((record) => record.kind === "installed_package"),
  );

  function refreshDiagnosticsSummary() {
    const snapshot = getUnknownDiagnosticsSnapshot();
    diagnosticsCount = snapshot.records.length;
    diagnosticsStorageError = unknownDiagnosticsError();
  }

  function takeDiagnosticsSnapshot() {
    const request = ++appReviewRequest;
    const snapshot = getUnknownDiagnosticsSnapshot();
    diagnosticsPreview = snapshot;
    diagnosticsCount = snapshot.records.length;
    diagnosticsStorageError = unknownDiagnosticsError();
    diagnosticsCopyFailed = false;
    appReview = null;
    appReviewError = "";
    appReviewSent = null;
    const records = appReviewRecords(snapshot);
    if (records.length === 0) return;
    api.prepareAppReview(records, snapshot.truncated).then(
      (preview) => {
        if (request === appReviewRequest) appReview = preview;
      },
      (error) => {
        if (request === appReviewRequest) appReviewError = String(error);
      },
    );
    unreviewedAppInfo(records.map((record) => record.token)).then(
      (info) => {
        if (request === appReviewRequest) appInfo = info;
      },
      () => {},
    );
  }

  async function sendAppReview() {
    if (!appReview?.sendable || appReviewSending) return;
    const request = appReviewRequest;
    const sentText = appReview.text;
    appReviewSending = true;
    appReviewError = "";
    try {
      const result = await api.sendAppReview(appReview.id);
      // What was uploaded is off the phone now: drop exactly those records,
      // so the count is true and the next Send doesn't repeat them.
      const sent = sentAppReviewRecords(sentText);
      const removed = sent ? removeSentUnknownDiagnostics(sent) : { ok: false };
      refreshDiagnosticsSummary();
      if (request !== appReviewRequest) return;
      appReviewSent = result;
      if (!removed.ok) diagnosticsStorageError = unknownDiagnosticsError() || "Sent, but couldn't remove the sent records from this phone.";
      showToast("Sent to the developer.", "success");
    } catch (error) {
      if (request === appReviewRequest) appReviewError = String(error);
    } finally {
      appReviewSending = false;
    }
  }

  function reasonLabel(reason: UnknownDiagnosticReason): string {
    switch (reason) {
      case "uncatalogued_package":
        return "Not in the reviewed app catalog";
      case "unknown_safety_classification":
        return "Removal safety is unknown";
      case "safety_lookup_unavailable":
        return "Safety lookup was unavailable";
      case "process_not_resolved":
        return "Process couldn't be matched to an installed app";
    }
  }

  function familyLabel(family: string | null): string {
    switch (family) {
      case "shield":
        return "Shield";
      case "google_tv":
        return "Google TV";
      case "android_tv":
        return "Android TV";
      default:
        return "Unknown TV";
    }
  }

  function cleanYourTvLabel(info: UnreviewedAppInfo | undefined): string | null {
    const mentions = info?.cleanYourTv;
    if (!mentions) return null;
    if (mentions.lists === 0) return "Not on CleanYourTV lists";
    const lists = (n: number) => `${n} CleanYourTV ${n === 1 ? "list" : "lists"}`;
    return mentions.disables > 0 ? `Disabled on ${lists(mentions.disables)}` : `Noted on ${lists(mentions.lists)}`;
  }

  async function copyDiagnostics() {
    if (!appReview) return;
    try {
      await navigator.clipboard.writeText(appReview.text);
      diagnosticsCopyFailed = false;
      showToast("Report copied.", "success");
    } catch {
      diagnosticsCopyFailed = true;
      showToast("Couldn't copy. Select the text below instead.", "error");
    }
  }

  function clearDiagnostics() {
    diagnosticsClearConfirm = false;
    const result = clearUnknownDiagnostics();
    if (!result.ok) {
      diagnosticsStorageError = result.message ?? "Couldn't clear diagnostics stored on this device.";
      showToast(diagnosticsStorageError, "error");
      return;
    }
    ++appReviewRequest;
    diagnosticsCount = 0;
    diagnosticsPreview = null;
    diagnosticsStorageError = "";
    diagnosticsCopyFailed = false;
    appReview = null;
    appReviewError = "";
    appReviewSent = null;
    showToast("Records cleared.", "success");
  }
</script>

{#snippet noticeText(parts: NoticeInline[])}{#each parts as part, i (i)}{#if part.kind === "code"}<code>{part.text}</code>{:else if part.kind === "link"}<a class="notice-link" href={part.href} rel="noopener noreferrer" onclick={(e) => openNoticeLink(e, part.href)}>{part.text}</a>{:else}{part.text}{/if}{/each}{/snippet}

<div class="screen">
  <div class="topline">
    <h3 class="header-title">More</h3>
    <FindRemoteButton />
  </div>

  <div class="more-content">
    <!-- Licensing -->
    <div class="more-card" class:pro-compact={session.isPro}>
      {#if session.isPro}
        <div class="pro-header-row">
          <span class="card-label">Licensing</span>
          <span class="license-badge pro">Pro</span>
          <span class="license-thanks">Thank you</span>
        </div>
        {#if playConfirmed}
          <p class="license-desc">{playConfirmed}</p>
        {/if}
        {#if billing.message && billing.tone === "error"}
          <ErrorNotice
            error={billing.message}
            guidance={billing.message}
            title="Google Play"
            action="Google Play purchase"
            support={null}
            onDismiss={() => (billing.message = "")}
          />
        {:else if billing.message}
          <p class="license-desc" role="status">{billing.message}</p>
        {/if}
        {#if billing.status?.ack_pending}
          <p class="license-desc">Finishing the purchase with Google Play. This retries automatically.</p>
        {/if}
        {#if license && billing.status?.sources?.includes("license") !== false}
          <p class="license-compact-meta">
            Licensed to <span class="mono">{license.licensee}</span> · {license.expires ? `Expires ${formatDate(license.expires)}` : "Perpetual"}
          </p>
        {/if}
        <TipJar compact />
      {:else}
        <span class="card-label">Licensing</span>
        <div class="license-status-row">
          <span class="license-title">Current plan:</span>
          <span class="license-badge">Free</span>
        </div>

        {#if billing.available}
          <p class="license-desc">Pro unlocks Optimize, Snapshots, custom launchers, and Tweaks. One-time purchase through Google Play.</p>
          {#if billing.pending}
            <p class="license-desc" role="status">Purchase pending. Pro unlocks as soon as Google Play confirms the payment.</p>
          {/if}
          <SaleNote offer={billing.status?.offer} />
          <div class="billing-actions">
            <button
              class="primary small-btn"
              disabled={!billing.status?.offer || billing.purchasing || billing.restoring || billing.pending}
              onclick={() => billing.purchase()}
            >
              {#if billing.purchasing && billing.purchasingId === billing.status?.offer?.product_id}
                Waiting for Google Play…
              {:else if billing.status?.offer}
                Buy Pro · {billing.status.offer.formatted_price}
              {:else}
                Price unavailable
              {/if}
            </button>
            <button class="ghost small-btn" disabled={billing.purchasing || billing.restoring} onclick={() => billing.restore()}>
              {billing.restoring ? "Checking…" : "Restore purchases"}
            </button>
          </div>
          <p class="license-desc restore-hint">{RESTORE_HINT}</p>
        {:else if !billing.licenseKeyEntry}
          <p class="license-desc">{billing.unavailableReason}</p>
        {/if}
        {#if billing.message && billing.tone === "error"}
          <ErrorNotice
            error={billing.message}
            guidance={billing.message}
            title="Google Play"
            action="Google Play purchase"
            support={null}
            onDismiss={() => (billing.message = "")}
          />
        {:else if billing.message}
          <p class="license-desc" role="status">{billing.message}</p>
        {/if}
        {#if playConfirmed}
          <p class="license-desc">{playConfirmed}</p>
        {/if}
        <p class="license-desc">{FREE_RECOVERY_PROMISE}</p>
        {#if billing.status?.ack_pending}
          <p class="license-desc">Finishing the purchase with Google Play. This retries automatically.</p>
        {/if}

        {#if billing.licenseKeyEntry}
          <div class="license-input-row">
            <input
              type="text"
              bind:value={licenseKey}
              placeholder="ATVOPT-…"
              aria-label="License key"
              class="license-input mono"
              autocapitalize="characters"
              autocorrect="off"
              spellcheck="false"
              onkeydown={(e) => e.key === "Enter" && activate()}
            />
            <button class="primary small-btn" disabled={!licenseKey || activating} onclick={activate}>
              {activating ? "…" : "Activate"}
            </button>
          </div>
          {#if licenseError}
            <p class="license-error">{licenseError}</p>
          {/if}
        {/if}
      {/if}
    </div>

    {#each toolGroups as group (group.label)}
      <div class="more-card">
        <span class="card-label">{group.label}</span>
        {#each group.tools as t (t.screen)}
          {@const needsAdb = adbGate.blocks(t.screen)}
          <button class="setting-row" class:needs-adb={needsAdb} onclick={() => navigate(t.screen)}>
            <span class="msr tool-icon" aria-hidden="true">{t.icon}</span>
            <div class="setting-info">
              <span class="setting-title">{t.title}</span>
            </div>
            {#if needsAdb}
              <span class="needs-adb-chip">Needs ADB</span>
            {:else if t.pro && !session.isPro}
              <span class="msr lock-icon">lock</span>
            {:else}
              <span class="msr chevron">chevron_right</span>
            {/if}
          </button>
        {/each}
        {#if group.label === "Help"}
          <button class="setting-row" onclick={() => (bugReportOpen = true)} aria-haspopup="dialog">
            <span class="msr tool-icon" aria-hidden="true">bug_report</span>
            <div class="setting-info">
              <span class="setting-title">Report a bug</span>
            </div>
            <span class="msr chevron">chevron_right</span>
          </button>
        {/if}
      </div>
    {/each}

    <div class="more-card" data-testid="settings-card">
      <span class="card-label">Settings</span>
      <div class="pref-row">
        <span class="msr tool-icon" aria-hidden="true">thermostat</span>
        <span class="setting-title pref-title" id="temperature-unit-label">Temperature</span>
        <div class="segmented" role="group" aria-labelledby="temperature-unit-label">
          {#each ["C", "F"] as const as unit (unit)}
            <button
              class="seg"
              class:active={preferences.temperatureUnit === unit}
              aria-pressed={preferences.temperatureUnit === unit}
              onclick={() => preferences.setTemperatureUnit(unit)}>°{unit}</button
            >
          {/each}
        </div>
      </div>
      <div class="pref-switch-row">
        <button
          class="pref-switch"
          role="switch"
          aria-checked={preferences.remoteScreenView}
          onclick={() => preferences.setRemoteScreenView(!preferences.remoteScreenView)}
        >
          <span class="msr tool-icon" aria-hidden="true">cast</span>
          <span class="pref-switch-copy">
            <span class="setting-title">Screen view on Remote</span>
            <span class="pref-switch-detail">Experimental</span>
          </span>
          <span class="switch-track" aria-hidden="true"><span class="switch-knob"></span></span>
        </button>
        <HelpSheet compact title="About screen view">
          <p class="card-desc">
            Shows a picture of the TV screen at the top of Remote, refreshed about once a second, so
            you can see what your presses do. It is a series of pictures, not video, and has no sound.
            The pictures aren't saved.
          </p>
          <p class="card-desc">Streaming apps that protect their video show it as black.</p>
          <p class="card-desc">
            While it runs, the TV keeps taking pictures of its screen, which can slow an older TV. It
            stops when you leave Remote, pause it or switch away from this app.
          </p>
          <p class="card-desc">This is experimental: it may be slow, or not work, on some TVs.</p>
        </HelpSheet>
      </div>
      <div class="pref-switch-row">
        <button
          class="pref-switch"
          role="switch"
          aria-checked={preferences.performanceTuning}
          onclick={() => {
            const next = !preferences.performanceTuning;
            preferences.setPerformanceTuning(next);
            if (next) showToast("Performance & memory tuning is on. Change it in Tweaks.", "info");
          }}
        >
          <span class="msr tool-icon" aria-hidden="true">memory</span>
          <span class="pref-switch-copy">
            <span class="setting-title">Performance &amp; memory tuning</span>
            <span class="pref-switch-detail">Experimental · Adds Beta controls to Tweaks</span>
          </span>
          <span class="switch-track" aria-hidden="true"><span class="switch-knob"></span></span>
        </button>
        <HelpSheet compact title="About performance & memory tuning">
          <p class="card-desc">
            Turns on Beta performance and memory tuning controls in Tweaks, including
            <code>device_config</code> background process caps and app compaction plus
            Activity Manager service-restart / CPU limits and wake-up limits.
          </p>
          <p class="card-desc">
            Every change verifies live readback from the TV and has a Reset button.
          </p>
          <p class="card-desc">
            <code>device_config</code> requires Android 10 or newer. On some Google TV builds,
            Google Play Services Phenotype sync may periodically reset
            <code>device_config</code> overrides back to defaults.
          </p>
          <p class="card-desc">This is experimental (Beta): defaults stay unchanged until you turn a control on.</p>
        </HelpSheet>
      </div>
      {#if preferences.performanceTuning}
        <div class="pref-followup">
          {#if session.isConnected}
            <button type="button" class="inline-goto" onclick={() => navigate("tweaks")}>
              Open in Tweaks<span class="msr" aria-hidden="true">arrow_forward</span>
            </button>
          {:else}
            <span class="pref-switch-hint">Connect a TV to adjust these controls in Tweaks.</span>
          {/if}
        </div>
      {/if}
      <div class="pref-switch-row">
        <button
          class="pref-switch"
          role="switch"
          aria-checked={tvMode.active}
          onclick={() => {
            if (tvMode.active) {
              tvMode.setOverride("off");
            } else if (!tvMode.detectedTelevision) {
              tvModeConfirmOpen = true;
            } else {
              tvMode.setOverride("on");
            }
          }}
        >
          <span class="msr tool-icon" aria-hidden="true">tv</span>
          <span class="pref-switch-copy">
            <span class="setting-title">TV mode (10-foot layout)</span>
            <span class="pref-switch-detail">
              {tvMode.detectedTelevision
                ? "Auto-detected on Android TV"
                : "For Android TVs, not phones"}
            </span>
          </span>
          <span class="switch-track" aria-hidden="true"><span class="switch-knob"></span></span>
        </button>
        <HelpSheet compact title="About TV mode">
          <p class="card-desc">
            Turns on the 10-foot landscape navigation rail, larger text, and D-pad arrow-key focus
            navigation. On Android TV devices it activates automatically from
            <code>UI_MODE_TYPE_TELEVISION</code>.
          </p>
        </HelpSheet>
      </div>
    </div>

    <!-- Recovery -->
    <div class="more-card">
      <div class="card-head-row">
        <span class="card-label">Recovery</span>
        {#if !session.connectedDevice}<span class="needs-adb-chip">Needs ADB</span>{/if}
        <HelpSheet compact title="About emergency recovery">
          <p class="card-desc">
            Re-enables every app that is currently disabled on the TV, including ones this app
            didn't touch. Use it if something stopped working after a debloat. It never uninstalls
            or installs anything.
          </p>
        </HelpSheet>
      </div>
      <button
        class="ghost-btn"
        class:needs-adb={!session.connectedDevice}
        disabled={recovering || (session.connectedDevice !== null && !session.isConnected)}
        onclick={() => (session.connectedDevice ? confirmRecovery() : adbGate.openForFeature("Emergency recovery"))}
      >
        {#if recovering}
          <span class="pdot blink"></span>Re-enabling apps…
        {:else}
          <span class="msr">medical_services</span>Emergency recovery
        {/if}
      </button>
      {#if recovery}
        <div class="recovery-result">
          {#if !recoveryIsCurrent}
            <span class="recovery-earlier">On {recovery.target.label}, an earlier connection:</span>
          {/if}
          <span class="mono">{recovery.restored.length} re-enabled · {recovery.failed.length} failed</span>
          {#if recovery.failed.length}
            <ul class="recovery-failed mono">
              {#each recovery.failed as f (f.package)}
                <li>{f.package}: {f.error}</li>
              {/each}
            </ul>
          {/if}
        </div>
      {/if}
    </div>

    <!-- Reboot -->
    <div class="more-card">
      <div class="card-head-row">
        <span class="card-label">Reboot</span>
        {#if !session.connectedDevice}<span class="needs-adb-chip">Needs ADB</span>{/if}
      </div>
      <p class="card-desc">Every option restarts the TV and drops this connection.</p>
      <div class="reboot-row">
        {#each ["normal", "recovery", "bootloader"] as mode (mode)}
          <button
            class="ghost-btn"
            class:needs-adb={!session.connectedDevice}
            disabled={rebooting || (session.connectedDevice !== null && !session.isConnected)}
            onclick={() => (session.connectedDevice ? (rebootTarget = mode as RebootMode) : adbGate.openForFeature("Reboot"))}
          >
            <span class="msr">{mode === "normal" ? "restart_alt" : mode === "recovery" ? "build" : "developer_board"}</span>{rebootLabels[mode as RebootMode]}
          </button>
        {/each}
      </div>
    </div>

    <div class="more-card" data-testid="unreviewed-apps">
      <div class="card-head-row">
        <span class="card-label">Unreviewed system apps</span>
        <HelpSheet compact title="About unreviewed system apps">
          <p class="card-desc">
            When you open Apps, this phone notes apps that came preinstalled on the TV and aren't in
            the app catalog yet. Apps you installed yourself aren't recorded.
          </p>
          <p class="card-desc">
            Send to developer uploads the list so these apps can be reviewed for the catalog: package
            names, the TV type and Android version, app versions and your Support ID. Never TV names,
            addresses, serial numbers or apps you installed. Nothing is sent automatically.
          </p>
          <p class="card-desc">Until an app is reviewed, its removal safety stays Unknown.</p>
        </HelpSheet>
      </div>
      {#if diagnosticsCount === 0}
        <p class="diagnostics-empty">Nothing recorded yet.</p>
      {:else}
        <p class="diagnostics-count">
          <strong>{diagnosticsCount}</strong> recorded. Kept on this phone until you send them.
        </p>
      {/if}
      {#if diagnosticsStorageError}
        <p class="log-error mono">{diagnosticsStorageError}</p>
      {/if}
      <div class="log-toolbar">
        <button class="ghost-btn compact" disabled={diagnosticsCount === 0 || appReviewSending} onclick={takeDiagnosticsSnapshot}>
          <span class="msr">{diagnosticsPreview ? "refresh" : "fact_check"}</span>{diagnosticsPreview ? "Refresh" : "Review and send"}
        </button>
        <button class="ghost-btn compact" disabled={(diagnosticsCount === 0 && !diagnosticsStorageError) || appReviewSending} onclick={() => (diagnosticsClearConfirm = true)}>
          <span class="msr">delete</span>Clear
        </button>
      </div>
      {#if diagnosticsPreview}
        <div class="diagnostics-review">
          <ul class="review-rows" aria-label="Recorded apps">
            {#each reviewRows as record, i (i)}
              {@const info = appInfo[record.token]}
              {@const cyt = cleanYourTvLabel(info)}
              <li class="diagnostic-record">
                <div class="diagnostic-record-title">
                  <strong>{info?.name ?? record.token}</strong>
                  <span class="verdict-unknown">Unknown</span>
                </div>
                {#if info?.name}<span class="mono diagnostic-token">{record.token}</span>{/if}
                {#if info?.description}<span class="diagnostic-reason">{info.description}</span>{/if}
                {#if record.reason !== "uncatalogued_package"}
                  <span class="diagnostic-reason">{reasonLabel(record.reason)}</span>
                {/if}
                <div class="diagnostic-meta">
                  <span>{familyLabel(record.device_family)}{record.device_os ? ` · Android ${record.device_os}` : ""} · seen {record.count}×</span>
                  {#if cyt}
                    {#if info?.cleanYourTv?.lists}
                      <button
                        class="link-btn"
                        aria-label={`${cyt}: open CleanYourTV notes for ${record.token}`}
                        onclick={() => router.navigate("catalog", record.token)}
                      >{cyt}</button>
                    {:else}
                      <span>{cyt}</span>
                    {/if}
                  {/if}
                </div>
              </li>
            {/each}
          </ul>
          {#if diagnosticsPreview.truncated}
            <p class="diagnostics-empty">Older records were removed to keep this list small.</p>
          {/if}
          <section class="send-preview" aria-label="What Send uploads">
            <span class="card-label">What Send uploads</span>
            {#if appReview}
              {#if appReview.sendable}
                <dl class="diagnostic-meta send-meta">
                  <dt>Support ID</dt><dd class="mono">{appReview.support_id}</dd>
                  <dt>App</dt><dd class="mono">{appReview.app_version}</dd>
                  <dt>Phone</dt><dd class="mono">{appReview.os}</dd>
                  <dt>Automatic reports</dt><dd>{appReview.reports_enabled ? "On" : "Off"}</dd>
                </dl>
              {/if}
              {#if appReview.records < reviewRows.length}
                <p class="diagnostics-empty">
                  The oldest {reviewRows.length - appReview.records} don't fit in one report. They stay on this phone for the next Send.
                </p>
              {/if}
              <LogView text={appReview.text} label="Report text" class="diagnostics-json" maxHeight="50vh" />
            {:else if !appReviewError}
              <p class="diagnostics-empty">Preparing…</p>
            {/if}
            {#if appReviewError}
              <p class="log-error">{appReviewError}</p>
            {/if}
            {#if diagnosticsCopyFailed}
              <p class="log-error">Couldn't copy. You can select the text above.</p>
            {/if}
            {#if appReviewSent}
              <p class="diagnostics-count" role="status">
                Sent {appReviewSent.records} {appReviewSent.records === 1 ? "app" : "apps"}{appReviewSent.report_id ? ` · report #${appReviewSent.report_id}` : ""}.
              </p>
            {/if}
            <div class="log-toolbar">
              {#if appReview?.sendable && !appReviewSent}
                <button class="primary send-btn" disabled={appReviewSending} onclick={sendAppReview}>
                  <span class="msr">send</span>{appReviewSending ? "Sending…" : "Send to developer"}
                </button>
              {/if}
              {#if appReview}
                <button class="ghost-btn compact" onclick={copyDiagnostics}>
                  <span class="msr">content_copy</span>Copy
                </button>
              {/if}
            </div>
          </section>
        </div>
      {/if}
    </div>

    <SupportReports />

    <!-- About -->
    <div class="more-card">
      <span class="card-label">About</span>
      <p class="card-desc">App version <span class="mono">{appVersion}</span></p>
      <div class="about-actions">
        <button class="ghost-btn" onclick={() => (whatsNewOpen = true)}>
          <span class="msr" aria-hidden="true">star</span>What's new
        </button>
        <button class="ghost-btn" onclick={toggleNotices}>
          <span class="msr">{showNotices ? "expand_less" : "expand_more"}</span>
          {showNotices ? "Hide third-party notices" : "Third-party notices"}
        </button>
      </div>
      {#if showNotices}
        {#if noticesLoading}
          <p class="card-desc">Loading…</p>
        {:else if noticesError}
          <p class="log-error mono">{noticesError}</p>
        {:else if notices}
          <div class="notices" data-testid="third-party-notices">
            {#each notices as block, i (i)}
              {#if block.kind === "heading"}
                {#if block.level === 1}
                  <h4 class="notice-h notice-h1">{@render noticeText(block.inline)}</h4>
                {:else if block.level === 2}
                  <h5 class="notice-h notice-h2">{@render noticeText(block.inline)}</h5>
                {:else}
                  <h6 class="notice-h notice-h3">{@render noticeText(block.inline)}</h6>
                {/if}
              {:else if block.kind === "paragraph"}
                <p class="notice-p">{@render noticeText(block.inline)}</p>
              {:else if block.kind === "list"}
                {#if block.ordered}
                  <ol class="notice-list">{#each block.items as item, j (j)}<li>{@render noticeText(item)}</li>{/each}</ol>
                {:else}
                  <ul class="notice-list">{#each block.items as item, j (j)}<li>{@render noticeText(item)}</li>{/each}</ul>
                {/if}
              {:else if block.kind === "code"}
                <pre class="notice-code mono">{block.text}</pre>
              {:else if block.kind === "table"}
                <table class="notice-table">
                  {#if block.head}
                    <thead><tr>{#each block.head as cell, j (j)}<th>{@render noticeText(cell)}</th>{/each}</tr></thead>
                  {/if}
                  <tbody>
                    {#each block.rows as row, j (j)}
                      <tr>{#each row as cell, k (k)}<td>{@render noticeText(cell)}</td>{/each}</tr>
                    {/each}
                  </tbody>
                </table>
              {/if}
            {/each}
          </div>
        {/if}
      {/if}
    </div>

    <!-- Disconnect -->
    {#if disconnectName}
      <button class="ghost danger-btn" onclick={() => (disconnectConfirm = true)}>
        <span class="msr">power_settings_new</span>Disconnect from TV
      </button>
    {/if}
  </div>

  <ConfirmDialog
    open={recoveryConfirm}
    icon="medical_services"
    title="Re-enable every disabled app?"
    message="Re-enables every app currently disabled on {recoveryTarget?.label ?? session.deviceLabel}, including bloat you disabled on purpose. You can run Optimize again afterward."
    confirmLabel="Re-enable all"
    onConfirm={runRecovery}
    onCancel={() => {
      recoveryConfirm = false;
      recoveryTarget = null;
    }}
  />

  <ConfirmDialog
    open={rebootTarget !== null}
    icon="restart_alt"
    danger
    title={rebootTarget ? `${rebootLabels[rebootTarget]}?` : ""}
    message={rebootTarget === "normal"
      ? "The TV restarts normally. Reconnect once it's back."
      : rebootTarget === "recovery"
        ? "The TV boots into its recovery menu. You'll need the TV remote to leave it."
        : "The TV restarts into the bootloader. Only do this if you know how to get back out."}
    confirmLabel="Reboot"
    onConfirm={runReboot}
    onCancel={() => (rebootTarget = null)}
  />

  <ConfirmDialog
    open={diagnosticsClearConfirm}
    icon="delete"
    danger
    title="Clear recorded apps?"
    message="Delete the unreviewed-app records on this phone? Reports already sent stay with the developer. Your TV isn't changed; the apps are recorded again the next time you open Apps."
    confirmLabel="Clear records"
    onConfirm={clearDiagnostics}
    onCancel={() => (diagnosticsClearConfirm = false)}
  />

  <ConfirmDialog
    open={disconnectConfirm}
    icon="power_settings_new"
    title="Disconnect from {disconnectName}?"
    message="The app stops talking to this TV until you connect again. Nothing on the TV changes."
    confirmLabel="Disconnect"
    onConfirm={() => { disconnectConfirm = false; onDisconnect(); }}
    onCancel={() => (disconnectConfirm = false)}
  />

  <ConfirmDialog
    open={tvModeConfirmOpen}
    icon="tv"
    title="Turn on TV mode on this device?"
    message="TV mode uses a 10-foot landscape D-pad layout made for Android TVs, not touchscreens. It isn't recommended on phones or tablets. You can turn it back off here anytime."
    confirmLabel="Turn on anyway"
    onConfirm={() => {
      tvModeConfirmOpen = false;
      tvMode.setOverride("on");
    }}
    onCancel={() => (tvModeConfirmOpen = false)}
  />

  <WhatsNewSheet
    open={whatsNewOpen}
    runningVersion={appVersion}
    mode="history"
    releases={bundledReleases}
    onClose={() => (whatsNewOpen = false)}
  />

  {#if bugReportOpen}
    <BugReportSheet onClose={() => (bugReportOpen = false)} />
  {/if}

  <Toast message={toast} type={toastType} />

  <div class="spacer"></div>
  <BottomTabs active="more" {navigate} />
</div>

<style>
  .topline {
    justify-content: flex-start;
  }
  .header-title {
    margin: 0;
    font-size: 22px;
    font-weight: 700;
    letter-spacing: -0.01em;
  }

  .more-content {
    display: flex;
    flex-direction: column;
    gap: 16px;
  }
  .more-card {
    padding: 16px;
    border-radius: 18px;
    background: var(--surface);
    border: 1px solid var(--line);
    display: flex;
    flex-direction: column;
    gap: 12px;
  }
  .card-label {
    font-family: var(--mono);
    font-size: 11px;
    font-weight: 600;
    letter-spacing: 0.12em;
    color: var(--dim);
    text-transform: uppercase;
  }
  .card-desc {
    font-size: 12px;
    color: var(--muted);
    line-height: 1.45;
    margin: 0;
  }

  .notices {
    max-height: 50vh;
    overflow: auto;
    background: var(--canvas);
    border: 1px solid var(--line);
    border-radius: 10px;
    padding: 12px;
    font-size: 12px;
    line-height: 1.5;
    color: var(--text-soft);
    overflow-wrap: anywhere;
  }
  .notice-h {
    margin: 16px 0 6px;
    color: var(--text);
    font-weight: 700;
    line-height: 1.3;
  }
  .notice-h:first-child {
    margin-top: 0;
  }
  .notice-h1 {
    font-size: 16px;
  }
  .notice-h2 {
    font-size: 14px;
  }
  .notice-h3 {
    font-size: 13px;
  }
  .notice-p {
    margin: 0 0 8px;
  }
  .notice-list {
    margin: 0 0 8px;
    padding-left: 20px;
  }
  .notice-code {
    margin: 0 0 10px;
    padding: 8px;
    border-radius: 8px;
    background: var(--surface);
    font-size: 10px;
    line-height: 1.45;
    white-space: pre-wrap;
    word-break: break-word;
  }
  .notice-table {
    width: 100%;
    margin: 0 0 10px;
    border-collapse: collapse;
    font-size: 11px;
  }
  .notice-table th,
  .notice-table td {
    padding: 4px 6px;
    border-bottom: 1px solid var(--line);
    text-align: left;
    vertical-align: top;
  }
  .notice-table th {
    color: var(--text);
  }
  .notices code {
    font-family: var(--mono);
    font-size: 0.92em;
  }
  .notice-link {
    color: var(--accent);
    text-decoration: underline;
  }
  .recovery-result {
    display: flex;
    flex-direction: column;
    gap: 6px;
    font-size: 12px;
    color: var(--muted);
  }
  .recovery-failed {
    margin: 0;
    padding-left: 16px;
    font-size: 11px;
    color: var(--danger);
    word-break: break-all;
  }
  /* One column on phones, all three in a row once they fit; never two and
     a straggler. */
  .reboot-row {
    display: grid;
    grid-template-columns: 1fr;
    gap: 8px;
  }
  @media (min-width: 36rem) {
    .reboot-row {
      grid-template-columns: repeat(3, minmax(0, 1fr));
    }
  }

  .more-card.pro-compact {
    padding: 12px 16px;
    gap: 6px;
  }
  .pro-header-row {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }
  .license-thanks {
    font-size: 12px;
    color: var(--teal);
    margin-left: auto;
  }
  .license-compact-meta {
    margin: 0;
    font-size: 12px;
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  .license-status-row {
    display: flex;
    align-items: center;
    gap: 10px;
  }
  .license-title {
    font-size: 14px;
    font-weight: 600;
  }
  .license-badge {
    font-size: 11px;
    font-weight: 700;
    color: var(--muted);
    background: rgba(255, 255, 255, 0.06);
    padding: 4px 9px;
    border-radius: 7px;
    text-transform: uppercase;
  }
  .license-badge.pro {
    color: var(--accent);
    background: color-mix(in srgb, var(--accent) 14%, transparent);
  }
  .license-desc {
    font-size: 12px;
    color: var(--muted);
    line-height: 1.4;
    margin: 0;
  }
  .license-error {
    font-size: 12px;
    color: var(--danger);
    line-height: 1.4;
    margin: 0;
  }
  .billing-actions {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    margin-top: 10px;
  }
  .restore-hint {
    margin-top: 8px;
  }
  .license-input-row {
    display: flex;
    gap: 8px;
  }
  .license-input {
    flex: 1;
    min-height: 40px;
    background: var(--canvas);
    border: 1px solid var(--line);
    border-radius: 9px;
    padding: 0 10px;
    color: var(--text);
    font-size: 13px;
  }
  .license-input:focus {
    outline: 2px solid var(--accent);
    border-color: transparent;
  }
  .small-btn {
    min-height: 40px;
    padding: 0 16px;
    width: auto;
    font-size: 13px;
    border-radius: 9px;
  }

  .ghost-btn {
    flex: 1;
    min-height: 44px;
    border: 1px solid rgba(255, 255, 255, 0.1);
    border-radius: 11px;
    background: var(--surface-2);
    color: var(--text-soft);
    font-family: var(--sans);
    font-size: 12px;
    font-weight: 600;
    cursor: pointer;
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
  }
  .ghost-btn:active {
    background: var(--surface);
  }
  .ghost-btn:disabled,
  .ghost-btn.needs-adb {
    opacity: 0.6;
  }
  .ghost-btn .msr {
    font-size: 16px;
  }
  .ghost-btn.compact {
    flex: none;
    padding: 0 14px;
  }

  .pref-row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 12px;
    padding: 4px 0;
  }
  .pref-title {
    flex: 1;
  }
  .segmented {
    display: flex;
    margin-left: auto;
    padding: 3px;
    border-radius: 11px;
    background: var(--canvas);
    gap: 3px;
  }
  .seg {
    min-width: 48px;
    min-height: 40px;
    padding: 8px 12px;
    border-radius: 9px;
    border: none;
    background: transparent;
    color: var(--muted);
    font-family: var(--sans);
    font-size: 13px;
    font-weight: 500;
    cursor: pointer;
  }
  .seg.active {
    background: var(--accent);
    color: var(--accent-ink);
    font-weight: 600;
  }
  .seg:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }
  .pref-switch-row {
    display: flex;
    align-items: center;
    gap: 2px;
  }
  .pref-switch-row .pref-switch {
    flex: 1;
    min-width: 0;
  }
  .pref-followup {
    margin: -6px 0 2px 34px;
  }
  .inline-goto {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    min-height: 36px;
    padding: 0 2px;
    border: 0;
    background: transparent;
    color: var(--accent);
    font-family: var(--sans);
    font-size: 12px;
    font-weight: 600;
    cursor: pointer;
  }
  .inline-goto .msr {
    font-size: 15px;
  }
  .pref-switch-hint {
    font-size: 12px;
    color: var(--muted);
  }
  .about-actions {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }
  .pref-switch {
    display: flex;
    align-items: center;
    gap: 12px;
    width: 100%;
    min-height: 48px;
    padding: 4px 0;
    border: 0;
    background: transparent;
    color: var(--text);
    font-family: var(--sans);
    text-align: left;
    cursor: pointer;
  }
  .pref-switch:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
    border-radius: 8px;
  }
  .pref-switch-copy {
    display: flex;
    flex: 1;
    min-width: 0;
    flex-direction: column;
    gap: 2px;
  }
  .pref-switch-detail {
    color: var(--muted);
    font-size: 12px;
  }
  .switch-track {
    width: 42px;
    height: 24px;
    padding: 2px;
    border-radius: 999px;
    background: var(--surface-2);
    border: 1px solid var(--line);
    box-sizing: border-box;
    flex: none;
    transition: background 0.15s ease, border-color 0.15s ease;
  }
  .switch-knob {
    display: block;
    width: 18px;
    height: 18px;
    border-radius: 50%;
    background: var(--muted);
    transition: transform 0.15s ease, background 0.15s ease;
  }
  .pref-switch[aria-checked="true"] .switch-track {
    background: var(--accent);
    border-color: var(--accent);
  }
  .pref-switch[aria-checked="true"] .switch-knob {
    background: var(--accent-ink);
    transform: translateX(18px);
  }
  @media (prefers-reduced-motion: reduce) {
    .switch-track,
    .switch-knob {
      transition: none;
    }
  }

  .setting-row {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 12px;
    width: 100%;
    background: transparent;
    border: none;
    padding: 4px 0;
    cursor: pointer;
    text-align: left;
    color: var(--text);
    font-family: var(--sans);
  }
  .setting-row.needs-adb :is(.tool-icon, .setting-title) {
    opacity: 0.5;
  }
  .needs-adb-chip {
    flex: none;
    font-size: 11px;
    font-weight: 600;
    color: var(--muted);
  }
  .setting-info {
    display: flex;
    flex-direction: column;
    gap: 2px;
    flex: 1;
    min-width: 0;
  }
  .setting-title {
    font-size: 14px;
    font-weight: 600;
  }
  .tool-icon {
    font-size: 22px;
    color: var(--text-soft);
    flex: none;
  }
  .lock-icon {
    font-size: 18px;
    color: var(--dim);
    flex: none;
  }
  .chevron {
    font-size: 20px;
    color: var(--dim);
    flex: none;
  }

  .log-toolbar {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }
  .log-error {
    font-size: 11px;
    color: var(--danger);
    margin: 0;
  }
  .diagnostics-empty,
  .diagnostics-count {
    margin: 0;
    color: var(--muted);
    font-size: 12px;
    line-height: 1.45;
  }
  .diagnostics-review {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .diagnostic-record {
    display: flex;
    flex-direction: column;
    gap: 3px;
    padding: 10px 12px;
    border: 1px solid var(--line);
    border-radius: 10px;
    background: var(--canvas);
  }
  .diagnostic-record-title {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    font-size: 13px;
  }
  .diagnostic-token {
    color: var(--text-soft);
    font-size: 11px;
    overflow-wrap: anywhere;
  }
  .diagnostic-reason {
    color: var(--muted);
    font-size: 12px;
  }
  .diagnostic-meta {
    margin: 2px 0 0;
    color: var(--dim);
  }
  .card-head-row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 0 12px;
  }
  .review-rows {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 8px;
    max-height: 420px;
    overflow: auto;
    overscroll-behavior: contain;
  }
  .verdict-unknown {
    flex: none;
    font-size: 11px;
    font-weight: 600;
    color: var(--muted);
    border: 1px solid var(--line);
    border-radius: 999px;
    padding: 2px 8px;
  }
  .diagnostic-meta {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 2px 10px;
    font-size: 11px;
  }
  .send-meta {
    display: grid;
    grid-template-columns: auto 1fr;
    margin: 0;
  }
  .send-meta dd {
    margin: 0;
    color: var(--text-soft);
    text-align: right;
    overflow-wrap: anywhere;
  }
  .link-btn {
    min-height: 32px;
    padding: 0;
    border: 0;
    background: none;
    color: var(--accent);
    font: inherit;
    text-decoration: underline;
    cursor: pointer;
  }
  .send-preview {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .send-btn {
    width: auto;
    flex: none;
    min-height: 44px;
    padding: 0 16px;
    border-radius: 11px;
    font-size: 13px;
  }

  .danger-btn {
    min-height: 50px;
    gap: 8px;
    border-color: rgba(251, 107, 95, 0.25);
    background: rgba(251, 107, 95, 0.08);
    color: var(--danger);
  }
  .danger-btn:active {
    background: rgba(251, 107, 95, 0.05);
  }
  .danger-btn .msr {
    font-size: 20px;
  }
</style>
