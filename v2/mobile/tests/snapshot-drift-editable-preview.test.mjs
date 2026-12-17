import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { chromium } from "playwright";
import { startViteServer } from "./helpers/vite-harness.mjs";

let server;
let browser;
let origin;

before(async () => {
  ({ server, origin } = await startViteServer());
  browser = await chromium.launch({ headless: true });
});

after(async () => {
  await browser?.close();
  await server?.close();
});

const HW_LIVING = "0323220012345";
const HW_BEDROOM = "0323220099999";

async function createPage(t, options = {}) {
  const page = await browser.newPage({ viewport: { width: 390, height: 844 } });
  page.setDefaultTimeout(10000);
  t.after(() => page.close());
  await page.addInitScript((opts) => {
    localStorage.clear();
    window.calls = [];
    window.__TAURI_INTERNALS__ = {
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
                serial: "192.168.1.42:5555",
                name: "Living room Shield",
                model: "SHIELD Android TV",
                status: "device",
                connection: "network",
                device_type: "shield",
                properties: {
                  friendly_name: "Living room Shield",
                  brand: "NVIDIA",
                  model: "SHIELD Android TV",
                  device_codename: "mdarcy",
                  manufacturer: "NVIDIA",
                  android_release: "11",
                  sdk_level: "30",
                  build_id: "PPR1.180610.011",
                  board_platform: "tegra",
                  characteristics: "tv",
                  serial_number: opts.deviceHw ?? "0323220012345",
                  leanback: true,
                  product: "mdarcy",
                },
              },
            ];
          case "health_report":
            return { ram: { free_mb: 1024 }, storage: {}, display: {}, top_memory: [] };
          case "list_snapshots":
            return opts.snapshots ?? [];
          case "check_snapshot_drift":
            if (opts.driftError) throw opts.driftError;
            return opts.driftReport;
          case "preview_apply":
            return opts.preview;
          case "apply_snapshot":
            return {
              packages_disabled: args.selection?.packages_to_disable ?? [],
              packages_failed: [],
              packages_absent_skipped: [],
              launcher_set: Boolean(args.selection?.apply_launcher),
              launcher_message: args.selection?.apply_launcher ? "Launcher set" : null,
              settings_written: args.selection?.settings_to_write ?? [],
              settings_deleted: args.selection?.settings_to_delete ?? [],
              settings_failed: [],
              summary: "Restore finished.",
            };
          default:
            return { ok: true, message: "done" };
        }
      },
    };
  }, options);
  await page.goto(origin);
  await page.evaluate(async () => {
    const { session } = await import("/src/lib/session.svelte.ts");
    const { router } = await import("/src/lib/router.svelte.ts");
    window.session = session;
    window.router = router;
    await session.connect("192.168.1.42", 5555);
    router.navigate("snapshots");
  });
  return page;
}

test("mobile Snapshots: Check for drift strictly requires same hardware_id and opens Preview restore", async (t) => {
  const snapshots = [
    {
      path: "/data/living.json",
      filename: "living.json",
      saved_at: "2026-12-01T10:00:00Z",
      label: "Living room — first setup",
      device_name: "Living room Shield",
      device_serial: "192.168.1.42:5555",
      hardware_id: HW_LIVING,
      device_type: "shield",
      disabled_count: 5,
      settings_count: 3,
      launcher: "com.spocky.projengmenu",
    },
    {
      // Same IP address as connected TV, but different hardware_id -> must NOT offer drift check.
      path: "/data/bedroom.json",
      filename: "bedroom.json",
      saved_at: "2026-11-20T10:00:00Z",
      label: "Bedroom Shield",
      device_name: "Bedroom Shield",
      device_serial: "192.168.1.42:5555",
      hardware_id: HW_BEDROOM,
      device_type: "shield",
      disabled_count: 3,
      settings_count: 2,
      launcher: null,
    },
    {
      // Legacy snapshot with no hardware_id -> must NOT offer drift check.
      path: "/data/legacy.json",
      filename: "legacy.json",
      saved_at: "2026-10-01T10:00:00Z",
      label: "Legacy backup",
      device_name: "Living room Shield",
      device_serial: "192.168.1.42:5555",
      hardware_id: null,
      device_type: "shield",
      disabled_count: 2,
      settings_count: 1,
      launcher: null,
    },
  ];

  const page = await createPage(t, {
    deviceHw: HW_LIVING,
    snapshots,
    driftReport: {
      snapshot_name: "Living room — first setup",
      device_name: "Living room Shield",
      android_version: "11",
      update_context: "firmware built Dec 10, 2025",
      items: [
        {
          kind: "app",
          key: "com.nvidia.stats",
          label: "Nvidia Telemetry",
          change: "re-enabled",
          expected: "disabled",
          actual: "enabled",
        },
        {
          kind: "setting",
          key: "global.window_animation_scale",
          label: "Window animation scale",
          change: "changed",
          expected: "0.5×",
          actual: "1×",
        },
      ],
    },
    preview: {
      cross_device_warning: null,
      packages_to_disable: ["com.nvidia.stats", "com.google.android.feedback"],
      packages_already_disabled: [],
      packages_not_installed: [],
      launcher_to_set: "com.spocky.projengmenu",
      current_launcher: "com.google.android.tvlauncher",
      launcher_not_installed: null,
      launcher_disabled: null,
      packages_kept: [],
      packages_protected: [{ package: "com.android.systemui", reason: "Android System UI" }],
      settings_to_write: {
        "global.window_animation_scale": "0.5",
        "global.hdmi_control_enabled": "0",
      },
      settings_to_delete: ["global.encoded_surround_output"],
      settings_already_set: [],
      current_values: {
        "global.window_animation_scale": "1.0",
        "global.hdmi_control_enabled": "1",
        "global.encoded_surround_output": "3",
      },
    },
  });

  await page.locator(".snap-card").first().waitFor();
  // Only the first snapshot (matching hardware_id) offers Check for drift.
  assert.equal(await page.getByRole("button", { name: /Check for drift/i }).count(), 1);
  assert.equal(await page.getByRole("button", { name: /^Preview restore$/i }).count(), 3);

  await page.getByRole("button", { name: /Check for drift/i }).click();
  const driftCard = page.locator('[data-drift-status="drifted"]');
  await driftCard.waitFor();
  const driftText = (await driftCard.innerText()).replace(/\s+/g, " ");
  assert.match(driftText, /2 changes since this snapshot/);
  assert.match(driftText, /Living room Shield · Android 11 · firmware built Dec 10, 2025/);
  assert.match(driftText, /APP Nvidia Telemetry re-enabled · disabled → enabled/);
  assert.match(driftText, /SETTING Window animation scale · 0\.5× → 1×/);
  assert.match(driftText, /It never uninstalls apps/);

  // Preview restore… opens the editable preview sheet.
  await driftCard.getByRole("button", { name: /Preview restore…/i }).click();
  const dialog = page.locator(".plan-card");
  await dialog.waitFor();

  // Protected item cannot be toggled on (no checkbox in No change list).
  assert.equal(await dialog.getByRole("list", { name: "No change" }).locator('input[type="checkbox"]').count(), 0);

  // Uncheck one app, the launcher, one setting write, and the setting reset.
  await dialog.getByRole("checkbox", { name: "Apply com.google.android.feedback" }).uncheck();
  await dialog.getByRole("checkbox", { name: "Apply Home app" }).uncheck();
  await dialog.getByRole("checkbox", { name: "Apply global.hdmi_control_enabled" }).uncheck();
  await dialog.getByRole("checkbox", { name: "Apply global.encoded_surround_output" }).uncheck();

  assert.match(await dialog.locator(".plan-summary").innerText(), /4 skipped/);
  const restoreBtn = dialog.getByRole("button", { name: "Restore (2)", exact: true });
  await restoreBtn.waitFor();
  assert.equal(await restoreBtn.isDisabled(), false);

  // Unchecking the remaining two disables Restore.
  await dialog.getByRole("checkbox", { name: "Apply com.nvidia.stats" }).uncheck();
  await dialog.getByRole("checkbox", { name: "Apply global.window_animation_scale" }).uncheck();
  assert.equal(await dialog.getByRole("button", { name: /^Restore/ }).isDisabled(), true);

  // Re-check two items and apply.
  await dialog.getByRole("checkbox", { name: "Apply com.nvidia.stats" }).check();
  await dialog.getByRole("checkbox", { name: "Apply global.window_animation_scale" }).check();
  await dialog.getByRole("button", { name: "Restore (2)", exact: true }).click();
  await dialog.waitFor({ state: "detached" });
  assert.equal(await page.getByText(/didn't restore/i).count(), 0);
  assert.equal(await page.getByText(/wasn't set as Home/i).count(), 0);

  const applyCalls = await page.evaluate(() => window.calls.filter((c) => c.command === "apply_snapshot"));
  assert.equal(applyCalls.length, 1);
  assert.deepEqual(applyCalls[0].args.selection, {
    packages_to_disable: ["com.nvidia.stats"],
    apply_launcher: false,
    settings_to_write: ["global.window_animation_scale"],
    settings_to_delete: [],
  });
});

test("mobile Snapshots: clean drift check renders ok callout", async (t) => {
  const page = await createPage(t, {
    deviceHw: HW_LIVING,
    snapshots: [
      {
        path: "/data/bedroom-clean.json",
        filename: "bedroom-clean.json",
        saved_at: "2026-12-01T10:00:00Z",
        label: "Bedroom — first setup",
        device_name: "Bedroom Shield",
        device_serial: "192.168.1.42:5555",
        hardware_id: HW_LIVING,
        device_type: "shield",
        disabled_count: 5,
        settings_count: 3,
        launcher: null,
      },
    ],
    driftReport: {
      snapshot_name: "Bedroom — first setup",
      device_name: "Bedroom Shield",
      android_version: "11",
      update_context: null,
      items: [],
    },
  });

  await page.getByRole("button", { name: /Check for drift/i }).click();
  const clean = page.locator('[data-drift-status="clean"]');
  await clean.waitFor();
  assert.match(await clean.innerText(), /Bedroom Shield matches 'Bedroom — first setup'\./);
});
