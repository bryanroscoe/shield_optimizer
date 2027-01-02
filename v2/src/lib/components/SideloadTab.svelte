<script lang="ts">
  import HelpDetails from "$lib/components/HelpDetails.svelte";
  import { onDestroy, onMount } from "svelte";
  import Icon from "$lib/components/Icon.svelte";
  import { open as openDialog } from "@tauri-apps/plugin-dialog";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { api } from "$lib/api";
  import sideloadCatalog from "$lib/sideload-catalog.json";
  import type {
    ApkInspection,
    CompanionInstallResult,
    CompanionReadiness,
    DiscoveredApk,
  } from "$lib/types";

  let { serial, deviceLabel = "" }: { serial: string; deviceLabel?: string } = $props();

  /// Path of the APK currently installing (null when idle) — per-path so a
  /// multi-APK list only shows the spinner on the row actually installing.
  let sideloadBusy = $state<string | null>(null);
  let sideloadResult = $state<string>("");
  let sideloadHint = $state<string | null>(null);
  /// Path the current install result belongs to (so it renders under that
  /// row), whether it succeeded, and the raw adb output for the details line.
  let sideloadResultPath = $state<string | null>(null);
  let sideloadOk = $state(false);
  // A remembered folder is only a string from a previous explicit selection.
  // Keep it separate from the folder backing the currently displayed results
  // so mounting this tab never probes a stale or removable-volume path.
  let savedFolder = $state<string | null>(null);
  let discoveredApks = $state<DiscoveredApk[]>([]);
  let discoveredFolder = $state<string | null>(null);
  let discoveryBusy = $state(false);
  let scanError = $state("");
  /// package id → state, for the discovered APKs, so each row can say whether
  /// it's already installed on this device.
  let apkInstallState = $state<Record<string, "enabled" | "disabled" | "missing">>({});

  /// Board 11.9 draws a drop target. HTML5 drag events never carry a real
  /// path in a webview, so this uses Tauri's own drag-drop stream, which does.
  /// It is a no-op outside the app shell (the screenshot pipeline runs in a
  /// plain browser), so the pane simply never highlights there.
  let dragging = $state(false);
  let dropError = $state("");
  /// A dropped APK is staged, never installed: the gesture is easy to make by
  /// accident and an install is impossible to take back, so you see what the
  /// file is before anything reaches the device.
  let staged = $state<ApkInspection | null>(null);
  let staging = $state(false);

  // On-TV companion APK status, SHA-256 verification, and one-tap push/launch.
  let companionStatus = $state<CompanionReadiness | null>(null);
  let companionLoading = $state(false);
  let companionBusy = $state<"idle" | "installing" | "launching">("idle");
  let companionSha256 = $state("");
  // Whether the last install compared the APK with a checksum the person entered.
  let companionShaCompared = $state(false);
  let companionResult = $state<CompanionInstallResult | null>(null);
  let companionNotice = $state("");
  let companionNoticeOk = $state(false);
  let companionRequest = 0;

  async function refreshCompanionStatus() {
    const req = ++companionRequest;
    companionStatus = null;
    if (!serial) {
      companionLoading = false;
      return;
    }
    const targetSerial = serial;
    companionLoading = true;
    try {
      const status = await api.companionStatus(targetSerial);
      if (!destroyed && req === companionRequest && serial === targetSerial) {
        companionStatus = status;
      }
    } catch {
      if (!destroyed && req === companionRequest) companionStatus = null;
    } finally {
      if (!destroyed && req === companionRequest) companionLoading = false;
    }
  }

  $effect(() => {
    void serial;
    companionResult = null;
    companionNotice = "";
    companionNoticeOk = false;
    void refreshCompanionStatus();
  });

  async function pickAndInstallCompanionApk() {
    if (companionBusy !== "idle" || sideloadBusy !== null) return;
    const targetSerial = serial;
    const request = companionRequest;
    if (!targetSerial) return;
    companionBusy = "installing";
    companionResult = null;
    companionNotice = "";
    companionNoticeOk = false;
    try {
      const selected = await openDialog({
        multiple: false,
        directory: false,
        filters: [{ name: "ATV Optimizer TV Companion APK", extensions: ["apk"] }],
      });
      if (!selected || Array.isArray(selected) || destroyed || request !== companionRequest ||
          targetSerial !== serial || sideloadBusy !== null) return;
      const expected = companionSha256.trim() || undefined;
      const res = await api.installCompanionApk(targetSerial, selected, expected, true);
      if (!destroyed && serial === targetSerial) {
        companionResult = res;
        companionShaCompared = expected !== undefined;
        companionNotice = res.message;
        companionNoticeOk = res.ok;
        if (res.installed) await refreshCompanionStatus();
      }
    } catch (e) {
      if (!destroyed && serial === targetSerial) {
        companionNotice = String(e);
        companionNoticeOk = false;
      }
    } finally {
      if (!destroyed) companionBusy = "idle";
    }
  }

  async function launchCompanionOnTv() {
    if (companionBusy !== "idle" || !serial) return;
    const targetSerial = serial;
    companionBusy = "launching";
    companionNotice = "";
    companionNoticeOk = false;
    try {
      const res = await api.launchCompanionOnTv(targetSerial);
      if (!destroyed && serial === targetSerial) {
        companionNotice = res.message;
        companionNoticeOk = res.ok;
      }
    } catch (e) {
      if (!destroyed && serial === targetSerial) {
        companionNotice = String(e);
        companionNoticeOk = false;
      }
    } finally {
      if (!destroyed) companionBusy = "idle";
    }
  }

  async function stageApk(path: string) {
    staging = true;
    staged = null;
    try {
      staged = await api.inspectApk(serial, path);
    } catch (e) {
      dropError = `Couldn't read that APK: ${e}`;
    } finally {
      staging = false;
    }
  }
  let unlistenDrop: (() => void) | null = null;
  let destroyed = false;
  // Every opened tab stays mounted, hidden, and the webview's drop stream is
  // window-wide — without this a file dropped on Files would also be staged here.
  let rootEl = $state<HTMLElement | undefined>(undefined);

  function isShowing(): boolean {
    return !!rootEl && rootEl.closest("[hidden]") === null;
  }

  onMount(async () => {
    try {
      const { getCurrentWebview } = await import("@tauri-apps/api/webview");
      const unlisten = await getCurrentWebview().onDragDropEvent((event) => {
        if (!isShowing()) {
          dragging = false;
          return;
        }
        // `enter` carries paths too; only a real drop may stage anything, or
        // hovering a file over the window would query the TV.
        if (event.payload.type === "enter" || event.payload.type === "over") {
          dragging = true;
          return;
        }
        if (event.payload.type === "leave") {
          dragging = false;
          return;
        }
        dragging = false;
        const apks = event.payload.paths.filter((path) => path.toLowerCase().endsWith(".apk"));
        if (apks.length === 0) {
          dropError = "That isn't an .apk file. Drop an APK, or click Pick file…";
          return;
        }
        if (apks.length > 1) {
          // Installing several in one gesture would hide which one failed.
          dropError = `Dropped ${apks.length} APKs. Drop one at a time.`;
          return;
        }
        dropError = "";
        void stageApk(apks[0]);
      });
      // Destroyed while the listener was being registered: nothing would
      // ever unlisten it, and a later drop would act for a gone device.
      if (destroyed) unlisten();
      else unlistenDrop = unlisten;
    } catch {
      /* not running inside the app shell — no drop target, everything else works */
    }
  });

  onDestroy(() => {
    destroyed = true;
    unlistenDrop?.();
  });

  /// Storage can be unavailable or full; the folder still works this session.
  function rememberFolder(folder: string) {
    try {
      localStorage.setItem("shieldopt.lastApkFolder", folder);
    } catch {
      /* not remembered for next time */
    }
  }

  async function pickAndInstallApk() {
    const selected = await openDialog({
      multiple: false,
      directory: false,
      filters: [{ name: "Android Packages", extensions: ["apk"] }],
    });
    if (!selected || Array.isArray(selected)) return;
    // Remember the folder the user picked from so we can show the
    // surrounding APKs as a quick-pick list.
    const lastSep = Math.max(selected.lastIndexOf("/"), selected.lastIndexOf("\\"));
    if (lastSep > 0) {
      const folder = selected.slice(0, lastSep);
      rememberFolder(folder);
      savedFolder = folder;
      await scanApkFolder(folder, "selected");
    }
    await installApkPath(selected);
  }

  async function pickApkFolder() {
    const picked = await openDialog({ multiple: false, directory: true });
    if (!picked || Array.isArray(picked)) return;
    rememberFolder(picked);
    savedFolder = picked;
    await scanApkFolder(picked, "selected");
  }

  async function scanApkFolder(folder: string, source: "saved" | "selected") {
    discoveryBusy = true;
    scanError = "";
    try {
      let apks: DiscoveredApk[];
      try {
        apks = await api.listApksInFolder(folder);
      } catch {
        scanError = source === "saved"
          ? "Couldn't scan the saved folder. It may be unavailable or permission was denied."
          : "Couldn't scan this folder. It may be unavailable or permission was denied.";
        return;
      }

      discoveredApks = apks;
      discoveredFolder = folder;
      apkInstallState = {};
      const pkgs = apks.map((a) => a.package).filter((p): p is string => !!p);
      if (pkgs.length) {
        try {
          apkInstallState = await api.packageStates(serial, pkgs);
        } catch {
          const folderLabel = source === "saved" ? "saved folder" : "selected folder";
          scanError = `APK files were read from the ${folderLabel}, but app status couldn't be checked on this TV.`;
        }
      }
    } finally {
      discoveryBusy = false;
    }
  }

  async function scanSavedFolder() {
    if (!savedFolder || discoveryBusy || sideloadBusy !== null) return;
    await scanApkFolder(savedFolder, "saved");
  }

  async function installApkPath(path: string) {
    sideloadBusy = path;
    sideloadResultPath = path;
    sideloadOk = false;
    sideloadResult = "";
    sideloadHint = null;
    try {
      const r = await api.installApk(serial, path, true);
      sideloadOk = r.ok;
      // Friendly summary; the raw adb output is kept for the details line.
      sideloadResult = r.ok
        ? "Installed."
        : installFailureSummary(r.message);
      sideloadHint = r.hint;
      if (r.ok) await refreshInstallState();
    } catch (e) {
      sideloadResult = String(e);
    } finally {
      sideloadBusy = null;
    }
  }

  /// Re-read whether the listed APKs are installed, so a row just installed
  /// reads INSTALLED and offers Reinstall.
  async function refreshInstallState() {
    const folder = discoveredFolder;
    const pkgs = discoveredApks.map((a) => a.package).filter((p): p is string => !!p);
    if (!pkgs.length) return;
    try {
      const states = await api.packageStates(serial, pkgs);
      if (discoveredFolder === folder) apkInstallState = states;
    } catch {
      /* keep the last known states; the install result above says what happened */
    }
  }

  /// Turn raw `adb install` failure output into a one-line summary. The full
  /// text still shows in the details line; this is the headline.
  function installFailureSummary(raw: string): string {
    const m = raw.match(/INSTALL_FAILED_[A-Z_]+|INSTALL_PARSE_FAILED[A-Z_]*/);
    if (m) {
      if (m[0].includes("ALREADY_EXISTS")) return "Already installed (same version).";
      if (m[0].includes("VERSION_DOWNGRADE")) return "A newer version is already installed.";
      if (m[0].includes("UPDATE_INCOMPATIBLE")) return "The installed copy is signed differently.";
      if (m[0].includes("NO_MATCHING_ABIS")) return "Wrong CPU architecture for this TV.";
      if (m[0].includes("OLDER_SDK")) return "Needs a newer Android version than this TV.";
      return `Install failed (${m[0]}).`;
    }
    return "Couldn't confirm the installation. Check installed apps before trying again.";
  }

  function formatBytes(n: number): string {
    if (n < 1024) return `${n} B`;
    if (n < 1024 * 1024) return `${(n / 1024).toFixed(1)} KB`;
    if (n < 1024 * 1024 * 1024) return `${(n / 1024 / 1024).toFixed(1)} MB`;
    return `${(n / 1024 / 1024 / 1024).toFixed(2)} GB`;
  }

  const ISSUES_URL = "https://github.com/bryanroscoe/shield_optimizer/issues/new";

  async function openDownloadPage(url: string) {
    try {
      await openUrl(url);
    } catch (e) {
      sideloadResult = `Open link failed: ${e}`;
    }
  }

  onMount(() => {
    const last = localStorage.getItem("shieldopt.lastApkFolder");
    if (last?.trim()) savedFolder = last;
  });
</script>

<div class="card" role="tabpanel" tabindex={0} id="tabpanel-sideload" aria-labelledby="tab-sideload" bind:this={rootEl}>
  <div class="card-header">
    <div class="header-title">
      <h2><Icon name="download" size={20} /> Install APK</h2>
      <p class="muted small mono header-sub">sideload to {deviceLabel || serial}</p>
    </div>
    <div class="header-actions">
      <button onclick={pickApkFolder} disabled={sideloadBusy !== null || discoveryBusy}>
        {discoveryBusy ? "Scanning…" : "Choose folder…"}
      </button>
      <button class="primary" onclick={pickAndInstallApk} disabled={sideloadBusy !== null || discoveryBusy}>
        {sideloadBusy !== null ? "Installing…" : "Pick file…"}
      </button>
    </div>
  </div>
  <HelpDetails label="Install help">
    <p class="muted small">
      Pick a file, drop one here, or choose a folder to list its APKs. The folder is remembered for
      next time; scanning only reads the files and checks which apps this TV already has.
    </p>
  </HelpDetails>

  <div class="sideload-layout">
    <div class="sideload-main">
  {#if dragging && (savedFolder || discoveredFolder || staged || staging)}
    <div class="drop-overlay" role="status">
      <span class="drop-label"><Icon name="upload" size={20} /> Drop to review</span>
    </div>
  {/if}
  {#if staging}
    <p class="muted">Reading that APK…</p>
  {:else if staged}
    {@const mismatch = staged.abi_compatible === false}
    <div class="staged-card" class:mismatch>
      <div class="staged-head">
        <span class="apk-icon" aria-hidden="true"><Icon name="android" size={18} /></span>
        <div class="staged-title">
          <div class="apk-name">{staged.name}</div>
          <div class="muted small mono">
            {staged.package ?? "package name unreadable"} · {formatBytes(staged.size_bytes)}
          </div>
        </div>
      </div>
      <dl class="staged-facts">
        <dt>Package</dt>
        <dd class="mono">{staged.package ?? "could not read the manifest"}</dd>
        <dt>Native code</dt>
        <dd class="mono">
          {#if staged.abis.length === 0}
            none (runs on any architecture)
          {:else}
            {staged.abis.join(", ")}
          {/if}
        </dd>
        <dt>This TV</dt>
        <dd class="mono">{staged.device_abis.length ? staged.device_abis.join(", ") : "not reported"}</dd>
        <dt>Already installed</dt>
        <dd class="mono">{staged.already_installed === true ? "yes, this would replace it" : staged.already_installed === false ? "no" : "unknown: couldn't ask the TV"}</dd>
      </dl>
      <!-- `abi_compatible` is null when we could not read one side. That is not
           a mismatch and must not be drawn as one. -->
      {#if mismatch}
        <div class="callout callout-warn">
          <Icon name="warning" size={16} />
          <span>
            This APK is built for {staged.abis.join(", ")}, but this TV reports
            {staged.device_abis.join(", ")}. It will probably fail to install, or
            install and crash on launch.
          </span>
        </div>
      {:else if staged.abi_compatible === null && staged.abis.length > 0}
        <div class="callout">
          <Icon name="info" size={16} />
          <span>
            The TV didn't report its processor type, so this APK couldn't be checked
            against it.
          </span>
        </div>
      {/if}
      <p class="muted small">
        Nothing is installed yet. This APK comes from outside the Play Store. Install
        it only if you trust the source.
      </p>
      <div class="staged-actions">
        <button
          class="primary"
          onclick={() => { const path = staged?.path; staged = null; if (path) void installApkPath(path); }}
          disabled={sideloadBusy !== null}
        >
          {staged.already_installed === true ? "Reinstall" : "Install"}{staged.package ? ` ${staged.package}` : ""}
        </button>
        <button onclick={() => (staged = null)} disabled={sideloadBusy !== null}>Cancel</button>
      </div>
    </div>
  {/if}
  {#if savedFolder}
    <!-- The board's watch-folder card: the path you scan, and the one control
         that changes it, on one line. -->
    <div class="saved-folder">
      <div class="saved-folder-head">
        <span class="folder-icon" aria-hidden="true"><Icon name="folder_open" size={18} /></span>
        <div class="saved-folder-path small">
          <strong>Watch folder</strong>
          <code>{savedFolder}</code>
        </div>
        <button
          class="small-action"
          onclick={scanSavedFolder}
          disabled={discoveryBusy || sideloadBusy !== null}
        >
          {discoveryBusy ? "Scanning…" : "Scan folder"}
        </button>
      </div>
    </div>
  {/if}

  {#if scanError}
    <div class="install-result bad" role="alert"><span><Icon name="close" size={16} /> {scanError}</span></div>
  {/if}
  {#if dropError}
    <div class="install-result bad drop-error" role="alert"><span><Icon name="close" size={16} /> {dropError}</span></div>
  {/if}

  {#if discoveredFolder && discoveredApks.length > 0}
    <p class="rail-label">Discovered APKs · {discoveredApks.length}</p>
    <div class="apk-folder muted small mono">{discoveredFolder}</div>
    <ul class="apk-list">
      {#each discoveredApks as apk (apk.path)}
        <li>
          <div class="apk-row">
            <span class="apk-icon" aria-hidden="true"><Icon name="android" size={18} /></span>
            <div class="apk-meta">
              <div class="apk-name">{apk.name}</div>
              <div class="muted small">
                {formatBytes(apk.size_bytes)}
                {#if apk.package}
                  · {apk.package}
                  {#if apkInstallState[apk.package] === "enabled"}
                    <span class="tag installed">INSTALLED</span>
                  {:else if apkInstallState[apk.package] === "disabled"}
                    <span class="tag disabled">INSTALLED (disabled)</span>
                  {/if}
                {/if}
              </div>
            </div>
            <button
              class="small-action primary"
              onclick={() => installApkPath(apk.path)}
              disabled={sideloadBusy !== null}
            >
              {sideloadBusy === apk.path
                ? "Installing…"
                : apk.package &&
                    (apkInstallState[apk.package] === "enabled" ||
                      apkInstallState[apk.package] === "disabled")
                  ? "Reinstall"
                  : "Install"}
            </button>
          </div>
          {#if sideloadResultPath === apk.path && sideloadResult}
            <div class="install-result" class:ok={sideloadOk} class:bad={!sideloadOk}>
              <span><Icon name={sideloadOk ? "check" : "close"} size={16} /> {sideloadResult}</span>
              {#if sideloadHint}<span class="muted small"> — {sideloadHint}</span>{/if}
            </div>
          {/if}
        </li>
      {/each}
    </ul>
  {:else if discoveredFolder}
    <p class="muted small">No <code>.apk</code> files in the scanned folder: {discoveredFolder}.</p>
  {:else if !savedFolder && !staged && !staging}
    <div class="sideload-empty" class:dragging>
      <Icon name="upload" size={28} />
      <strong>{dragging ? "Drop to review" : "Drop an .apk here"}</strong>
      <span class="small">Nothing installs until you confirm.</span>
    </div>
  {/if}

  {#if sideloadResult && !discoveredApks.some((a) => a.path === sideloadResultPath)}
    <div class="install-result" class:ok={sideloadOk} class:bad={!sideloadOk}>
      <span><Icon name={sideloadOk ? "check" : "close"} size={16} /> {sideloadResult}</span>
      {#if sideloadHint}<span class="muted small"> — {sideloadHint}</span>{/if}
    </div>
  {/if}

  <section class="companion-panel" aria-label="On-TV Companion APK">
    <div class="companion-head">
      <div class="companion-title-block">
        <div class="companion-title-row">
          <Icon name="tv" size={18} />
          <strong>TV companion (experimental)</strong>
          {#if companionStatus?.installed}
            <span class="tag installed">
              INSTALLED{companionStatus.version_name ? ` · v${companionStatus.version_name}` : ""}
            </span>
          {/if}
        </div>
        <p class="muted small companion-summary">
          {#if companionLoading}
            Checking companion status on {deviceLabel || serial}…
          {:else if companionStatus}
            {companionStatus.summary}
          {:else}
            Couldn't check the companion on this TV.
          {/if}
        </p>
      </div>
      <div class="companion-actions">
        <button
          class="primary"
          onclick={pickAndInstallCompanionApk}
          disabled={companionBusy !== "idle" || sideloadBusy !== null}
        >
          <Icon name="download" size={16} />
          {companionBusy === "installing"
            ? "Verifying & installing…"
            : companionStatus?.installed
              ? "Update companion on this TV…"
              : "Install companion on this TV…"}
        </button>
        {#if companionStatus?.can_launch}
          <button
            onclick={launchCompanionOnTv}
            disabled={companionBusy !== "idle" || sideloadBusy !== null}
          >
            <Icon name="play_arrow" size={16} />
            {companionBusy === "launching" ? "Opening…" : "Open on TV"}
          </button>
        {/if}
      </div>
    </div>

    <div class="companion-sha-row">
      <label class="muted small" for="companion-sha256">Expected SHA-256 (optional)</label>
      <input
        id="companion-sha256"
        type="text"
        class="mono companion-sha-input"
        placeholder="64-character hex checksum"
        bind:value={companionSha256}
        disabled={companionBusy !== "idle"}
      />
    </div>

    <HelpDetails label="About the TV companion">
      <p class="muted small">
        Use a trusted <code>tv-sideload</code> APK. The app checks the package name and compares
        SHA-256 only if you enter a checksum. The name alone doesn't verify the publisher.
        The companion needs local ADB on the TV. Fire OS blocks it.
      </p>
    </HelpDetails>

    {#if companionResult?.sha256}
      <p class="muted small mono companion-sha-out">
        {companionShaCompared ? "SHA-256 matches" : "SHA-256"}: {companionResult.sha256}
      </p>
    {/if}
    {#if companionNotice}
      <div class="install-result" class:ok={companionNoticeOk} class:bad={!companionNoticeOk} role="status">
        <span><Icon name={companionNoticeOk ? "check" : "close"} size={16} /> {companionNotice}</span>
        {#if companionResult?.hint}<span class="muted small"> — {companionResult.hint}</span>{/if}
      </div>
    {/if}
  </section>

    </div>

    <!-- The board gives the catalog a permanent rail rather than a disclosure.
         It is the answer to "what do I even install", so it should not be a
         thing you have to know to open. -->
    <aside class="sideload-rail">
      <p class="rail-label">Popular sideloads · {sideloadCatalog.length}</p>
      <ul class="catalog-list">
        {#each sideloadCatalog as entry (entry.package)}
          <li>
            <div class="catalog-text">
              <div class="apk-name">{entry.name}</div>
              <div class="muted small">{entry.description}</div>
              <div class="muted small mono catalog-pkg">{entry.package}</div>
            </div>
            {#if apkInstallState[entry.package] === "enabled"}
              <span class="tag installed">INSTALLED</span>
            {:else if apkInstallState[entry.package] === "disabled"}
              <span class="tag disabled">INSTALLED (disabled)</span>
            {/if}
            <!-- This opens a web page; it does not download or install
                 anything, so it carries no download glyph. -->
            <button
              class="catalog-get"
              onclick={() => openDownloadPage(entry.url)}
              title={`Open the official download page in your browser: ${entry.url}`}
              aria-label={`Open the official download page for ${entry.name}`}
            ><Icon name="open_in_new" size={16} /> <span>Get</span></button>
          </li>
        {/each}
      </ul>
      <p class="muted small rail-note">
        Official download pages. Download a file, then choose Pick file.
        <button class="link-button" onclick={() => openDownloadPage(ISSUES_URL)}>
          Suggest one on GitHub
        </button>
      </p>
    </aside>
  </div>
</div>

<style>
  /* Shared scoped utilities duplicated from the page; global rules
     (.muted, button, input) live in the layout and are inherited. */
  .header-actions {
    display: flex;
    gap: 0.8rem;
    align-items: center;
  }
  .header-title {
    display: flex;
    flex-direction: column;
    gap: 0.1rem;
    min-width: 0;
  }
  .header-title h2 {
    margin: 0;
  }
  .header-sub {
    margin: 0;
  }
  /* What you have on the left, what you could have on the right — board 11.9. */
  .sideload-layout {
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(0, 24rem);
    gap: 1.5rem;
    align-items: start;
    margin-top: 1rem;
  }
  .sideload-main,
  .sideload-rail {
    min-width: 0;
  }
  .sideload-main {
    position: relative;
  }
  .drop-overlay {
    position: absolute;
    inset: 0;
    z-index: 2;
    display: flex;
    flex-direction: column;
    align-items: center;
    border: 2px dashed var(--accent);
    border-radius: var(--radius-lg);
    background: color-mix(in srgb, var(--bg-surface) 88%, transparent);
    color: var(--fg-primary);
    font-weight: 500;
  }
  /* Centred in the pane, but held inside the visible band of the window: a
     long Discovered APKs list makes the pane taller than the window, and a
     plain centred label would sit below the fold while dragging. */
  .drop-label {
    position: sticky;
    top: 35vh;
    bottom: 35vh;
    margin-block: auto;
    display: inline-flex;
    align-items: center;
    gap: 0.5rem;
    padding: 0.5rem 0.75rem;
  }
  .rail-label {
    margin: 1rem 0 0.5rem;
    font-family: var(--mono);
    font-size: 0.72rem;
    text-transform: uppercase;
    letter-spacing: 0.08em;
    color: var(--fg-muted);
  }
  .sideload-rail .rail-label {
    margin-top: 0;
  }
  .rail-note {
    margin-top: 0.7rem;
  }
  /* Reads as the link it is, inside the sentence, rather than as a button
     parked under it. */
  .link-button {
    background: none;
    border: none;
    padding: 0;
    font: inherit;
    color: var(--accent);
    text-decoration: underline;
    cursor: pointer;
  }
  .saved-folder-head {
    display: flex;
    align-items: center;
    gap: 0.7rem;
  }
  .folder-icon {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex: none;
    width: 2.2rem;
    height: 2.2rem;
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    background: var(--bg-inset);
    color: var(--fg-muted);
  }
  .saved-folder-head .saved-folder-path {
    flex: 1;
    min-width: 0;
  }
  .apk-icon {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex: none;
    width: 2.2rem;
    height: 2.2rem;
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    background: var(--bg-inset);
    color: var(--ok);
  }
  .catalog-text {
    flex: 1;
    min-width: 0;
  }
  .catalog-pkg {
    overflow-wrap: anywhere;
  }
  /* A link out, not an install — the icon says "opens elsewhere", and the title says
     where from, because sideloading somebody else's build deserves a name. */
  .catalog-get {
    flex: none;
    display: inline-flex;
    align-items: center;
    gap: 0.3rem;
    padding: 0.25rem 0.5rem;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: none;
    color: var(--accent);
    font-size: 0.78rem;
    white-space: nowrap;
    cursor: pointer;
  }
  .catalog-get:hover {
    border-color: var(--border);
    background: var(--bg-button-hover);
  }

  .small {
    font-size: 0.82rem;
  }
  .mono {
    font-family: var(--mono);
  }
  .small-action {
    padding: 0.2rem 0.6rem;
    font-size: 0.78rem;
  }
  .tag {
    font-size: 0.7rem;
    padding: 0.15rem 0.5rem;
    border-radius: var(--radius-sm);
    letter-spacing: 0.04em;
  }
  .tag.installed { background: var(--ok-surface); color: var(--ok); }
  .tag.disabled { background: var(--warn-surface-2); color: var(--warn); }
  code {
    background: var(--bg-inset);
    border: 1px solid var(--border);
    padding: 0.1rem 0.4rem;
    border-radius: var(--radius-sm);
    font-family: var(--mono);
    font-size: 0.85em;
  }

  .apk-folder {
    margin: 0.4rem 0;
    padding: 0.4rem 0.6rem;
    background: var(--bg-inset);
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    word-break: break-all;
  }
  .saved-folder {
    margin: 0.8rem 0;
    padding: 0.7rem;
    background: var(--bg-inset);
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
  }
  .saved-folder-path {
    display: flex;
    flex-direction: column;
    gap: 0.3rem;
    min-width: 0;
  }
  .saved-folder-path code {
    overflow-wrap: anywhere;
  }
  .apk-list {
    list-style: none;
    padding: 0;
    margin: 0.4rem 0 0.8rem;
  }
  .apk-list li {
    padding: 0.5rem 0;
    border-bottom: 1px solid var(--border);
  }
  .apk-list li:last-child {
    border-bottom: none;
  }
  .apk-row {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 0.8rem;
  }
  .install-result {
    margin-top: 0.4rem;
    font-size: 0.88rem;
  }
  .install-result.ok { color: var(--ok); }
  .install-result.bad { color: var(--warn); }
  .apk-name {
    font-family: var(--mono);
    font-size: 0.88rem;
    word-break: break-all;
  }
  .catalog-text .apk-name {
    font-family: var(--sans);
    font-size: 0.92rem;
    font-weight: 600;
    word-break: normal;
  }
  /* Nothing scanned yet is a state, not a blank half-screen. */
  .sideload-empty {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 0.5rem;
    padding: 2.5rem 1.5rem;
    border: 1px dashed var(--border);
    border-radius: var(--radius-lg);
    text-align: center;
    color: var(--fg-muted);
    transition: border-color 0.1s, background 0.1s;
  }
  .sideload-empty.dragging {
    border-color: var(--accent);
    background: var(--accent-surface);
    color: var(--fg-secondary);
  }
  .sideload-empty.dragging :global(.msr) {
    color: var(--accent);
  }
  /* A dropped APK lands here, not on the device. */
  .staged-card {
    display: flex;
    flex-direction: column;
    gap: 0.8rem;
    padding: 1rem 1.1rem;
    margin-bottom: 1rem;
    border: 1px solid var(--accent);
    border-radius: var(--radius-lg);
    background: var(--bg-surface-2);
  }
  .staged-card.mismatch {
    border-color: color-mix(in srgb, var(--warn) 55%, transparent);
  }
  .staged-head {
    display: flex;
    align-items: center;
    gap: 0.75rem;
  }
  .staged-title {
    min-width: 0;
  }
  .staged-facts {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr);
    gap: 0.3rem 1rem;
    margin: 0;
    font-size: 0.85rem;
  }
  .staged-facts dt {
    color: var(--fg-muted);
  }
  .staged-facts dd {
    margin: 0;
    overflow-wrap: anywhere;
  }
  .staged-actions {
    display: flex;
    align-items: center;
    gap: 0.6rem;
    flex-wrap: wrap;
  }

  .sideload-empty :global(.msr) {
    color: var(--fg-muted);
  }
  .sideload-empty strong {
    color: var(--fg-secondary);
    font-weight: 600;
  }
  .catalog-list {
    list-style: none;
    padding: 0;
    margin: 0.5rem 0 0;
  }
  .catalog-list li {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 1rem;
    padding: 0.6rem 0;
    border-bottom: 1px solid var(--border);
  }
  .catalog-list li button {
    white-space: nowrap;
    flex-shrink: 0;
  }
  .companion-panel {
    margin-top: 1rem;
    padding: 1rem 1.1rem;
    border: 1px solid var(--border);
    border-radius: 10px;
    background: var(--surface);
    display: flex;
    flex-direction: column;
    gap: 0.75rem;
  }
  .companion-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 1rem;
    flex-wrap: wrap;
  }
  .companion-title-block {
    flex: 1 1 16rem;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 0.25rem;
  }
  .companion-title-row {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    flex-wrap: wrap;
  }
  .companion-summary {
    margin: 0;
  }
  .companion-actions {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    flex-wrap: wrap;
  }
  .companion-sha-row {
    display: flex;
    flex-direction: column;
    gap: 0.35rem;
  }
  .companion-sha-input {
    width: 100%;
    box-sizing: border-box;
    font-size: 0.8rem;
  }
  .companion-sha-out {
    margin: 0;
    overflow-wrap: anywhere;
  }
</style>
