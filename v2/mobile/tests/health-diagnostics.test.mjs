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
              message: "Asked 3 background processes to free up RAM. 42.5 MB more RAM is available.",
            };
          case "trim_caches":
            return {
              ok: true,
              fstrim_ok: true,
              before_available_mb: 2457.6,
              after_available_mb: 2576.0,
              freed_mb: 118.4,
              message: "Caches cleared. 118.4 MB freed.",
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
                headline: "Weak Wi-Fi may be causing delays",
                detail: "40% of router checks got no reply (-78 dBm, 39 Mbps, 2.4 GHz). Try moving the router closer or connecting the TV with Ethernet.",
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
                  message: "Update removed. App is disabled.",
                },
              ],
              message: "Removed updates from 1 app. It is disabled. 100.0 MB freed.",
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
  await page.getByText("Asked 3 background processes to free up RAM. 42.5 MB more RAM is available.").waitFor();

  await page.getByRole("button", { name: /Clear caches/ }).click();
  await page.getByText("Caches cleared. 118.4 MB freed.").waitFor();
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
    "trim_caches",
    "media_report",
    "resource_sample",
  ]) {
    assert.equal(initialCmds.includes(cmd), false, `${cmd} must not run on mount`);
  }

  // RAM trim + Storage cache clear (toast only on success, no duplicate inline paragraph)
  await page.getByRole("button", { name: "Trim RAM on this TV" }).click();
  await page.getByText("Asked 3 background processes to free up RAM. 42.5 MB more RAM is available.").first().waitFor();
  assert.equal(
    await page.getByRole("region", { name: "RAM usage" }).getByText("Asked 3 background processes to free up RAM. 42.5 MB more RAM is available.").count(),
    0,
  );

  await page.getByRole("button", { name: /Clear caches/ }).click();
  await page.getByText("Caches cleared. 118.4 MB freed.").first().waitFor();
  assert.equal(
    await page.getByRole("region", { name: "Storage usage" }).getByText("Caches cleared. 118.4 MB freed.").count(),
    0,
  );

  // Disabled app updates moved to its own card under On-demand checks
  const updatesCard = page.getByRole("region", { name: "Disabled app updates" });
  await updatesCard.getByRole("button", { name: "Scan disabled app updates" }).click();
  await updatesCard.getByText("YouTube", { exact: true }).waitFor();
  await updatesCard.getByText(/permanently deletes saved logins, settings and downloads/i).waitFor();
  await updatesCard.getByRole("button", { name: "Reclaim updates for 1 disabled app" }).click();
  const reclaimDialog = page.getByRole("dialog", { name: "Remove updates and erase app data?" });
  await reclaimDialog.getByText(/permanently deletes saved logins, settings and downloads/i).waitFor();
  await reclaimDialog.getByRole("button", { name: "Remove updates and data", exact: true }).click();
  await page.getByText("Removed updates from 1 app. It is disabled. 100.0 MB freed.").first().waitFor();
  await updatesCard.getByText("Update removed. App is disabled.").waitFor();
  const reclaimArgs = await page.evaluate(
    () => window.__DIAG_CALLS__.find((c) => c.command === "reclaim_disabled_system_updates")?.args,
  );
  assert.deepEqual(reclaimArgs?.packages, ["com.google.android.youtube.tv"]);

  // Buffering check verdict
  await page.getByRole("button", { name: "Check for buffering problems" }).click();
  await page.getByText("Weak Wi-Fi may be causing delays").waitFor();

  // Crash digest + uptime >= 14d + Force Stop + confirmed non-system Clear Data
  await page.getByRole("button", { name: "Scan crashes and freezes" }).click();
  await page.getByText("16 days", { exact: true }).waitFor();
  await page.getByText("2026-11-22").waitFor();
  await page.getByText("Try restarting the TV").waitFor();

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

test("Diagnostics handles negative/failed RAM trim and unverified disabled-update reclaim warning", async (t) => {
  const page = await openScreen(t, "diagnostics");
  await page.evaluate(() => {
    const orig = window.__TAURI_INTERNALS__.invoke;
    window.__DIAG_RAM_MODE__ = "negative";
    window.__TAURI_INTERNALS__.invoke = async (command, args) => {
      if (command === "trim_memory") {
        if (window.__DIAG_RAM_MODE__ === "negative") {
          return {
            ok: true,
            trimmed_count: 2,
            trimmed_processes: ["com.a", "com.b"],
            before_available_mb: 1077.0,
            after_available_mb: 1075.3,
            delta_mb: -1.7,
            message: "Asked 2 background processes to free up RAM. No extra RAM was available right away.",
          };
        }
        return {
          ok: false,
          trimmed_count: 0,
          trimmed_processes: [],
          before_available_mb: 1077.0,
          after_available_mb: 1077.0,
          delta_mb: 0,
          message: "Couldn't trim background RAM. Try again.",
        };
      }
      if (command === "reclaim_disabled_system_updates") {
        await new Promise((resolve) => { window.__FINISH_RECLAIM__ = resolve; });
        return {
          ok: false,
          reclaimed_count: 0,
          failed_count: 1,
          before_available_mb: 2457.6,
          after_available_mb: 2557.6,
          reclaimed_mb: 100.0,
          packages: [
            {
              package: "com.google.android.youtube.tv",
              ok: false,
              data_app_removed: true,
              remained_disabled: false,
              message: "Update removed. Couldn't confirm the app is disabled. Check it in Apps.",
            },
          ],
          message: "Couldn't finish any of the selected apps. Check the results below.",
        };
      }
      return orig(command, args);
    };
  });

  await page.getByRole("button", { name: "Trim RAM on this TV" }).click();
  await page.getByText("Asked 2 background processes to free up RAM. No extra RAM was available right away.").waitFor();
  assert.equal(await page.getByText(/MemAvailable/).count(), 0);

  await page.evaluate(() => { window.__DIAG_RAM_MODE__ = "fail"; });
  await page.getByRole("button", { name: "Trim RAM on this TV" }).click();
  await page.getByRole("region", { name: "RAM usage" }).getByRole("alert").filter({ hasText: "Couldn't trim background RAM. Try again." }).waitFor();

  const card = page.getByRole("region", { name: "Disabled app updates" });
  await card.getByRole("button", { name: "Scan disabled app updates" }).click();
  await card.getByRole("button", { name: "Reclaim updates for 1 disabled app" }).click();
  const clearCaches = page.getByRole("button", { name: "Clear caches" });
  assert.equal(await clearCaches.isEnabled(), true);
  await page.getByRole("button", { name: "Remove updates and data", exact: true }).click();
  await page.waitForFunction(() => !!window.__FINISH_RECLAIM__);
  assert.equal(await clearCaches.isDisabled(), true, "Clear caches waits for update removal");
  await page.evaluate(() => window.__FINISH_RECLAIM__());
  await card.getByRole("alert").filter({ hasText: /couldn't confirm it stayed disabled/i }).waitFor();
});
