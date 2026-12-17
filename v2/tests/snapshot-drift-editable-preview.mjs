import { freePort } from "./lib/free-port.mjs";
import assert from "node:assert/strict";
import { realpath } from "node:fs/promises";
import { resolve } from "node:path";

process.env.VITE_DEMO = "1";
const { createServer } = await import("vite");
const { chromium } = await import("playwright");
const root = resolve(import.meta.dirname, "..");

let server;
let browser;

try {
  server = await createServer({
    root,
    cacheDir: resolve(root, "node_modules/.vite-snapshot-drift"),
    server: {
      host: "127.0.0.1",
      port: await freePort(),
      strictPort: true,
      hmr: false,
      fs: { allow: [root, await realpath(resolve(root, "node_modules"))] },
    },
  });
  await server.listen();
  const base = `http://127.0.0.1:${server.httpServer.address().port}`;
  browser = await chromium.launch();
  const context = await browser.newContext({ viewport: { width: 1280, height: 1000 } });
  const page = await context.newPage();
  page.setDefaultTimeout(10000);
  const errors = [];
  page.on("pageerror", (err) => errors.push(err.message));

  await page.goto(base, { waitUntil: "networkidle" });
  await page.evaluate(() => {
    const original = window.__TAURI_INTERNALS__.invoke;
    window.__DRIFT_TEST__ = { applyCalls: [], driftMode: "drifted" };
    window.__TAURI_INTERNALS__.invoke = async (command, args) => {
      if (command === "check_snapshot_drift" && window.__DRIFT_TEST__.driftMode === "clean") {
        const res = await original(command, args);
        return { ...res, items: [], update_context: null };
      }
      if (command === "apply_snapshot") {
        window.__DRIFT_TEST__.applyCalls.push(args);
      }
      return original(command, args);
    };
  });

  // 1. Global Snapshots page: only the same-hardware-id snapshot gets Check for drift.
  await page.getByRole("link", { name: "Snapshots", exact: true }).click();
  await page.locator(".snap-table").waitFor();
  assert.equal(
    await page.getByRole("button", { name: /Check for drift/i }).count(),
    1,
    "only snapshots matching a connected TV's hardware_id offer Check for drift",
  );

  // Trigger drift check and verify drifted panel + Preview restore… flow.
  await page.getByRole("button", { name: /Check for drift/i }).click();
  const globalDrift = page.locator('[data-drift-status="drifted"]');
  await globalDrift.waitFor();
  const globalDriftText = (await globalDrift.innerText()).replace(/\s+/g, " ");
  assert.match(globalDriftText, /4 changes since this snapshot/);
  assert.match(globalDriftText, /NVIDIA SHIELD Android TV · Android 11 · firmware built Dec 10, 2025/);
  assert.match(globalDriftText, /APP Google Feedback re-enabled · disabled → enabled/);
  assert.match(globalDriftText, /SETTING Window animation scale · 0\.5× → 1×/);
  assert.match(globalDriftText, /It never uninstalls apps/);

  // Open Preview restore… from drift panel and edit row selections.
  await globalDrift.getByRole("button", { name: /Preview restore…/i }).click();
  await page.locator(".preview-panel .plan-table").waitFor();
  await page.getByRole("checkbox", { name: "Apply disable com.android.printspooler" }).uncheck();
  await page.getByRole("checkbox", { name: "Apply disable com.google.android.videos" }).uncheck();
  await page.getByRole("checkbox", { name: "Apply disable com.google.android.music" }).uncheck();
  await page.getByRole("checkbox", { name: "Apply setting global.hdmi_control_enabled" }).uncheck();
  await page.getByRole("checkbox", { name: "Apply setting secure.match_content_frame_rate" }).uncheck();
  await page.getByRole("checkbox", { name: "Apply reset global.encoded_surround_output" }).uncheck();

  const globalRestoreBtn = page.getByRole("button", { name: "Restore selected (2 of 8)", exact: true });
  await globalRestoreBtn.waitFor();
  page.once("dialog", (d) => d.accept());
  await globalRestoreBtn.click();
  await page.getByRole("button", { name: "Restored", exact: true }).waitFor();

  // Clean match state on global Snapshots page.
  await page.evaluate(() => { window.__DRIFT_TEST__.driftMode = "clean"; });
  await page.getByRole("button", { name: /Check for drift/i }).click();
  const globalClean = page.locator('[data-drift-status="clean"]');
  await globalClean.waitFor();
  assert.match(await globalClean.innerText(), /NVIDIA SHIELD Android TV matches 'After debloat \+ Projectivy'\./);

  // 2. Device Snapshot tab: same hardware-id gating, drift panel, and editable restore preview.
  await page.evaluate(() => { window.__DRIFT_TEST__.driftMode = "drifted"; });
  await page.getByRole("link", { name: "Devices", exact: true }).click();
  await page.getByText("NVIDIA SHIELD", { exact: false }).first().click();
  await page.locator("#tab-snapshot").click();
  await page.locator(".snap-list li").first().waitFor();
  assert.equal(
    await page.getByRole("button", { name: /Check for drift/i }).count(),
    1,
    "device Snapshot tab only offers Check for drift on snapshots of this hardware_id",
  );
  await page.getByRole("button", { name: /Check for drift/i }).click();
  const deviceDrift = page.locator('[data-drift-status="drifted"]');
  await deviceDrift.waitFor();
  await deviceDrift.getByRole("button", { name: /Preview restore…/i }).click();
  await page.locator(".plan-table").waitFor();

  // Deselect all -> Restore button disabled.
  await page.getByRole("checkbox", { name: "Select all changes" }).uncheck();
  assert.equal(await page.locator(".apply-btn").isDisabled(), true);

  // Select 1 app and 1 setting -> apply and verify selection payload.
  await page.getByRole("checkbox", { name: "Apply disable com.google.android.feedback" }).check();
  await page.getByRole("checkbox", { name: "Apply setting global.window_animation_scale" }).check();
  const deviceRestoreBtn = page.getByRole("button", { name: "Restore selected (2 of 8)", exact: true });
  await deviceRestoreBtn.waitFor();
  page.once("dialog", (d) => d.accept());
  await deviceRestoreBtn.click();
  await page.getByRole("button", { name: "Restored", exact: true }).waitFor();

  const applyCalls = await page.evaluate(() => window.__DRIFT_TEST__.applyCalls);
  assert.equal(applyCalls.length, 2);
  for (const call of applyCalls) {
    assert.deepEqual(call.selection, {
      packages_to_disable: ["com.google.android.feedback"],
      apply_launcher: false,
      settings_to_write: ["global.window_animation_scale"],
      settings_to_delete: [],
    });
  }
  assert.deepEqual(errors, []);
  console.log("PASS: desktop global Snapshots & device Snapshot tab drift check + editable restore preview.");
} finally {
  await browser?.close();
  await server?.close();
}
