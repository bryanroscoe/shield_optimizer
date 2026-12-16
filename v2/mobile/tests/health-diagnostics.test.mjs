import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { chromium } from "playwright";
import { startViteServer } from "./helpers/vite-harness.mjs";

let server;
let origin;
let browser;

before(async () => {
  ({ server, origin } = await startViteServer());
  browser = await chromium.launch({ headless: true });
});

after(async () => {
  await browser?.close();
  await server?.close();
});

async function openScreen(t, screen = "diagnostics") {
  const page = await browser.newPage({ viewport: { width: 384, height: 844 } });
  page.setDefaultTimeout(10000);
  t.after(() => page.close());

  await page.addInitScript(() => {
    localStorage.clear();
    window.__DIAG_CALLS__ = [];
    let updates = [
      {
        package: "com.google.android.youtube.tv",
        name: "YouTube",
        apk_path: "/data/app/~~abc==/com.google.android.youtube.tv-1/base.apk",
        app_bytes: 104_857_600,
      },
    ];
    window.__TAURI_INTERNALS__ = {
      invoke: async (command, args) => {
        window.__DIAG_CALLS__.push({ command, args });
        switch (command) {
          case "get_entitlement":
            return "free";
          case "wireless_connect":
            return { ok: true };
          case "wireless_status":
            return { connected: true };
          case "list_devices":
            return [
              {
                id: 1,
                serial: "MOCK:5555",
                name: "Living Room Shield",
                model: "SHIELD Android TV",
                status: "device",
                connection: "network",
                device_type: "shield",
                tv_evidence: "tv",
                properties: {
                  friendly_name: "Living Room Shield",
                  brand: "NVIDIA",
                  model: "SHIELD Android TV",
                  device_codename: "mdarcy",
                  manufacturer: "NVIDIA",
                  android_release: "11",
                  sdk_level: "30",
                  build_id: "PPR1.180610.011",
                  board_platform: "tegra",
                  characteristics: "tv",
                  serial_number: "SHIELD123",
                },
              },
            ];
          case "health_report":
            return {
              ram: { free_mb: 1024, used_mb: 1976, total_mb: 3000 },
              storage: { total: "11G", used: "8.4G", available: "2.4G", used_percent: 78 },
              display: { resolution: "3840x2160", refresh_hz: 60, hdr_types: ["HDR10"] },
              top_memory: [],
            };
          case "app_list_for_device":
          case "list_installed_packages":
            return [];
          case "package_states":
            return {};
          case "trim_memory":
            return {
              ok: true,
              trimmed_count: 3,
              trimmed_processes: ["com.plexapp.android"],
              before_available_mb: 1024.0,
              after_available_mb: 1066.5,
              delta_mb: 42.5,
              message: "Trimmed 3 background process(es) (42.5 MB more MemAvailable).",
            };
          case "trim_caches":
            return {
              ok: true,
              fstrim_ok: true,
              before_available_mb: 2457.6,
              after_available_mb: 2576.0,
              freed_mb: 118.4,
              message: "App caches cleared (118.4 MB freed on /data); fstrim completed.",
            };
          case "network_check":
            return {
              connection: "wifi",
              interface: "wlan0",
              gateway_ip: "192.168.1.1",
              wifi: { rssi_dbm: -78, link_speed_mbps: 39, frequency_mhz: 2437, band: "2.4 GHz" },
              gateway_ping: { target: "192.168.1.1", transmitted: 5, received: 3, loss_percent: 40, min_ms: 10, avg_ms: 42, max_ms: 90, mdev_ms: 25 },
              internet_ping: { target: "1.1.1.1", transmitted: 5, received: 3, loss_percent: 40, min_ms: 22, avg_ms: 58, max_ms: 105, mdev_ms: 27 },
              dns: { host: "www.google.com", resolved: true, resolved_ip: "142.250.80.4", error: null },
              private_dns_mode: "opportunistic",
              private_dns_specifier: null,
              verdict: {
                culprit: "weak_wifi",
                severity: "problem",
                headline: "Weak Wi-Fi signal (-78 dBm, 39 Mbps, 2.4 GHz) is dropping traffic",
                detail: "The TV saw 40% packet loss to the router over Wi-Fi.",
              },
            };
          case "crash_digest":
            return {
              uptime_seconds: 1_382_400,
              uptime_days: 16,
              uptime_long: true,
              oldest_dropbox_date: "2026-11-22",
              dropbox_available: true,
              total_crashes: 3,
              total_anrs: 1,
              apps: [
                {
                  package: "com.plexapp.android",
                  system: false,
                  protected: false,
                  can_clear_data: true,
                  crashes: 2,
                  anrs: 1,
                  total: 3,
                  last_seen: "2026-12-10 20:00:00",
                },
                {
                  package: "com.android.systemui",
                  system: true,
                  protected: true,
                  can_clear_data: false,
                  crashes: 1,
                  anrs: 0,
                  total: 1,
                  last_seen: "2026-12-09 12:00:00",
                },
              ],
            };
          case "force_stop":
            return { ok: true, message: `Force-stopped ${args.package}.`, partial: false };
          case "clear_app_data":
            return { ok: true, message: `Cleared app data for ${args.package}.`, partial: false };
          case "list_disabled_system_updates":
            return updates;
          case "reclaim_disabled_system_updates":
            updates = [];
            return {
              ok: true,
              reclaimed_count: 1,
              failed_count: 0,
              before_available_mb: 2457.6,
              after_available_mb: 2557.6,
              reclaimed_mb: 100.0,
              packages: [
                {
                  package: "com.google.android.youtube.tv",
                  ok: true,
                  data_app_removed: true,
                  remained_disabled: true,
                  message: "Update removed; app remains disabled.",
                },
              ],
              message: "Reclaimed updates for 1 disabled app(s) (100.0 MB freed on /data).",
            };
          default:
            return { ok: true, message: "fixture" };
        }
      },
    };
  });

  await page.goto(origin);
  await page.evaluate(async (targetScreen) => {
    const { session } = await import("/src/lib/session.svelte.ts");
    const { router } = await import("/src/lib/router.svelte.ts");
    await session.connect("MOCK", 5555);
    router.reset("dashboard");
    if (targetScreen !== "dashboard") router.navigate(targetScreen);
  }, screen);
  return page;
}

test("mobile Dashboard surfaces Trim RAM and measured Clear caches results", async (t) => {
  const page = await openScreen(t, "dashboard");
  await page.locator(".actions-grid").waitFor();
  await page.getByRole("button", { name: /Trim RAM/ }).click();
  await page.getByText("Trimmed 3 background process(es) (42.5 MB more MemAvailable).").waitFor();

  await page.getByRole("button", { name: /Clear caches/ }).click();
  await page.getByText("App caches cleared (118.4 MB freed on /data); fstrim completed.").waitFor();
});

test("mobile Diagnostics runs buffering check, crash digest, RAM trim, and update reclaim on demand", async (t) => {
  const page = await openScreen(t, "diagnostics");
  await page.getByRole("heading", { name: "Diagnostics", exact: true }).waitFor();

  // Do not run optional expensive commands automatically on mount.
  const initialCmds = await page.evaluate(() => window.__DIAG_CALLS__.map((c) => c.command));
  for (const cmd of [
    "network_check",
    "crash_digest",
    "list_disabled_system_updates",
    "trim_memory",
  ]) {
    assert.equal(initialCmds.includes(cmd), false, `${cmd} must not run on mount`);
  }

  // RAM trim + Storage cache clear + Disabled system updates reclaim
  await page.getByRole("button", { name: /Trim background RAM/ }).click();
  await page.getByText("Trimmed 3 background process(es) (42.5 MB more MemAvailable).").first().waitFor();

  await page.getByRole("button", { name: /Clear caches/ }).click();
  await page.getByText("App caches cleared (118.4 MB freed on /data); fstrim completed.").first().waitFor();

  await page.getByRole("button", { name: /Scan disabled app updates/ }).click();
  await page.getByText("YouTube", { exact: true }).waitFor();
  await page.getByRole("button", { name: /Reclaim \(1\)/ }).click();
  const reclaimDialog = page.getByRole("dialog", { name: "Reclaim disabled app updates?" });
  await reclaimDialog.getByText(/permanently deletes.*saved data/i).waitFor();
  await reclaimDialog.getByText(/logins/i).waitFor();
  await reclaimDialog.getByRole("button", { name: "Reclaim updates", exact: true }).click();
  await page.getByText("Reclaimed updates for 1 disabled app(s) (100.0 MB freed on /data).").first().waitFor();
  await page.getByText("Update removed; app remains disabled.").waitFor();
  const reclaimArgs = await page.evaluate(
    () => window.__DIAG_CALLS__.find((c) => c.command === "reclaim_disabled_system_updates")?.args,
  );
  assert.deepEqual(reclaimArgs?.packages, ["com.google.android.youtube.tv"]);

  // Buffering check verdict
  await page.getByRole("button", { name: "Run buffering check" }).click();
  await page.getByText("Weak Wi-Fi signal (-78 dBm, 39 Mbps, 2.4 GHz) is dropping traffic").waitFor();

  // Crash digest + uptime >= 14d + Force Stop + confirmed non-system Clear Data
  await page.getByRole("button", { name: "Scan crashes" }).click();
  await page.getByText("16 days").waitFor();
  await page.getByText("2026-11-22").waitFor();
  await page.getByText("Long uptime notice").waitFor();

  const plexRow = page.locator(".crash-row", { hasText: "com.plexapp.android" });
  const sysRow = page.locator(".crash-row", { hasText: "com.android.systemui" });
  assert.equal(await plexRow.getByRole("button", { name: /Clear Data/ }).count(), 1);
  assert.equal(await sysRow.getByRole("button", { name: /Clear Data/ }).count(), 0);

  await plexRow.getByRole("button", { name: /Force Stop/ }).click();
  await page.getByText("Force-stopped com.plexapp.android.").first().waitFor();

  await plexRow.getByRole("button", { name: /Clear Data/ }).click();
  await page.getByRole("button", { name: "Cancel", exact: true }).click();
  assert.equal(
    await page.evaluate(() => window.__DIAG_CALLS__.filter((c) => c.command === "clear_app_data").length),
    0,
  );

  await plexRow.getByRole("button", { name: /Clear Data/ }).click();
  await page.getByRole("button", { name: "Clear Data", exact: true }).last().click();
  await page.getByText("Cleared app data for com.plexapp.android.").first().waitFor();

  assert.equal(
    await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth),
    true,
    "mobile Diagnostics stays within viewport width",
  );
});
