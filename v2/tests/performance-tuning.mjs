// Performance & memory tuning controls on the desktop Tweaks tab:
// live readback, all 5 actions, ? HelpTip caveats, pre-Android-10
// disabled states, and narrow 720px layout fit.
//
// Run via `npm run test:performance-tuning` from v2/.
import { freePort } from "./lib/free-port.mjs";
import assert from "node:assert/strict";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const V2 = join(dirname(fileURLToPath(import.meta.url)), "..");

async function main() {
  const previous = new Map(["VITE_DEMO", "TAURI_DEV_HOST"].map((key) => [key, process.env[key]]));
  process.env.VITE_DEMO = "1";
  delete process.env.TAURI_DEV_HOST;
  let server;
  let browser;
  try {
    const { createServer } = await import("vite");
    const { chromium } = await import("playwright");
    server = await createServer({
      root: V2,
      server: { host: "127.0.0.1", port: await freePort(), strictPort: true, hmr: false },
    });
    await server.listen();
    browser = await chromium.launch();
    const page = await browser.newPage({ viewport: { width: 1280, height: 1000 } });
    page.setDefaultTimeout(10000);
    const errors = [];
    page.on("pageerror", (e) => errors.push(e.message));

    const origin = `http://127.0.0.1:${server.httpServer.address().port}`;
    const installInvokeHook = () =>
      page.evaluate(() => {
        const original = window.__TAURI_INTERNALS__.invoke;
        window.__PERF_ACTIONS__ = [];
        window.__FORCE_LEGACY_DEVICE__ = false;
        window.__TAURI_INTERNALS__.invoke = async (command, args) => {
          if (command === "get_tweaks" && window.__FORCE_LEGACY_DEVICE__) {
            const base = await original(command, args);
            return {
              ...base,
              performance: {
                ...base.performance,
                device_config_supported: false,
                max_cached_processes_override: null,
                use_compaction_override: null,
                alarm_backend: "global_constants",
                jobscheduler_wakeups: null,
                jobscheduler_backend: "unsupported",
              },
            };
          }
          if (command === "set_performance_tuning") {
            window.__PERF_ACTIONS__.push(args.action);
          }
          return original(command, args);
        };
      });

    await page.goto(origin, { waitUntil: "networkidle" });
    await page.getByText("NVIDIA SHIELD", { exact: false }).first().click();
    await page.getByRole("tab", { name: "Tweaks", exact: true }).click();
    const initialPanel = page.locator("#tabpanel-tweaks");
    await initialPanel.getByRole("heading", { name: "Cached background processes", exact: true }).waitFor();
    assert.equal(await initialPanel.locator('[data-tweak="cached-process-cap"]').count(), 0, "performance controls hidden by default");

    // Opt in via Settings › Experimental and verify persistence across reload.
    await page.getByRole("link", { name: "Settings" }).click();
    const perfToggle = page.locator("#performance-tuning");
    assert.equal(await perfToggle.isChecked(), false);
    await perfToggle.check();
    assert.equal(await page.evaluate(() => localStorage.getItem("shieldopt.performanceTuning")), "true");

    await page.goto(origin, { waitUntil: "networkidle" });
    await installInvokeHook();

    await page.getByText("NVIDIA SHIELD", { exact: false }).first().click();
    await page.getByRole("tab", { name: "Tweaks", exact: true }).click();
    const panel = page.locator("#tabpanel-tweaks");
    const perfHeading = panel.getByRole("heading", { name: /Performance & memory/ });
    await perfHeading.waitFor();
    assert.equal(await perfHeading.locator(".beta-tag").innerText(), "BETA");

    const capRow = panel.locator('[data-tweak="cached-process-cap"]');
    await capRow.getByText("Up to 32 cached apps", { exact: true }).waitFor();
    await capRow.getByRole("button", { name: "8 apps", exact: true }).click();
    await capRow.getByText("Up to 8 cached apps", { exact: true }).waitFor();
    await capRow.getByRole("button", { name: "4 apps", exact: true }).click();
    await capRow.getByText("Up to 4 cached apps", { exact: true }).waitFor();
    await capRow.getByRole("button", { name: "Reset", exact: true }).click();
    await capRow.getByText("Up to 32 cached apps", { exact: true }).waitFor();

    const compactionRow = panel.locator('[data-tweak="app-compaction"]');
    await compactionRow.getByRole("button", { name: "On", exact: true }).click();
    await compactionRow.getByText("Enabled", { exact: true }).waitFor();
    await compactionRow.getByRole("button", { name: "Reset", exact: true }).click();
    await compactionRow.getByText("Disabled", { exact: true }).waitFor();

    const restartsRow = panel.locator('[data-tweak="slow-service-restarts"]');
    await restartsRow.getByRole("button", { name: "On", exact: true }).click();
    await restartsRow.getByText("On", { exact: true }).first().waitFor();

    const cpuRow = panel.locator('[data-tweak="bg-cpu-limit"]');
    await cpuRow.getByRole("button", { name: "On", exact: true }).click();
    await cpuRow.getByText("On", { exact: true }).first().waitFor();

    const wakeupsRow = panel.locator('[data-tweak="fewer-wakeups"]');
    await wakeupsRow.getByRole("button", { name: "On", exact: true }).click();
    await wakeupsRow.getByText("On", { exact: true }).first().waitFor();

    // Check HelpTip popover opens via click and discloses Phenotype caveat.
    await capRow.getByRole("button", { name: "About Background process cap", exact: true }).click();
    const capHelp = page.getByRole("region", { name: "Background process cap", exact: true });
    await capHelp.getByText(/Phenotype/).waitFor();
    await page.keyboard.press("Escape");
    await capHelp.waitFor({ state: "hidden" });

    // Check 720px narrow width does not overflow horizontally.
    await page.setViewportSize({ width: 720, height: 1000 });
    const overflow = await page.evaluate(() => ({
      scroll: document.documentElement.scrollWidth,
      client: document.documentElement.clientWidth,
    }));
    assert.ok(overflow.scroll <= overflow.client, `720px layout overflowed: ${JSON.stringify(overflow)}`);

    // Check pre-Android-10 fallback disables device_config rows while keeping constants active.
    await page.evaluate(() => { window.__FORCE_LEGACY_DEVICE__ = true; });
    await panel.getByRole("button", { name: "Refresh", exact: true }).click();
    await capRow.getByText("Requires Android 10+ (device_config unavailable on this TV).", { exact: true }).waitFor();
    assert.equal(await capRow.getByRole("button", { name: "8 apps", exact: true }).isDisabled(), true);
    assert.equal(await compactionRow.getByRole("button", { name: "On", exact: true }).isDisabled(), true);
    assert.equal(await restartsRow.getByRole("button", { name: "On", exact: true }).isDisabled(), false);
    assert.equal(await wakeupsRow.getByRole("button", { name: "On", exact: true }).isDisabled(), false);

    const actions = await page.evaluate(() => window.__PERF_ACTIONS__);
    assert.equal(actions.length, 8);

    // Turning the experimental toggle back off hides Performance & memory again.
    await page.getByRole("link", { name: "Settings" }).click();
    await page.locator("#performance-tuning").uncheck();
    assert.equal(await page.evaluate(() => localStorage.getItem("shieldopt.performanceTuning")), "false");
    await page.getByRole("link", { name: "Devices" }).click();
    await page.getByText("NVIDIA SHIELD", { exact: false }).first().click();
    await page.getByRole("tab", { name: "Tweaks", exact: true }).click();
    await page.locator("#tabpanel-tweaks").getByRole("heading", { name: "Cached background processes", exact: true }).waitFor();
    assert.equal(await page.locator('[data-tweak="cached-process-cap"]').count(), 0);

    assert.deepEqual(errors, [], `page errors: ${errors.join("\n")}`);
    console.log("Performance tuning desktop test passed: opt-in Beta flag, all 5 controls, HelpTip caveats, 720px fit, and legacy Android 9 handling.");
  } finally {
    await browser?.close().catch((e) => console.error("browser cleanup failed", e));
    await server?.close().catch((e) => console.error("Vite cleanup failed", e));
    for (const [key, value] of previous) {
      if (value === undefined) delete process.env[key];
      else process.env[key] = value;
    }
  }
}

main().catch((error) => {
  console.error(error);
  process.exitCode = 1;
});
