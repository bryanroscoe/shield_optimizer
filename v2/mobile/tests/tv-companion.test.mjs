// Phase 1 On-TV Companion APK + 10-foot 1920x1080 TV mode & D-pad tests (#490).
// Covers:
// - Pure TV-mode resolution & spatial D-pad focus candidate selection
// - Runtime UI_MODE_TYPE_TELEVISION detection & ?tv=1 activation at 1920x1080
// - Local self-ADB (127.0.0.1:5555) on stock Android TV / NVIDIA SHIELD
// - Explicit Fire OS loopback refusal on TV onboarding
// - D-pad keyboard navigation across Dashboard, Optimize, Apps, Diagnostics, and Snapshots
// - Unchanged portrait phone layout + one-tap "Install companion on this TV" push in Sideload
import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { chromium } from "playwright";
import { startViteServer } from "./helpers/vite-harness.mjs";

let server, origin, browser;
before(async () => {
  ({ server, origin } = await startViteServer());
  browser = await chromium.launch({ headless: true });
});
after(async () => {
  await browser?.close();
  await server?.close();
});

test("pure tvMode query resolution and spatial D-pad direction picker", async () => {
  const mod = await server.ssrLoadModule("/src/lib/tvMode.svelte.ts");

  assert.equal(mod.parseTvQueryParam("?tv=1"), "on");
  assert.equal(mod.parseTvQueryParam("?tv=0"), "off");
  assert.equal(mod.parseTvQueryParam(""), null);

  assert.equal(mod.resolveTvModeActive("auto", true, null), true);
  assert.equal(mod.resolveTvModeActive("auto", false, null), false);
  assert.equal(mod.resolveTvModeActive("auto", false, "on"), true);
  assert.equal(mod.resolveTvModeActive("on", false, "off"), false);
  assert.equal(mod.resolveTvModeActive("on", false, null), true);
  assert.equal(mod.resolveTvModeActive("off", true, null), false);

  const originRect = { left: 320, top: 200, right: 520, bottom: 260, width: 200, height: 60 };
  const candidates = [
    { item: "rail", rect: { left: 32, top: 200, right: 240, bottom: 260, width: 208, height: 60 } },
    { item: "below", rect: { left: 320, top: 300, right: 520, bottom: 360, width: 200, height: 60 } },
    { item: "right", rect: { left: 560, top: 200, right: 760, bottom: 260, width: 200, height: 60 } },
    { item: "above", rect: { left: 320, top: 100, right: 520, bottom: 160, width: 200, height: 60 } },
  ];

  assert.equal(mod.pickDirectionalCandidate(originRect, "left", candidates), "rail");
  assert.equal(mod.pickDirectionalCandidate(originRect, "right", candidates), "right");
  assert.equal(mod.pickDirectionalCandidate(originRect, "down", candidates), "below");
  assert.equal(mod.pickDirectionalCandidate(originRect, "up", candidates), "above");
});

async function openMockApp(t, { viewport, isMobile = false, hasTouch = false, tvInfo, query = "", seedConnected = false, companionInstalled = false, deferSelfConnect = false, deferManualConnect = false }) {
  const context = await browser.newContext({ viewport, isMobile, hasTouch });
  const page = await context.newPage();
  page.setDefaultTimeout(10000);
  t.after(() => context.close());

  await page.addInitScript(
    ({ tvInfo, seedConnected, companionInstalled, deferSelfConnect, deferManualConnect }) => {
      localStorage.clear();
      if (seedConnected) {
        localStorage.setItem(
          "atv.savedDevices.v1",
          JSON.stringify([
            {
              hardwareId: "0323220012345",
              name: "NVIDIA SHIELD Android TV",
              host: "192.168.1.42",
              connectPort: 5555,
              deviceType: "shield",
              lastUsed: "2026-12-17T12:00:00Z",
            },
          ]),
        );
        localStorage.setItem("atv.autoConnect.v1", "1");
      }
      window.calls = [];
      window.companionInstalled = companionInstalled;
      let activeSerial = seedConnected ? "192.168.1.42:5555" : "127.0.0.1:5555";
      let callbackId = 0;

      const shieldDevice = () => ({
        id: 1,
        serial: activeSerial,
        name: "NVIDIA SHIELD Android TV",
        model: "SHIELD Android TV",
        status: "device",
        connection: "network",
        device_type: "shield",
        tv_evidence: "tv",
        properties: {
          friendly_name: "NVIDIA SHIELD Android TV",
          brand: "NVIDIA",
          model: "SHIELD Android TV",
          device_codename: "mdarcy",
          manufacturer: "NVIDIA",
          android_release: "11",
          sdk_level: "30",
          build_id: "RQ1A",
          board_platform: "tegra",
          characteristics: "tv",
          serial_number: "0323220012345",
          leanback: true,
        },
        support: { tier: "fully_supported", note: "NVIDIA SHIELD is fully supported." },
      });

      const catalog = [
        {
          package: "com.google.android.videos",
          name: "Google Play Movies & TV",
          method: "disable",
          risk: "safe",
          category: "bloat",
          optimize_description: "Optional stock streaming app.",
          restore_description: "",
          default_optimize: true,
          default_restore: false,
          play_store: true,
        },
      ];

      window.__TAURI_INTERNALS__ = {
        transformCallback: () => ++callbackId,
        unregisterCallback: () => {},
        invoke: async (command, args) => {
          window.calls.push({ command, args });
          switch (command) {
            case "tv_runtime_info":
              return tvInfo;
            case "get_entitlement":
              return "pro";
            case "free_disable_status":
              return { remaining: 1, limit: 1 };
            case "billing_status":
            case "billing_refresh":
              return {
                entitlement: "pro",
                sources: ["license"],
                distribution: tvInfo.distribution === "tv-sideload" ? "tv_sideload" : "play",
                license_key_entry: tvInfo.distribution !== "play",
                available: false,
                play: { state: "unavailable", reason: "Sideload build" },
                offer: null,
                tips_available: false,
                tip_offers: [],
                tip_pending: false,
                ack_pending: false,
                product_id: "atvopt_pro",
              };
            case "phone_network":
              return { state: "local" };
            case "telemetry_settings":
              return { enabled: true, available: false, notice_seen: true, support_id: null };
            case "telemetry_action":
            case "telemetry_error":
            case "remote2_take_launch_target":
            case "remote_volume_keys":
            case "discard_import":
              return null;
            case "remote2_list_saved":
              return [];
            case "wireless_connect":
              if (deferManualConnect && window.__deferManualOnce !== false) {
                window.__deferManualOnce = false;
                return await new Promise((resolve) => {
                  window.resolveManualConnect = resolve;
                });
              }
              activeSerial = `${args.host}:${args.port}`;
              return { ok: true, message: "Connected", host: args.host };
            case "wireless_connect_self":
              if (!tvInfo.self_adb_supported) {
                return { ok: false, message: tvInfo.self_adb_note };
              }
              if (deferSelfConnect && window.__deferSelfOnce !== false) {
                window.__deferSelfOnce = false;
                return await new Promise((resolve) => {
                  window.resolveSelfConnect = resolve;
                });
              }
              activeSerial = `127.0.0.1:${args.port ?? 5555}`;
              return { ok: true, message: `Connected to ${activeSerial}`, host: "127.0.0.1" };
            case "cancel_wireless_connect":
              return null;
            case "wireless_status":
              return { connected: true };
            case "list_devices":
              return [shieldDevice()];
            case "device_mac_address":
              return { hardware_id: "0323220012345", mac: null };
            case "health_report":
              return {
                display: { resolution: "3840x2160", refresh_hz: 60, hdr_types: ["HDR10"] },
                ram: { total_mb: 3072, used_mb: 1600, free_mb: 1472, swap_mb: 0 },
                storage: { total: "12G", used: "6G", available: "6G", used_percent: 50 },
                temperature_c: 42,
                audio_device: "HDMI",
                top_memory: [],
              };
            case "media_report":
              return { codecs: [], surround: { mode: "auto", label: "Auto" }, display_modes: [], verdicts: [] };
            case "resource_sample":
              return { cpu_percent: 12, ram_used_mb: 1600, ram_total_mb: 3072, temp_c: 42 };
            case "list_disabled_system_updates":
              return [];
            case "app_list_for_device":
              return catalog;
            case "package_states":
              return { "com.google.android.videos": "enabled" };
            case "list_other_packages":
              return [];
            case "user_installed_packages":
              return [];
            case "list_installed_packages":
              return [{ package: "com.google.android.videos", enabled: true }];
            case "app_memory_map":
            case "app_storage_map":
            case "app_usage_map":
              return {};
            case "boot_packages":
            case "recent_background_packages":
              return [];
            case "safety_info":
              return { kind: "safe", reason: "Reviewed safe.", source: "reviewed_catalog" };
            case "prepare_optimize":
              return {
                mode: "optimize",
                items: [
                  {
                    entry: catalog[0],
                    action: { kind: "disable" },
                    memory_mb: 42,
                    install_source: "system",
                  },
                ],
                animation_scale: "0.5",
              };
            case "list_launchers":
              return { current: "com.google.android.tvlauncher", launchers: [] };
            case "current_launcher":
              return { package: "com.google.android.tvlauncher", label: "Android TV Home", is_stock: true };
            case "fire_os_launcher_status":
              return {
                fire_os: "not_fire_os",
                active_launcher: null,
                registered_launchers: [],
                restore_pending_launchers: [],
                accessibility_readable: true,
                launchers: [],
              };
            case "list_snapshots":
              return [
                {
                  path: "/data/user/0/com.atvoptimizer.mobile/snapshots/shield-2026-12-17.json",
                  filename: "shield-2026-12-17.json",
                  saved_at: "2026-12-17T12:00:00Z",
                  label: "Living Room Baseline",
                  device_name: "NVIDIA SHIELD Android TV",
                  device_serial: activeSerial,
                  device_type: "shield",
                  disabled_count: 4,
                  settings_count: 6,
                  launcher: "com.spocky.projengmenu",
                },
              ];
            case "snapshot_dir_path":
              return "/data/user/0/com.atvoptimizer.mobile/snapshots";
            case "companion_status":
              return {
                package_id: "com.atvoptimizer.mobile",
                installed: window.companionInstalled,
                enabled: window.companionInstalled,
                version_name: window.companionInstalled ? "0.1.9-tv" : null,
                version_code: window.companionInstalled ? 1028 : null,
                fire_os: "not_fire_os",
                self_adb_supported: true,
                can_launch: window.companionInstalled,
                summary: window.companionInstalled
                  ? "Companion installed (v0.1.9-tv) and ready to open on this TV."
                  : "Not installed on this TV yet. Push the tv-sideload companion APK to run ATV Optimizer directly on the TV.",
              };
            case "import_pick":
              return {
                status: "picked",
                batch: "batch-companion-1",
                files: [{ name: "atv-optimizer-tv-sideload.apk", size_bytes: 18_400_000 }],
              };
            case "install_companion_apk":
              window.companionInstalled = true;
              return {
                ok: true,
                installed: true,
                launched: true,
                package_id: "com.atvoptimizer.mobile",
                sha256: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                message: "Installed and opened ATV Optimizer on this TV.",
                hint: null,
                launch_message: "Opened ATV Optimizer on this TV.",
              };
            case "launch_companion_on_tv":
              return { ok: true, message: "Opened ATV Optimizer on this TV." };
            default:
              return null;
          }
        },
      };
    },
    { tvInfo, seedConnected, companionInstalled, deferSelfConnect, deferManualConnect },
  );

  await page.goto(`${origin}/${query}`);
  return page;
}

test("10-foot 1920x1080 TV mode connects via local self-ADB and navigates all 5 TV screens via D-pad", async (t) => {
  const page = await openMockApp(t, {
    viewport: { width: 1920, height: 1080 },
    tvInfo: {
      is_television: true,
      has_leanback: true,
      fire_os_evidence: "not_fire_os",
      android_sdk: 30,
      distribution: "tv-sideload",
      self_adb_supported: true,
      self_adb_host: "127.0.0.1",
      self_adb_default_port: 5555,
      self_adb_note: "Connects to local Network Debugging on 127.0.0.1:5555 (no root, no background daemon).",
    },
  });

  // TV mode activates automatically from UI_MODE_TYPE_TELEVISION.
  await page.waitForSelector("html.tv-mode");
  await page.getByRole("region", { name: "Local on-TV connection" }).waitFor();

  // Connect via local self-ADB 127.0.0.1:5555.
  await page.getByRole("button", { name: /Connect to this TV/ }).click();
  await page.getByRole("navigation", { name: "Primary TV screens" }).waitFor();

  const selfCall = await page.evaluate(() =>
    window.calls.find((c) => c.command === "wireless_connect_self"),
  );
  assert.ok(selfCall, "expected wireless_connect_self call");
  assert.equal(selfCall.args.port, 5555);

  // Bottom touch tabs are hidden in 10-foot TV mode; left TV nav rail is visible.
  const bottomTabsHidden = await page.evaluate(() => {
    const el = document.querySelector(".bottom-tabs");
    return !el || getComputedStyle(el).display === "none";
  });
  assert.equal(bottomTabsHidden, true);

  // D-pad spatial navigation across Dashboard, Optimize, Apps, Diagnostics, and Snapshots.
  await page.locator(".tv-nav-rail .tv-rail-btn", { hasText: "Home" }).focus();
  assert.equal(await page.evaluate(() => document.activeElement?.textContent?.includes("Home")), true);

  // ArrowDown -> Optimize -> Enter
  await page.keyboard.press("ArrowDown");
  assert.equal(await page.evaluate(() => document.activeElement?.textContent?.includes("Optimize")), true);
  await page.keyboard.press("Enter");
  await page.getByText("Google Play Movies & TV").waitFor();

  // Focus rail Apps via ArrowDown from Optimize rail button -> Enter
  await page.locator(".tv-nav-rail .tv-rail-btn", { hasText: "Optimize" }).focus();
  await page.keyboard.press("ArrowDown");
  assert.equal(await page.evaluate(() => document.activeElement?.textContent?.includes("Apps")), true);
  await page.keyboard.press("Enter");
  await page.getByRole("heading", { name: "Apps", exact: true }).waitFor();

  // ArrowDown -> Diagnostics -> Enter
  await page.locator(".tv-nav-rail .tv-rail-btn", { hasText: "Apps" }).focus();
  await page.keyboard.press("ArrowDown");
  assert.equal(await page.evaluate(() => document.activeElement?.textContent?.includes("Diagnostics")), true);
  await page.keyboard.press("Enter");
  await page.getByRole("heading", { name: "Diagnostics", exact: true }).waitFor();

  // ArrowDown -> Snapshots -> Enter
  await page.locator(".tv-nav-rail .tv-rail-btn", { hasText: "Diagnostics" }).focus();
  await page.keyboard.press("ArrowDown");
  assert.equal(await page.evaluate(() => document.activeElement?.textContent?.includes("Snapshots")), true);
  await page.keyboard.press("Enter");
  await page.getByText("Living Room Baseline").waitFor();

  // ArrowRight moves focus from left rail into the main Snapshots screen content!
  await page.locator(".tv-nav-rail .tv-rail-btn", { hasText: "Snapshots" }).focus();
  await page.keyboard.press("ArrowRight");
  const movedIntoMain = await page.evaluate(
    () => !document.activeElement?.closest(".tv-nav-rail") && document.activeElement !== document.body,
  );
  assert.equal(movedIntoMain, true, "ArrowRight should move D-pad focus from rail into main content");
});

test("Fire OS TV explicitly refuses local loopback ADB on onboarding", async (t) => {
  const page = await openMockApp(t, {
    viewport: { width: 1920, height: 1080 },
    tvInfo: {
      is_television: true,
      has_leanback: true,
      fire_os_evidence: "fire_os",
      android_sdk: 30,
      distribution: "tv-sideload",
      self_adb_supported: false,
      self_adb_host: "127.0.0.1",
      self_adb_default_port: 5555,
      self_adb_note:
        "Local loopback ADB (127.0.0.1) is blocked by Amazon Fire OS. Connect to this Fire TV over your local network from the phone or desktop app instead.",
    },
  });

  await page.waitForSelector("html.tv-mode");
  const alert = page.getByRole("alert");
  await alert.waitFor();
  assert.match(await alert.textContent(), /blocked by Amazon Fire OS/i);
  assert.equal(await page.getByRole("button", { name: /Connect to this TV/ }).count(), 0);
});

test("portrait phone layout stays untouched and Sideload pushes companion APK with SHA-256", async (t) => {
  const page = await openMockApp(t, {
    viewport: { width: 412, height: 860 },
    isMobile: true,
    hasTouch: true,
    seedConnected: true,
    tvInfo: {
      is_television: false,
      has_leanback: false,
      fire_os_evidence: "not_fire_os",
      android_sdk: 36,
      distribution: "play",
      self_adb_supported: true,
      self_adb_host: "127.0.0.1",
      self_adb_default_port: 5555,
      self_adb_note: "",
    },
  });

  await page.getByRole("navigation", { name: "Main" }).waitFor();
  assert.equal(await page.evaluate(() => document.documentElement.classList.contains("tv-mode")), false);
  assert.equal(await page.locator(".tv-nav-rail").count(), 0);

  // Navigate to More -> Install APK
  await page.locator(".bottom-tabs button", { hasText: "More" }).click();
  await page.getByRole("button", { name: /Install APK/ }).click();
  await page.getByRole("region", { name: "TV Companion APK" }).waitFor();

  const sha = "a".repeat(64);
  await page.getByLabel("Expected SHA-256 checksum (optional)").fill(sha);
  await page.getByRole("button", { name: /Install companion on this TV/ }).click();
  await page.getByText("Installed and opened ATV Optimizer on this TV.").waitFor();

  const installCall = await page.evaluate(() =>
    window.calls.find((c) => c.command === "install_companion_apk"),
  );
  assert.ok(installCall, "expected install_companion_apk call");
  assert.equal(installCall.args.expectedSha256, sha);
  assert.equal(installCall.args.launchAfter, true);

  // Now Open on TV appears and invokes launch_companion_on_tv.
  await page.getByRole("button", { name: /Open on TV/ }).click();
  await page.getByText("Opened ATV Optimizer on this TV.").waitFor();
});

test("TV mode keeps D-pad focus inside AppActionMenu and preserves arrow scrolling in overflowing HelpSheet", async (t) => {
  const page = await openMockApp(t, {
    viewport: { width: 1920, height: 1080 },
    seedConnected: true,
    tvInfo: {
      is_television: true,
      has_leanback: true,
      fire_os_evidence: "not_fire_os",
      android_sdk: 30,
      distribution: "tv-sideload",
      self_adb_supported: true,
      self_adb_host: "127.0.0.1",
      self_adb_default_port: 5555,
      self_adb_note: "",
    },
  });

  await page.waitForSelector("html.tv-mode");
  await page.getByRole("navigation", { name: "Primary TV screens" }).waitFor();

  // Navigate to Apps and open AppActionMenu (role="menu") via context menu.
  await page.locator(".tv-nav-rail .tv-rail-btn", { hasText: "Apps" }).click();
  await page.getByRole("heading", { name: "Apps", exact: true }).waitFor();
  const firstAppRow = page.locator(".app-row").first();
  await firstAppRow.waitFor();
  await firstAppRow.click({ button: "right" });

  const menu = page.getByRole("menu");
  await menu.waitFor();
  const firstMenuItem = menu.locator('[role="menuitem"]:not([disabled])').first();
  await firstMenuItem.focus();

  // Pressing ArrowUp / ArrowLeft / ArrowDown must never escape into the rail or background rows.
  for (const key of ["ArrowUp", "ArrowLeft", "ArrowDown", "ArrowUp", "ArrowLeft"]) {
    await page.keyboard.press(key);
    const insideMenu = await page.evaluate(() =>
      Boolean(document.activeElement?.closest('[role="menu"]')),
    );
    assert.equal(insideMenu, true, `focus must stay inside role="menu" after ${key}`);
  }

  // Close the action menu with Escape.
  await page.keyboard.press("Escape");
  await menu.waitFor({ state: "detached" });

  // Open a HelpSheet whose text overflows vertically so modal.ts creates a scroll stop.
  await page.getByRole("button", { name: "Disable or uninstall" }).click();
  const dialog = page.getByRole("dialog");
  await dialog.waitFor();
  await page.addStyleTag({ content: ".help-scroll { max-height: 72px !important; }" });

  const doneBtn = dialog.getByRole("button", { name: "Done" });
  await doneBtn.focus();
  await page.keyboard.press("ArrowUp");

  const scrollStopFocused = await page.evaluate(() =>
    Boolean(document.activeElement?.hasAttribute("data-modal-scroll-stop")),
  );
  assert.equal(scrollStopFocused, true, "ArrowUp from Done should focus the overflowing scroll stop");

  const initialTop = await dialog.locator(".help-scroll").evaluate((el) => el.scrollTop);
  await page.keyboard.press("ArrowDown");
  await page.waitForFunction(
    (start) => (document.querySelector(".help-scroll")?.scrollTop ?? 0) > start,
    initialTop,
  );
  const stillFocusedOnScroll = await dialog
    .locator(".help-scroll")
    .evaluate((el) => document.activeElement === el);
  assert.equal(
    stillFocusedOnScroll,
    true,
    "ArrowDown while scroll stop can scroll must keep focus on the scroll stop",
  );

  // Once scrolled to the bottom boundary, ArrowDown moves focus back to Done.
  await dialog.locator(".help-scroll").evaluate((el) => {
    el.scrollTop = el.scrollHeight - el.clientHeight;
  });
  await page.keyboard.press("ArrowDown");
  const focusedDone = await page.evaluate(
    () => document.activeElement?.textContent?.trim() === "Done",
  );
  assert.equal(focusedDone, true, "ArrowDown at bottom boundary should move focus to Done");
});

test("superseding or cancelling a pending local TV connection clears selfBusy", async (t) => {
  const page = await openMockApp(t, {
    viewport: { width: 1920, height: 1080 },
    deferSelfConnect: true,
    deferManualConnect: true,
    tvInfo: {
      is_television: true,
      has_leanback: true,
      fire_os_evidence: "not_fire_os",
      android_sdk: 30,
      distribution: "tv-sideload",
      self_adb_supported: true,
      self_adb_host: "127.0.0.1",
      self_adb_default_port: 5555,
      self_adb_note: "",
    },
  });

  await page.waitForSelector("html.tv-mode");
  const portInput = page.getByLabel("Local ADB port");
  const connectBtn = page.getByRole("button", { name: /Connect to this TV|Connecting to this TV/ });

  // Start local connection and verify controls become disabled while pending.
  await page.getByRole("button", { name: /Connect to this TV/ }).click();
  await page.getByRole("button", { name: /Connecting to this TV…/ }).waitFor();
  assert.equal(await portInput.isDisabled(), true);
  assert.equal(await connectBtn.isDisabled(), true);

  // Supersede with a manual connection, then cancel back to scan.
  await page.getByRole("button", { name: /Enter IP address manually/ }).click();
  await page.getByLabel("TV IP address").fill("192.168.1.50");
  await page.getByRole("button", { name: "Connect (no code)" }).click();
  await page.getByRole("button", { name: "Cancel" }).waitFor();
  await page.getByRole("button", { name: "Cancel" }).click();

  // Resolve the superseded late self-ADB attempt and deferred manual promise.
  await page.evaluate(() => {
    window.resolveSelfConnect?.({ ok: false, message: "superseded" });
    window.resolveManualConnect?.({ ok: false, message: "canceled" });
  });

  // Returning to scan must re-enable Local ADB port and Connect to this TV.
  await portInput.waitFor();
  assert.equal(await portInput.isDisabled(), false, "Local ADB port should re-enable after superseding local connect");
  assert.equal(
    await page.getByRole("button", { name: "Connect to this TV" }).isDisabled(),
    false,
    "Connect to this TV button should re-enable after superseding local connect",
  );

  // Local connect works again cleanly after returning to scan.
  await page.getByRole("button", { name: "Connect to this TV" }).click();
  await page.getByRole("navigation", { name: "Primary TV screens" }).waitFor();
});
