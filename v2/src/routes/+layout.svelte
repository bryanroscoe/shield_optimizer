<script lang="ts">
  import "../app.css";
  import Icon from "$lib/components/Icon.svelte";
  import BrandMark from "$lib/components/BrandMark.svelte";
  import ContextMenu from "$lib/components/ContextMenu.svelte";
  import ReleaseNotes from "$lib/components/ReleaseNotes.svelte";
  import ThemeToggle from "$lib/components/ThemeToggle.svelte";
  import { onMount } from "svelte";
  import { page } from "$app/stores";
  import { goto } from "$app/navigation";
  import { historyStep } from "$lib/history-keys";
  import { dialogFocus } from "$lib/dialog-focus";
  import HelpDetails from "$lib/components/HelpDetails.svelte";
  import { getVersion } from "@tauri-apps/api/app";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { check, type Update } from "@tauri-apps/plugin-updater";
  import { relaunch } from "@tauri-apps/plugin-process";
  import { watchOsTheme } from "$lib/theme";
  import {
    getLegacyLastSeenVersion,
    getNotesSeenVersion,
    setNotesSeenVersion,
  } from "$lib/prefs";
  import { api, send } from "$lib/api";
  import {
    formatSupportId,
    installGlobalErrorReporting,
    NOTICE_TEXT,
    TOGGLE_LABEL,
  } from "../../shared/telemetry";
  import {
    dismissReportsNotice,
    loadReports,
    reports,
    setReportsEnabled,
  } from "$lib/reports.svelte";
  import { loadUiPrefs, uiPrefs } from "$lib/ui-prefs.svelte";
  import { watchLocalNetwork } from "$lib/local-network.svelte";
  import { externalUpdateHint, provideAppShell } from "$lib/app-shell";
  import { installBreadcrumbs, setBreadcrumbsEnabled } from "$lib/breadcrumbs";
  import { parseReleaseNotes, type NoteBlock } from "$lib/release-notes";
  import { notesFor, parseChangelog, recentReleases } from "$lib/changelog";
  import { decideArrival } from "$lib/notes-seen";
  import { isNewerVersion } from "$lib/version";
  import type { UpdateChannel, UpdateInfo } from "$lib/types";
  // Bundled at build time, so the notes for the running version are always
  // there — offline, rate-limited, or seconds after a relaunch.
  import changelogSource from "../../CHANGELOG.md?raw";

  let { children } = $props();

  installBreadcrumbs();
  if (typeof window !== "undefined") installGlobalErrorReporting(send);
  const RELEASES_PAGE = "https://github.com/bryanroscoe/shield_optimizer/releases";
  const changelog = parseChangelog(changelogSource);

  let update = $state<UpdateInfo | null>(null);
  /// The running version, read from the app itself rather than from the
  /// GitHub API call, which can take seconds or fail outright.
  let appVersion = $state<string | null>(null);
  const currentVersion = $derived(appVersion ?? update?.current ?? null);
  let pendingUpdate = $state<Update | null>(null);
  /// Inside a Flatpak, /app is read-only and Flatpak delivers new versions; a
  /// distribution package lives under /usr and the package manager does. In
  /// both the in-app updater never runs and update notices point there instead.
  let updateChannel = $state<UpdateChannel>("self");
  const updatesElsewhere = $derived(updateChannel !== "self");
  let updateBusy = $state(false);
  let updateInstalled = $state(false);
  let updateProgress = $state("");
  /// The "Restart now / Later" prompt that follows a finished install.
  let restartPromptOpen = $state(false);
  let restarting = $state(false);
  let restartFailed = $state(false);
  /// On Windows the updater hands off to the NSIS/MSI installer and exits the
  /// app itself; the installer starts the new version. Offering Restart there
  /// as well could launch it twice, so that path never shows the prompt.
  const installerRelaunches =
    typeof navigator !== "undefined" && /Windows/i.test(navigator.userAgent);
  /// Notes for the pending update, shown before it installs. This app disables
  /// packages on a user's TV and can update itself unattended, so "what does
  /// this change?" is a question worth answering before the answer arrives.
  let notesOpen = $state(false);
  const releaseNotes = $derived<NoteBlock[]>(
    pendingUpdate?.body ? parseReleaseNotes(pendingUpdate.body) : [],
  );
  /// The version being installed comes from the updater manifest, the same
  /// place the notes do. `update.latest` is a separate GitHub API read and the
  /// two can disagree — showing one version's number above another's notes
  /// would be worse than showing neither.
  const pendingVersion = $derived(pendingUpdate?.version ?? update?.latest ?? "");
  /// Release history: opened by the version button at any time, and on its
  /// own once after an upgrade (`arrived`). Someone with auto-update on never
  /// sees the pre-install notes, so the arrival is the only point at which
  /// they learn what changed. Also covers an upgrade done outside the app,
  /// via Homebrew or by replacing it by hand.
  let historyOpen = $state(false);
  let arrived = $state(false);
  const history = $derived(
    currentVersion
      ? recentReleases(changelog, currentVersion).map((entry) => ({
          ...entry,
          blocks: parseReleaseNotes(entry.body),
        }))
      : [],
  );

  /// GitHub has published a tag the updater manifest has not caught up with.
  ///
  /// There is a real window between a tag push and `latest.json` propagating,
  /// during which the updater has nothing to install. Only `pendingUpdate` is
  /// clickable; this says the true thing, inertly.
  const rollingOut = $derived(
    update?.update_available && update.latest
      ? !pendingUpdate || isNewerVersion(update.latest, pendingUpdate.version)
      : false,
  );

  /// Anonymous reports, shared with Settings. The notice says where the
  /// switch is rather than repeating NOTICE_TEXT's closing sentence.
  const telemetry = $derived(reports.settings);
  const telemetryNotice = NOTICE_TEXT.replace(/\s*You can turn this off at any time\.\s*$/, "");
  const supportId = $derived(formatSupportId(telemetry?.support_id));

  async function reviewTelemetry() {
    await dismissReportsNotice();
    await goto("/settings");
  }

  async function toggleTelemetry(e: Event) {
    const box = e.currentTarget as HTMLInputElement;
    try {
      await setReportsEnabled(box.checked);
    } catch (err) {
      bugMessage = String(err);
    }
    box.checked = reports.settings?.enabled ?? false;
  }

  let supportCopied = $state(false);
  async function copySupportId() {
    try {
      await navigator.clipboard.writeText(supportId);
      supportCopied = true;
    } catch (e) {
      bugMessage = `Couldn't reach the clipboard (${e}). Your Support ID is ${supportId}.`;
    }
  }

  async function openSettingsFromBug() {
    bugOpen = false;
    await goto("/settings");
  }

  /// A check started from Settings. Unlike the one at launch it never
  /// installs on its own: it finds the update and leaves the choice to the
  /// person who asked.
  let checking = $state(false);
  let checkMessage = $state("");
  async function checkForUpdatesNow() {
    if (checking || updateBusy) return;
    checking = true;
    checkMessage = "";
    try {
      if (updatesElsewhere) {
        const u = await api.checkForUpdate();
        update = u;
        checkMessage =
          u.update_available && u.latest
            ? `v${u.latest} is out. ${externalUpdateHint(updateChannel)}`
            : "You're up to date.";
        return;
      }
      const [available] = await Promise.all([
        check(),
        api
          .checkForUpdate()
          .then((u) => (update = u))
          .catch(() => {}),
      ]);
      if (available) {
        pendingUpdate = available;
        checkMessage = `v${available.version} is available.`;
      } else {
        checkMessage = "You're on the latest version the updater offers.";
      }
    } catch (e) {
      checkMessage = `Couldn't check for updates: ${e}`;
    } finally {
      checking = false;
    }
  }

  provideAppShell({
    get currentVersion() {
      return currentVersion;
    },
    get pendingVersion() {
      return pendingUpdate ? pendingVersion : "";
    },
    get updateBusy() {
      return updateBusy;
    },
    get updateInstalled() {
      return updateInstalled;
    },
    get updateProgress() {
      return updateProgress;
    },
    get restartFailed() {
      return restartFailed;
    },
    get rollingOutVersion() {
      return update && rollingOut ? update.latest : null;
    },
    get updateChannel() {
      return updateChannel;
    },
    get checking() {
      return checking;
    },
    get checkMessage() {
      return checkMessage;
    },
    checkForUpdates: checkForUpdatesNow,
    openNotes: () => openNotes(),
    openHistory: () => openHistory(),
    restartApp: () => restartApp(),
    openBugReport: () => openBugReport(),
  });

  onMount(() => {
    void loadReports();
    loadUiPrefs();
    // Keep Auto honest while the app is open, not just at launch.
    watchOsTheme();
    // macOS: ask for Local Network access now, from the app itself, rather
    // than from adb partway through the first scan.
    const stopLocalNetworkWatch = watchLocalNetwork();

    getVersion()
      .then((running) => {
        appVersion = running;
        announceArrival(running);
      })
      .catch(() => {});

    api
      .checkForUpdate()
      .then((u) => {
        update = u;
      })
      .catch(() => {});

    api
      .updateChannel()
      .then((channel) => {
        updateChannel = channel;
      })
      .catch(() => {})
      .finally(() => {
        if (!updatesElsewhere) checkForUpdate();
      });
    return stopLocalNetworkWatch;
  });

  function announceArrival(running: string) {
    const decision = decideArrival({
      running,
      notesSeen: getNotesSeenVersion(),
      legacyLastSeen: getLegacyLastSeenVersion(),
      hasNotes: notesFor(changelog, running) !== null,
      isNewer: isNewerVersion,
    });
    if (decision.show) {
      arrived = true;
      historyOpen = true;
    } else if (decision.record) {
      setNotesSeenVersion(decision.record);
    }
  }

  function openHistory() {
    arrived = false;
    historyOpen = true;
  }

  function closeHistory() {
    // Recorded on dismissal, not on display: a launch that never got as far
    // as showing the notes leaves them owed.
    if (arrived && appVersion) setNotesSeenVersion(appVersion);
    historyOpen = false;
    arrived = false;
  }

  async function checkForUpdate() {
    try {
      const available = await check();
      if (available) {
        pendingUpdate = available;
        if (uiPrefs.autoUpdate) {
          await installUpdate();
        }
      }
    } catch {
      /* silent — network/signing failures don't block the app */
    }
  }

  function megabytes(bytes: number): string {
    return (bytes / 1024 / 1024).toFixed(bytes < 10 * 1024 * 1024 ? 1 : 0);
  }

  async function installUpdate() {
    if (!pendingUpdate || updateBusy) return;
    updateBusy = true;
    updateProgress = "Downloading…";
    let total = 0;
    let received = 0;
    try {
      // The Windows installer ends the app without a normal quit, which is
      // when the window's size and position are otherwise saved (#419).
      await send("plugin:window-state|save_window_state", {}).catch(() => {});
      await pendingUpdate.downloadAndInstall((event) => {
        if (event.event === "Started") {
          total = event.data.contentLength ?? 0;
          received = 0;
          updateProgress = total ? `Downloading 0% of ${megabytes(total)} MB…` : "Downloading…";
        } else if (event.event === "Progress") {
          received += event.data.chunkLength;
          updateProgress = total
            ? `Downloading ${Math.min(100, Math.floor((received / total) * 100))}% of ${megabytes(total)} MB…`
            : `Downloading ${megabytes(received)} MB…`;
        } else if (event.event === "Finished") {
          updateProgress = installerRelaunches
            ? "Installing — the app will close and reopen on its own…"
            : "Installing…";
        }
      });
      if (installerRelaunches) {
        // Normally unreachable: the installer has already exited the app. If
        // it did not, say what is true rather than offering a second launch.
        updateProgress = "Installed. Quit and reopen the app to finish.";
        return;
      }
      updateInstalled = true;
      updateBusy = false;
      restartPromptOpen = true;
    } catch (e) {
      updateProgress = `Update failed: ${e}`;
      updateBusy = false;
    }
  }

  async function restartApp() {
    if (restarting) return;
    restarting = true;
    restartFailed = false;
    try {
      await relaunch();
    } catch {
      restartFailed = true;
      restartPromptOpen = true;
    } finally {
      restarting = false;
    }
  }

  function openNotes() {
    notesOpen = true;
  }

  async function installFromNotes() {
    notesOpen = false;
    await installUpdate();
  }

  function onKeydown(e: KeyboardEvent) {
    const target = e.target as HTMLElement | null;
    const step = historyStep(
      e,
      !!target?.closest("input, textarea, select, [contenteditable]:not([contenteditable='false'])"),
      !!document.querySelector("dialog[open], [aria-modal='true']"),
    );
    if (step) {
      e.preventDefault();
      window.history.go(step);
      return;
    }
    if (e.key !== "Escape") return;
    // A child that owns its Escape (see $lib/dialog-focus) keeps it.
    if (e.defaultPrevented || target?.closest?.("[data-own-escape]")) return;
    if (bugOpen) bugOpen = false;
    else if (restartPromptOpen) restartPromptOpen = false;
    else if (notesOpen) notesOpen = false;
    else if (historyOpen) closeHistory();
    else return;
    e.preventDefault();
  }

  // Report a bug. Two ways out, both chosen by the user: Send to developer
  // uploads their description with the same redacted summary and log Send
  // logs builds (`send_bug_report`), and Open GitHub issue opens a form,
  // prefilled with the diagnostics shown here, that they still have to submit.

  const ISSUE_BASE =
    "https://github.com/bryanroscoe/shield_optimizer/issues/new" +
    `?template=bug_report.yml&title=${encodeURIComponent("Bug: ")}`;
  /// Well under the ~8 KB GitHub accepts in a URL. Past it the form opens with
  /// Diagnostics empty and the dialog asks for a paste instead.
  const PREFILL_LIMIT = 6000;

  /// `diagnostics` is the field id in .github/ISSUE_TEMPLATE/bug_report.yml;
  /// issue forms prefill a field from the query parameter of the same id.
  /// The description goes in `what-happened` when it fits beside the bundle.
  function issueUrl(bundle: string, note: string): { url: string; prefilled: boolean } {
    const what = note.trim() ? `&what-happened=${encodeURIComponent(note.trim())}` : "";
    if (bundle) {
      const diagnostics = `&diagnostics=${encodeURIComponent(bundle)}`;
      for (const url of [`${ISSUE_BASE}${what}${diagnostics}`, `${ISSUE_BASE}${diagnostics}`]) {
        if (url.length <= PREFILL_LIMIT) return { url, prefilled: true };
      }
    }
    const url = `${ISSUE_BASE}${what}`;
    return { url: url.length <= PREFILL_LIMIT ? url : ISSUE_BASE, prefilled: false };
  }

  function openIssue() {
    const { url, prefilled } = issueUrl(bugBusy ? "" : bugBundle, bugNote);
    if (!prefilled) {
      bugMessage = bugBundle
        ? "The diagnostics are too long to prefill. Click Copy, then paste them into the Diagnostics field on GitHub."
        : "Paste the diagnostics into the Diagnostics field on GitHub once they have been collected.";
    }
    void openUrl(url);
  }

  let bugOpen = $state(false);
  /// What the user wrote. Kept when the dialog closes, so an accidental
  /// Escape doesn't lose it; cleared once it has been sent.
  let bugNote = $state("");
  const BUG_NOTE_MAX = 4000;
  const bugNoteNearLimit = $derived(bugNote.length > BUG_NOTE_MAX - 400);
  let bugSending = $state(false);
  let bugSent = $state<{ reportId: number | null; shortId: string } | null>(null);
  let bugSendError = $state("");
  /// A build without an endpoint can't send; GitHub is the only way out.
  const canSendBug = $derived(telemetry?.available !== false);

  async function sendBugReport() {
    if (bugSending || !bugNote.trim() || !canSendBug) return;
    bugSending = true;
    bugSendError = "";
    bugSent = null;
    sentIdCopied = false;
    try {
      const result = await api.sendBugReport(bugNote);
      bugSent = { reportId: result.report_id ?? null, shortId: formatSupportId(result.support_id) };
      bugNote = "";
    } catch (e) {
      bugSendError = String(e);
    } finally {
      bugSending = false;
    }
  }

  let sentIdCopied = $state(false);
  async function copySentId(id: string) {
    try {
      await navigator.clipboard.writeText(id);
      sentIdCopied = true;
    } catch (e) {
      bugMessage = `Couldn't reach the clipboard (${e}). Your Support ID is ${id}.`;
    }
  }
  let bugBundle = $state("");
  let bugBusy = $state(false);
  let bugMessage = $state("");
  let bugCopied = $state(false);
  let debugLogging = $state(false);
  let logPath = $state("");

  /// The device the user is looking at, if they are looking at one. Its
  /// properties are usually the whole answer to "why won't this open?".
  const currentSerial = $derived.by(() => {
    const match = /^\/devices\/([^/]+)/.exec($page.url.pathname);
    return match ? decodeURIComponent(match[1]) : null;
  });

  async function openBugReport() {
    bugOpen = true;
    bugBusy = true;
    bugCopied = false;
    supportCopied = false;
    sentIdCopied = false;
    bugSent = null;
    bugSendError = "";
    void loadReports();
    bugMessage = "";
    bugBundle = "";
    try {
      const [bundle, debug, dir] = await Promise.all([
        api.collectDiagnostics(currentSerial),
        api.getDebugLogging(),
        api.logDirPath(),
      ]);
      bugBundle = bundle;
      debugLogging = debug;
      logPath = dir;
    } catch (e) {
      bugMessage = String(e);
    } finally {
      bugBusy = false;
    }
  }

  async function toggleDebugLogging(e: Event) {
    const wanted = (e.currentTarget as HTMLInputElement).checked;
    try {
      // Believe the backend, not the click: a failed reload must not leave
      // the checkbox claiming a level that isn't running.
      debugLogging = await api.setDebugLogging(wanted);
    } catch (err) {
      bugMessage = String(err);
      debugLogging = await api.getDebugLogging().catch(() => debugLogging);
    }
    setBreadcrumbsEnabled(debugLogging);
  }

  async function copyBugBundle() {
    try {
      await navigator.clipboard.writeText(bugBundle);
      bugCopied = true;
    } catch (e) {
      // Clipboard access can be refused; the textarea is still selectable.
      bugMessage = `Couldn't reach the clipboard (${e}) — select the text above and copy it.`;
    }
  }

  async function openLogsFolder() {
    try {
      await api.openLogDir();
    } catch (e) {
      bugMessage = String(e);
    }
  }

</script>

<div class="app">
  <header>
    <div class="brand">
      <BrandMark size={22} />
      <span class="title">ATV Optimizer</span>
      {#if currentVersion}
        <button
          class="version"
          onclick={openHistory}
          aria-label={`v${currentVersion} — what's new`}
          data-tip="What's new"
          data-tip-side="bottom"
        >
          v{currentVersion}
        </button>
      {:else}
        <span class="version">v2</span>
      {/if}
      <!-- Not gated on the GitHub API call: the updater is its own source, and
           a slow or failed API read must never hide Restart. -->
      {#if pendingUpdate}
        {#if updateInstalled}
          <button
            class="update-badge installed"
            onclick={restartApp}
            disabled={restarting}
            title="Relaunch to finish updating"
          >
            {#if restartFailed}
              Quit and reopen the app to finish
            {:else}
              Update installed — Restart now <Icon name="restart_alt" size={16} />
            {/if}
          </button>
        {:else if updateBusy}
          <span class="update-badge updating" role="status">{updateProgress}</span>
        {:else}
          {#if updateProgress}
            <span class="update-badge failed" role="status">{updateProgress}</span>
          {/if}
          <button class="update-badge" onclick={openNotes} title="See what changed, then install">
            Update now → v{pendingVersion}
          </button>
        {/if}
      {/if}
      {#if update && rollingOut}
        <!-- Not a button: there is nothing useful to click yet. -->
        <span
          class="update-badge rolling"
          data-tip={updateChannel === "flatpak"
            ? "Run flatpak update, or download the new .flatpak from Releases"
            : updateChannel === "package"
              ? "Update the package with your package manager once it carries this version"
              : "The in-app updater will offer it within a few minutes"}
          data-tip-side="bottom"
        >
          {updatesElsewhere ? `v${update.latest} available` : `v${update.latest} rolling out`}
        </span>
      {/if}
    </div>
    <div class="header-right">
      <nav>
        <a href="/" class:active={$page.url.pathname === "/"}>Devices</a>
        <a href="/snapshots" class:active={$page.url.pathname.startsWith("/snapshots")}>
          Snapshots
        </a>
        <a href="/catalog" class:active={$page.url.pathname.startsWith("/catalog")}>Catalog</a>
      </nav>
      <div class="header-tools">
        <button
          class="bug-btn"
          onclick={openBugReport}
          aria-label="Report a bug"
          data-tip="Report a bug"
          data-tip-side="bottom"
        >
          <Icon name="bug_report" size={18} />
        </button>
        <a
          href="/settings"
          class="icon-link"
          class:active={$page.url.pathname.startsWith("/settings")}
          aria-label="Settings"
          data-tip="Settings"
          data-tip-side="bottom"
        >
          <Icon name="settings" size={18} />
        </a>
      </div>
      <ThemeToggle />
    </div>
  </header>
  <main>
    {#if reports.noticeOpen}
      <div class="telemetry-notice" role="status">
        <Icon name="info" size={18} />
        <span>
          {telemetryNotice} Turn it off any time in Settings (the gear icon above).
        </span>
        <span class="telemetry-notice-actions">
          <button onclick={reviewTelemetry}>Change setting</button>
          <button class="primary" onclick={dismissReportsNotice}>Got it</button>
        </span>
      </div>
    {/if}
    {@render children?.()}
  </main>
  <ContextMenu />
  <footer>
    <button class="kofi" onclick={() => openUrl("https://ko-fi.com/bryanroscoe")}>
      <Icon name="local_cafe" size={16} /> Enjoying ATV Optimizer? Support it on Ko-fi
    </button>
  </footer>
</div>

<svelte:window onkeydown={onKeydown} />

{#if notesOpen && pendingUpdate}
  <div class="notes-backdrop" role="presentation" onclick={() => (notesOpen = false)}></div>
  <div
    class="notes-dialog"
    role="dialog"
    aria-modal="true"
    aria-labelledby="notes-title"
    use:dialogFocus={{ onClose: () => (notesOpen = false) }}
  >
    <h2 id="notes-title">What's new in v{pendingVersion}</h2>
    {#if currentVersion}
      <p class="notes-current muted">You're on v{currentVersion}.</p>
    {/if}
    <div class="notes-body">
      {#if releaseNotes.length === 0}
        <p class="muted">
          This release didn't come with notes. The release history on GitHub has
          the details.
        </p>
      {:else}
        <ReleaseNotes blocks={releaseNotes} />
      {/if}
    </div>
    <div class="notes-actions">
      <button class="notes-history" onclick={() => openUrl(RELEASES_PAGE)}>
        All releases <Icon name="open_in_new" size={14} />
      </button>
      <span class="spacer"></span>
      <button onclick={() => (notesOpen = false)}>Not now</button>
      <button class="primary" onclick={installFromNotes}>Install v{pendingVersion}</button>
    </div>
  </div>
{:else if historyOpen}
  <div class="notes-backdrop" role="presentation" onclick={closeHistory}></div>
  <div
    class="notes-dialog"
    role="dialog"
    aria-modal="true"
    aria-labelledby="notes-title"
    use:dialogFocus={{ onClose: closeHistory }}
  >
    {#if arrived}
      <h2 id="notes-title">Updated to v{currentVersion}</h2>
      <p class="notes-current muted">Here's what changed.</p>
    {:else}
      <h2 id="notes-title">What's new</h2>
      {#if currentVersion}
        <p class="notes-current muted">You're on v{currentVersion}.</p>
      {/if}
    {/if}
    <div class="notes-body">
      {#if history.length === 0}
        <p class="muted">
          This build doesn't carry its release notes. The release history on GitHub
          has the details.
        </p>
      {:else}
        {#each history as entry, i (entry.version)}
          <details class="release" open={i === 0} data-version={entry.version}>
            <summary>
              <span class="release-version">v{entry.version}</span>
              {#if entry.date}<span class="release-date muted">{entry.date}</span>{/if}
              {#if entry.version === currentVersion}<span class="release-current">Installed</span>{/if}
            </summary>
            {#if entry.blocks.length === 0}
              <p class="muted">No notes for this release.</p>
            {:else}
              <ReleaseNotes blocks={entry.blocks} />
            {/if}
          </details>
        {/each}
      {/if}
    </div>
    <div class="notes-actions">
      <button class="notes-history" onclick={() => openUrl(RELEASES_PAGE)}>
        See all releases on GitHub <Icon name="open_in_new" size={14} />
      </button>
      <span class="spacer"></span>
      <button class="primary" onclick={closeHistory}>{arrived ? "Got it" : "Close"}</button>
    </div>
  </div>
{/if}

{#if restartPromptOpen}
  <div class="notes-backdrop" role="presentation" onclick={() => (restartPromptOpen = false)}></div>
  <div
    class="notes-dialog restart-dialog"
    role="dialog"
    aria-modal="true"
    aria-labelledby="restart-title"
    use:dialogFocus={{ onClose: () => (restartPromptOpen = false) }}
  >
    <h2 id="restart-title">Update installed</h2>
    {#if restartFailed}
      <p class="notes-current" role="alert">
        The app couldn't restart itself. Quit and reopen the app to finish updating to
        v{pendingVersion}.
      </p>
    {:else}
      <p class="notes-current">
        v{pendingVersion} is ready. Restart now to start using it, or keep working and it
        will start the next time you open the app.
      </p>
    {/if}
    <div class="notes-actions">
      <span class="spacer"></span>
      {#if restartFailed}
        <button class="primary" onclick={() => (restartPromptOpen = false)}>OK</button>
      {:else}
        <button onclick={() => (restartPromptOpen = false)}>Later</button>
        <button class="primary" onclick={restartApp} disabled={restarting}>
          {restarting ? "Restarting…" : "Restart now"}
        </button>
      {/if}
    </div>
  </div>
{/if}

{#if bugOpen}
  <div class="notes-backdrop" role="presentation" onclick={() => (bugOpen = false)}></div>
  <div
    class="notes-dialog bug-dialog"
    role="dialog"
    aria-modal="true"
    aria-labelledby="bug-title"
    use:dialogFocus={{ onClose: () => (bugOpen = false) }}
  >
    <h2 id="bug-title">Report a bug</h2>
    <label class="bug-note-label" for="bug-note">What went wrong?</label>
    <textarea
      id="bug-note"
      class="bug-note"
      rows="4"
      maxlength={BUG_NOTE_MAX}
      bind:value={bugNote}
      placeholder="What you did, what you expected, and what happened instead"
      aria-describedby="bug-send-consent"
    ></textarea>
    <!-- Always rendered, so the first count near the limit is announced. -->
    <p class="bug-count muted" class:idle={!bugNoteNearLimit} aria-live="polite">
      {#if bugNoteNearLimit}
        {bugNote.length.toLocaleString()} / {BUG_NOTE_MAX.toLocaleString()} characters
      {/if}
    </p>
    {#if canSendBug}
      <p id="bug-send-consent" class="bug-prose muted">
        Send to developer shares your description, a summary of this computer and its TVs, and
        the app's recent log, all redacted.
      </p>
      <div class="bug-reports-help">
        <HelpDetails label="What's removed before sending">
          <p>
            Addresses, serial numbers, the names of your TVs the app knows, your user name and
            file paths are removed from everything sent, including your description. The report is
            labeled with your Support ID, kept for 30 days, and goes to the app's developer even if
            anonymous reports are off.
          </p>
          <p>Open GitHub issue instead opens a public form you review and submit yourself.</p>
        </HelpDetails>
      </div>
    {:else}
      <p id="bug-send-consent" class="bug-prose muted">
        Sending to the developer isn't available in this build. Open a GitHub issue instead.
      </p>
    {/if}
    {#if bugSent}
      <div class="callout callout-ok bug-sent" role="status">
        <Icon name="check_circle" size={16} />
        <span>
          Sent{bugSent.reportId != null ? ` as report #${bugSent.reportId}` : ""}. Thank you.
          {#if bugSent.shortId}
            Your Support ID is <code class="mono">{bugSent.shortId}</code>.
          {/if}
        </span>
        {#if bugSent.shortId}
          <button class="callout-link" onclick={() => copySentId(bugSent!.shortId)}>
            {sentIdCopied ? "Copied" : "Copy ID"}
          </button>
        {/if}
      </div>
    {/if}
    {#if bugSendError}
      <p class="bug-error" role="alert">{bugSendError}</p>
    {/if}
    <label class="bug-toggle">
      <input type="checkbox" checked={debugLogging} onchange={toggleDebugLogging} />
      Debug logging
    </label>
    <div class="bug-reports-help">
      <HelpDetails label="What debug logging records">
        <p>
          While it's on, this session is also recorded (adb calls and the buttons you press) to
          <span class="mono">logs/sessions</span>. That recording stays on this computer and is never
          part of this report.
        </p>
      </HelpDetails>
    </div>
    <p class="bug-path muted mono">
      {logPath ? `Logs: ${logPath}` : "Logs: (no log folder)"}
    </p>
    <label class="bug-toggle telemetry-toggle">
      <input
        type="checkbox"
        checked={telemetry?.enabled ?? false}
        disabled={!telemetry?.available || !!telemetry?.test_build}
        onchange={toggleTelemetry}
      />
      {TOGGLE_LABEL}
    </label>
    {#if telemetry && !telemetry.available}
      <p class="bug-prose muted" data-bug-reports-note>This build doesn't send reports.</p>
    {:else if telemetry?.test_build}
      <p class="bug-prose muted" data-bug-reports-note>
        Test build {telemetry.test_build}: anonymous usage reports are always off.
      </p>
    {:else}
      <!-- The same disclosure Settings gives next to the same switch. -->
      <div class="bug-reports-help" data-bug-reports-note>
        <HelpDetails label="What reports contain">
          <p>{NOTICE_TEXT}</p>
          <p>Turning this off stops sending at once and discards anything not yet sent.</p>
        </HelpDetails>
      </div>
    {/if}
    <div class="bug-support">
      {#if supportId}
        <span>Support ID <code class="mono">{supportId}</code></span>
        <button class="bug-inline" onclick={copySupportId}>
          <Icon name="content_copy" size={14} /> {supportCopied ? "Copied" : "Copy ID"}
        </button>
        <span class="muted">
          {telemetry?.test_build
            ? "Quote it in the issue so the developer can find the logs you send."
            : "Quote it in the issue so the developer can find your reports."}
        </span>
      {:else}
        <span class="muted">
          {telemetry?.available === false
            ? "No Support ID: this build doesn't send reports."
            : "No Support ID while reports are off."}
        </span>
      {/if}
      <button class="bug-inline link" onclick={openSettingsFromBug}>
        Send logs and more in Settings
      </button>
    </div>
    <p class="bug-prose muted">
      For GitHub: Open GitHub issue fills these diagnostics into a new issue. Nothing is posted
      until you submit it there.
    </p>
    <textarea
      class="bug-bundle mono"
      readonly
      aria-label="Diagnostics"
      value={bugBusy ? "Collecting…" : bugBundle}
    ></textarea>
    <div class="bug-tools">
      <button onclick={copyBugBundle} disabled={bugBusy || !bugBundle}>
        <Icon name="content_copy" size={14} /> {bugCopied ? "Copied" : "Copy"}
      </button>
      <button onclick={openLogsFolder}>
        <Icon name="folder_open" size={14} /> Open logs folder
      </button>
    </div>
    {#if bugMessage}
      <p class="bug-message muted">{bugMessage}</p>
    {/if}
    <div class="notes-actions bug-actions">
      <button onclick={() => (bugOpen = false)}>Close</button>
      <span class="spacer"></span>
      <button onclick={openIssue}>
        Open GitHub issue <Icon name="open_in_new" size={14} />
      </button>
      {#if canSendBug}
        <button
          class="primary"
          onclick={sendBugReport}
          disabled={bugSending || !bugNote.trim()}
          title={bugNote.trim() ? undefined : "Describe the problem first"}
        >
          <Icon name="upload" size={14} /> {bugSending ? "Sending…" : "Send to developer"}
        </button>
      {/if}
    </div>
  </div>
{/if}

<style>
  .telemetry-notice {
    display: flex;
    flex-wrap: wrap;
    gap: 0.6rem;
    align-items: center;
    margin: 0 0 0.8rem;
    padding: 0.6rem 0.9rem;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-sm);
    background: var(--bg-surface);
    font-size: 0.88rem;
  }
  .telemetry-notice > span:first-of-type {
    flex: 1 1 24rem;
  }
  .telemetry-notice-actions {
    display: flex;
    gap: 0.5rem;
  }
  .app {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    grid-template-rows: auto 1fr auto;
    min-height: 100vh;
  }
  header {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 0.6rem 1.4rem;
    padding: 0.8rem 1.5rem;
    border-bottom: 1px solid var(--border);
    background: var(--bg-surface);
  }
  .brand {
    display: flex;
    align-items: center;
    gap: 0.6rem;
    font-weight: 600;
    white-space: nowrap;
  }
  .title {
    font-size: 1.05rem;
  }
  .version {
    color: var(--fg-muted);
    font-weight: 500;
    font-size: 0.9rem;
    font-family: var(--mono);
  }
  button.version {
    background: none;
    border: none;
    padding: 0;
    cursor: pointer;
  }
  button.version:hover {
    color: var(--fg-primary);
    text-decoration: underline;
  }

  .notes-backdrop {
    position: fixed;
    inset: 0;
    background: var(--scrim);
    z-index: 10;
  }
  .notes-dialog {
    position: fixed;
    z-index: 11;
    top: 50%;
    left: 50%;
    transform: translate(-50%, -50%);
    width: min(38rem, calc(100vw - 3rem));
    max-height: min(34rem, calc(100vh - 4rem));
    display: flex;
    flex-direction: column;
    gap: 0.5rem;
    padding: 1.25rem;
    background: var(--bg-surface);
    border: 1px solid var(--border);
    border-radius: var(--radius-xl);
    box-shadow: var(--shadow-modal);
  }
  .notes-dialog h2 {
    margin: 0;
    font-size: 1.1rem;
  }
  .notes-current {
    margin: 0;
    font-size: 0.85rem;
  }
  .notes-body {
    overflow-y: auto;
    padding-right: 0.25rem;
    line-height: 1.5;
  }
  .notes-body p {
    margin: 0 0 0.4rem;
  }
  .release {
    border-bottom: 1px solid var(--border);
    padding: 0.5rem 0;
  }
  .release:last-child {
    border-bottom: none;
  }
  .release summary {
    display: flex;
    align-items: baseline;
    gap: 0.6rem;
    cursor: pointer;
    padding: 0.15rem 0 0.4rem;
  }
  .release-version {
    font-weight: 600;
    font-family: var(--mono);
  }
  .release-date {
    font-size: 0.85rem;
  }
  .release-current {
    font-size: 0.75rem;
    color: var(--accent);
  }
  .notes-actions {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    padding-top: 0.25rem;
    border-top: 1px solid var(--border);
  }
  .notes-actions .spacer {
    flex: 1;
  }
  .notes-history {
    font-size: 0.85rem;
  }
  /* Same shell as the release-notes dialog above; only the body differs. */
  .bug-toggle {
    display: flex;
    align-items: center;
    gap: 0.4rem;
    font-size: 0.88rem;
    cursor: pointer;
  }
  .bug-toggle input {
    accent-color: var(--accent-strong);
    cursor: pointer;
  }
  .bug-reports-help :global(.help-details) {
    margin: 0;
  }
  .bug-path {
    margin: 0;
    font-size: 0.76rem;
    word-break: break-all;
  }
  /* Taller than the notes dialog: it carries more controls, and the
     diagnostics box is the part that gives way on a short window, so the
     actions row is never pushed out of the dialog. */
  .bug-dialog {
    max-height: min(46rem, calc(100vh - 2rem));
    overflow-y: auto;
  }
  .bug-prose {
    margin: 0;
    font-size: 0.76rem;
    line-height: 1.45;
  }
  .bug-tools {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem;
  }
  /* On a short window the dialog scrolls and the actions stay in view. */
  .bug-actions {
    flex-wrap: wrap;
    position: sticky;
    bottom: -1.25rem;
    margin-bottom: -1.25rem;
    padding-bottom: 1.25rem;
    background: var(--bg-surface);
  }
  .bug-actions button {
    white-space: nowrap;
  }
  .bug-note-label {
    font-size: 0.88rem;
    font-weight: 600;
  }
  .bug-note {
    min-height: 5rem;
    resize: vertical;
    font: inherit;
    font-size: 0.88rem;
    line-height: 1.45;
  }
  .bug-count {
    margin: 0;
    font-size: 0.76rem;
    text-align: right;
  }
  /* Out of the flex flow while empty, so it adds no gap. */
  .bug-count.idle {
    position: absolute;
  }
  .bug-sent {
    align-items: center;
  }
  .bug-error {
    margin: 0;
    font-size: 0.8rem;
    color: var(--danger-text);
  }
  .bug-bundle {
    flex: 1;
    min-height: 7rem;
    resize: vertical;
    font-size: 0.76rem;
    line-height: 1.45;
    white-space: pre;
    overflow: auto;
  }
  .bug-message {
    margin: 0;
    font-size: 0.8rem;
  }
  .bug-support {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.3rem 0.6rem;
    font-size: 0.8rem;
  }
  .bug-support code {
    font-size: 0.85rem;
    font-weight: 600;
    letter-spacing: 0.04em;
  }
  .bug-inline {
    font-size: 0.78rem;
    padding: 0.15rem 0.5rem;
  }
  .bug-inline.link {
    margin-left: auto;
    padding: 0;
    border: none;
    background: none;
    color: var(--accent);
  }
  .bug-inline.link:hover {
    text-decoration: underline;
  }
  .bug-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    padding: 0.3rem;
    color: var(--fg-secondary);
  }
  .bug-btn:hover {
    color: var(--fg-primary);
  }
  .update-badge {
    display: inline-flex;
    align-items: center;
    gap: 0.3rem;
    margin-left: 0.6rem;
    padding: 0.15rem 0.6rem;
    border: 1px solid var(--accent);
    border-radius: var(--radius-pill);
    background: var(--accent-surface, transparent);
    color: var(--accent);
    font-size: 0.78rem;
    font-weight: 600;
    cursor: pointer;
    white-space: nowrap;
  }
  .update-badge:hover {
    background: var(--accent-strong);
    color: var(--accent-ink);
  }
  .update-badge.updating {
    cursor: default;
    opacity: 0.8;
  }
  .update-badge.failed {
    cursor: default;
    white-space: normal;
    border-color: var(--danger);
    color: var(--danger);
    background: transparent;
  }
  /* Muted and inert: it is news, not an action. */
  .update-badge.rolling {
    cursor: default;
    border-color: var(--border);
    background: var(--bg-muted);
    color: var(--fg-muted);
    font-weight: 500;
  }
  .update-badge.installed {
    background: var(--accent-strong);
    color: var(--accent-ink);
  }
  .update-badge.installed:hover {
    background: var(--accent-strong-hover);
  }
  .header-right {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 1.4rem;
  }
  .header-tools {
    display: flex;
    align-items: center;
    gap: 0.5rem;
  }
  nav {
    display: flex;
    align-items: center;
    gap: 1.2rem;
  }
  nav a {
    color: var(--fg-secondary);
    font-size: 0.92rem;
    padding: 0.3rem 0.5rem;
    border-radius: var(--radius-sm);
  }
  nav a.active {
    color: var(--accent);
    background: var(--bg-nav-active);
  }
  /* Same chrome as the bug button beside it, so the two read as a pair. */
  .icon-link {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    padding: 0.3rem;
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    background: var(--bg-button);
    color: var(--fg-secondary);
  }
  .icon-link:hover {
    color: var(--fg-primary);
    background: var(--bg-button-hover);
    text-decoration: none;
  }
  .icon-link.active {
    color: var(--accent);
    border-color: color-mix(in srgb, var(--accent) 35%, transparent);
    background: var(--bg-nav-active);
  }
  main {
    padding: 1.5rem;
    max-width: 1100px;
    width: 100%;
    /* A grid item's min-width is its content's, so without this (and the
       grid's minmax column) one wide child widened the page past the window
       and clipped its right edge instead of letting that child scroll. */
    min-width: 0;
    margin: 0 auto;
  }
  footer {
    padding: 0.8rem 1.5rem;
    border-top: 1px solid var(--border);
    font-size: 0.82rem;
    text-align: center;
  }
  /* Link-styled button: external URLs must go through the opener plugin
     (a plain <a target="_blank"> doesn't reach the system browser in Tauri). */
  .kofi {
    display: inline-flex;
    align-items: center;
    gap: 0.4rem;
    background: none;
    border: none;
    padding: 0;
    font-size: inherit;
    color: var(--fg-muted);
    cursor: pointer;
  }
  .kofi:hover {
    color: var(--fg-primary);
    text-decoration: underline;
  }
</style>
