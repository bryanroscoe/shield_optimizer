// Clean-room Fire OS support on Android mobile:
// - Pure Fire OS helpers, Play Store suppression, and Optimize confirmation copy.
// - Launcher screen renders Fire TV Settings shortcuts & Amazon Fire OS 8
//   uninstallable apps helper and invokes the free Fire OS commands.
// - Optimize screen skips 0.5x animation scaling on Fire OS (prevents breaking
//   the Fire OS 8 side menu).
// - Apps screen hides Play Store and offers native App Info on Fire OS.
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

test("pure Fire OS helpers and mobile recommendation/confirmation rules", async () => {
  const fireOs = await server.ssrLoadModule("/../shared/fire-os.ts");
  const rec = await server.ssrLoadModule("/src/lib/recommendation.ts");
  const rows = await server.ssrLoadModule("/src/lib/optimizeRows.ts");

  assert.equal(fireOs.parseFireOsVersion("Fire OS 8.1.8.5 (RS8185.3891N)"), "Fire OS 8.1.8.5");
  assert.equal(fireOs.parseFireOsVersion("Android 11"), null);
  assert.equal(
    fireOs.formatDeviceOsLabel({ android_release: "11", build_version_name: "Fire OS 8.1.8.5" }),
    "Fire OS 8.1.8.5 (Android 11)",
  );

  const playEntry = {
    package: "com.example.play",
    name: "Play App",
    method: "uninstall",
    risk: "safe",
    optimize_description: "Optional.",
    restore_description: "",
    default_optimize: true,
    default_restore: false,
    play_store: true,
  };
  assert.equal(rec.effectiveMethod(playEntry), "uninstall");
  assert.equal(rec.effectiveMethod(playEntry, { fireOs: true }), "disable");
  assert.equal(rec.canOfferUninstall(playEntry, { fireOs: true }), false);
  assert.match(rec.uninstallOutcome(playEntry.package, playEntry, { fireOs: true }).short, /no Play Store/i);

  const confirm = rows.applyConfirmation(
    [
      {
        item: { entry: { ...playEntry, method: "disable" }, action: { kind: "disable" }, memory_mb: null },
        verdict: { kind: "safe", reason: "Reviewed.", source: "reviewed_catalog" },
      },
    ],
    "optimize",
    { fireOs: true },
  );
  assert.match(confirm.message, /stay at 1× on Fire OS/);
  assert.doesNotMatch(confirm.message, /set to 0\.5×/);
});

async function openFireTvApp(t) {
  const context = await browser.newContext({ viewport: { width: 412, height: 860 }, isMobile: true, hasTouch: true });
  const page = await context.newPage();
  page.setDefaultTimeout(10000);
  t.after(() => context.close());

  const catalog = [
    {
      package: "com.example.bloat",
      name: "Sample Bloat",
      method: "disable",
      risk: "safe",
      optimize_description: "Optional.",
      restore_description: "",
      default_optimize: true,
      default_restore: false,
      play_store: true,
    },
  ];

  await page.addInitScript(({ catalog }) => {
    localStorage.clear();
    window.calls = [];
    window.states = { "com.example.bloat": "enabled" };
    let callbackId = 0;
    window.__TAURI_INTERNALS__ = {
      transformCallback: () => ++callbackId,
      invoke: async (command, args) => {
        window.calls.push({ command, args });
        switch (command) {
          case "get_entitlement":
            return "pro";
          case "wireless_connect":
            return { ok: true };
          case "wireless_status":
            return { connected: true };
          case "list_devices":
            return [
              {
                id: 1,
                serial: "192.168.1.91:5555",
                name: "Fire TV Stick",
                model: "AFTKRT",
                status: "device",
                connection: "network",
                device_type: "google_tv",
                tv_evidence: "tv",
                properties: {
                  brand: "Amazon",
                  model: "AFTKRT",
                  device_codename: "karat",
                  manufacturer: "Amazon",
                  android_release: "11",
                  sdk_level: "30",
                  build_id: "RS8185",
                  board_platform: "mt8696",
                  serial_number: "FIRE-HW-1",
                  build_version_name: "Fire OS 8.1.8.5 (RS8185.3891N)",
                },
                support: { tier: "not_supported", note: "Fire OS blocks some changes." },
              },
            ];
          case "health_report":
            return { ram: { free_mb: 512, total_mb: 2048 }, storage: {}, display: {}, top_memory: [] };
          case "app_list_for_device":
            return catalog;
          case "package_states":
            return Object.fromEntries((args.packages ?? []).map((p) => [p, window.states[p] ?? "missing"]));
          case "user_installed_packages":
            return [];
          case "list_other_packages":
            return [];
          case "app_memory_map":
          case "app_usage_map":
          case "app_storage_map":
            return {};
          case "safety_info":
            return { kind: "safe", reason: "Reviewed.", source: "reviewed_catalog" };
          case "prepare_optimize":
            return {
              mode: args.mode,
              items: catalog.map((entry) => ({
                entry,
                action: window.states[entry.package] === "enabled" ? { kind: "disable" } : { kind: "skip", reason: "already_disabled" },
                memory_mb: null,
              })),
            };
          case "disable_package":
            window.states[args.package] = "disabled";
            return { ok: true, message: "" };
          case "list_launchers":
            return [
              { entry: { name: "Amazon TV Launcher (Stock)", package: "com.amazon.tv.launcher", source_url: null }, installed: true, enabled: true, stock: true, other: false, setup_helper: false },
              {
                entry: {
                  name: "Projectivy Launcher",
                  package: "com.spocky.projengmenu",
                  source_url: null,
                  fire_os: {
                    accessibility_service: "com.spocky.projengmenu/com.spocky.projengmenu.services.ProjectivyAccessibilityService",
                    apk_signer_sha256: ["f6697bf4082ee97511e4de07863193884a015b7ab5860430321bda1042b0aadd"],
                    release_url: "https://github.com/spocky/miproja1/releases",
                  },
                },
                installed: true,
                enabled: true,
                stock: false,
                other: false,
                setup_helper: false,
              },
            ];
          case "current_launcher":
            return { package: "com.amazon.tv.launcher", activity: ".ui.HomeActivity_vNext" };
          case "channel_provider_disabled":
            return false;
          case "fire_os_launcher_status":
            return {
              fire_os: "fire_os",
              active_launcher: null,
              registered_launchers: [],
              restore_pending_launchers: [],
              accessibility_enabled: false,
              enabled_services: [],
              settings_readable: true,
              services_readable: true,
              enabled_readable: true,
            };
          case "open_fire_os_setting":
            return { ok: true, message: `Opened ${args.setting} on the TV.` };
          case "open_app_details":
            return { ok: true, message: `Opened App Info on the TV for ${args.package}.` };
          case "list_fire_os_uninstallable_apps":
            return {
              supported: true,
              apps: [
                { package: "com.amazon.cloud9", name: "Amazon Silk", state: "full", size_kb: 179_200 },
                { package: "com.amazon.minitv.android.app", name: "Amazon miniTV", state: "stub", size_kb: null },
              ],
              note: null,
            };
          case "apply_performance_settings":
            return { ok: true, message: "Animations → 0.5×" };
          case "telemetry_settings":
            return { enabled: false, notice_dismissed: true, support_id: null };
          case "telemetry_action":
          case "telemetry_error":
            return null;
          default:
            return null;
        }
      },
    };
  }, { catalog });

  await page.goto(origin);
  await page.evaluate(async () => {
    const { session } = await import("/src/lib/session.svelte.ts");
    const { router } = await import("/src/lib/router.svelte.ts");
    window.session = session;
    session.entitlement = "pro";
    await session.connect("192.168.1.91", 5555);
    router.reset("dashboard");
  });
  await page.getByText(/Fire OS 8\.1\.8\.5 \(Android 11\)/).waitFor();
  return page;
}

test("mobile Fire OS: Launcher tools, Optimize 1x animation guard, and Apps App Info", async (t) => {
  const page = await openFireTvApp(t);

  // 1. Launcher screen: Fire OS tools appear and invoke Fire OS commands.
  await page.locator("button.tab-btn", { hasText: "More" }).click();
  await page.getByRole("button", { name: /Launcher/ }).click();
  const tools = page.locator("section.fire-tools");
  await tools.waitFor();
  await tools.getByRole("button", { name: "Privacy Settings" }).click();
  await page.getByText(/Opened privacy on the TV/).waitFor();

  await tools.getByRole("button", { name: "Check list" }).click();
  await tools.getByText("Amazon Silk").waitFor();
  const silkRow = tools.locator(".app-row").filter({ hasText: "Amazon Silk" });
  const openBtn = silkRow.getByRole("button", { name: "Open on TV" });
  const rowBox = await silkRow.boundingBox();
  const btnBox = await openBtn.boundingBox();
  assert.ok(rowBox && btnBox && btnBox.x + btnBox.width <= rowBox.x + rowBox.width + 1, "Open on TV button must fit inside its row");
  await openBtn.click();
  await page.getByText(/Opened com\.amazon\.cloud9 on the TV/).waitFor();

  // 2. Optimize screen: skips apply_performance_settings on Fire OS Optimize.
  await page.evaluate(async () => {
    const { router } = await import("/src/lib/router.svelte.ts");
    router.navigate("optimize");
  });
  await page.getByRole("button", { name: /Apply optimization/ }).click();
  await page.getByText(/Animation scales stay at 1× on Fire OS/).waitFor();
  await page.locator(".dialog-card").getByRole("button", { name: "Apply", exact: true }).click();
  await page.getByText(/kept animations at 1× on Fire OS/).waitFor();

  const perfCalls = await page.evaluate(() =>
    window.calls.filter((c) => c.command === "apply_performance_settings"),
  );
  assert.equal(perfCalls.length, 0, "Optimize must not call apply_performance_settings on Fire OS");

  // 3. Apps screen: App Detail Sheet hides Play Store and shows App info on Fire OS.
  await page.evaluate(async () => {
    const { router } = await import("/src/lib/router.svelte.ts");
    router.reset("apps");
  });
  await page.getByText("Sample Bloat").click();
  await page.getByRole("button", { name: /App info/ }).waitFor();
  assert.equal(await page.getByRole("button", { name: /Play Store/ }).count(), 0);
  await page.getByRole("button", { name: /App info/ }).click();
  await page.getByText(/Opened App Info on the TV for com\.example\.bloat/).waitFor();
});

test("cancelling Optimize during the Fire OS status probe skips animation writes", async (t) => {
  const context = await browser.newContext({ viewport: { width: 412, height: 860 }, isMobile: true, hasTouch: true });
  const page = await context.newPage();
  page.setDefaultTimeout(10000);
  t.after(() => context.close());

  const catalog = [
    {
      package: "com.example.bloat",
      name: "Sample Bloat",
      method: "disable",
      risk: "safe",
      optimize_description: "Optional.",
      restore_description: "",
      default_optimize: true,
      default_restore: false,
      play_store: true,
    },
  ];

  await page.addInitScript(({ catalog }) => {
    localStorage.clear();
    window.calls = [];
    window.states = { "com.example.bloat": "enabled" };
    window.releaseFireProbe = null;
    window.fireProbeStarted = false;
    let cb = 0;
    window.__TAURI_INTERNALS__ = {
      transformCallback: () => ++cb,
      invoke: async (command, args) => {
        window.calls.push({ command, args });
        switch (command) {
          case "get_entitlement": return "pro";
          case "wireless_connect": return { ok: true };
          case "wireless_status": return { connected: true };
          case "list_devices":
            return [{
              id: 1, serial: "192.168.1.42:5555", name: "Shield", model: "SHIELD Android TV",
              status: "device", connection: "network", device_type: "shield", tv_evidence: "tv",
              properties: { brand: "NVIDIA", model: "SHIELD Android TV", android_release: "11", serial_number: "SHIELD-1" },
            }];
          case "health_report": return { ram: { free_mb: 1024, total_mb: 3072 }, storage: {}, display: {}, top_memory: [] };
          case "app_list_for_device": return catalog;
          case "app_usage_map": return {};
          case "package_states": return Object.fromEntries((args.packages ?? []).map((p) => [p, window.states[p] ?? "missing"]));
          case "safety_info": return { kind: "safe", reason: "Reviewed.", source: "reviewed_catalog" };
          case "prepare_optimize":
            return {
              mode: args.mode,
              items: catalog.map((entry) => ({
                entry,
                action: window.states[entry.package] === "enabled" ? { kind: "disable" } : { kind: "skip", reason: "already_disabled" },
                memory_mb: null,
              })),
            };
          case "disable_package":
            window.states[args.package] = "disabled";
            return { ok: true, message: "" };
          case "fire_os_launcher_status":
            window.fireProbeStarted = true;
            await new Promise((resolve) => { window.releaseFireProbe = resolve; });
            return {
              fire_os: "not_fire_os", active_launcher: null, registered_launchers: [],
              restore_pending_launchers: [], accessibility_enabled: null, enabled_services: [],
              settings_readable: false, services_readable: false, enabled_readable: false,
            };
          case "apply_performance_settings":
            return { ok: true, message: "Animations → 0.5×" };
          case "telemetry_settings":
            return { enabled: false, notice_dismissed: true, support_id: null };
          default:
            return null;
        }
      },
    };
  }, { catalog });

  await page.goto(origin);
  await page.evaluate(async () => {
    const { session } = await import("/src/lib/session.svelte.ts");
    const { router } = await import("/src/lib/router.svelte.ts");
    session.entitlement = "pro";
    await session.connect("192.168.1.42", 5555);
    router.reset("dashboard");
    router.navigate("optimize");
  });

  await page.getByRole("button", { name: /Apply optimization/ }).click();
  await page.locator(".dialog-card").getByRole("button", { name: "Apply", exact: true }).click();
  await page.waitForFunction(() => window.fireProbeStarted === true);
  await page.getByRole("button", { name: /^Cancel$/ }).click();
  await page.evaluate(() => window.releaseFireProbe?.());
  await page.getByText(/Stopped after 1 of 1/).waitFor();

  const perfCalls = await page.evaluate(() =>
    window.calls.filter((c) => c.command === "apply_performance_settings"),
  );
  assert.equal(perfCalls.length, 0, "Cancelling during Fire OS status probe must not call apply_performance_settings");
});
