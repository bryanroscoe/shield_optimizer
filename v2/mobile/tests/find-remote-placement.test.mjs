import assert from "node:assert/strict";
import { before, after, test } from "node:test";
import { chromium } from "playwright";
import { startViteServer } from "./helpers/vite-harness.mjs";

// Find remote has one home: the last control in each tab screen's header,
// pinned to its right edge. Sub-screens leave it out, so it never moves.
const TAB_SCREENS = ["dashboard", "apps", "tweaks", "remote", "more"];
const SUB_SCREENS = ["diagnostics", "launcher", "files", "logs", "devices", "backups", "shell", "sideload", "snapshots", "riskguide"];

let server, origin, browser;
before(async () => { ({ server, origin } = await startViteServer()); browser = await chromium.launch({ headless: true }); });
after(async () => { await browser?.close(); await server?.close(); });

async function open(t, screen, { width = 384, deviceType = "shield" } = {}) {
  const page = await browser.newPage({ viewport: { width, height: 812 } });
  page.setDefaultTimeout(10000); t.after(() => page.close());
  await page.addInitScript(({ deviceType }) => {
    localStorage.clear();
    window.__TAURI_INTERNALS__ = { invoke: async (command) => {
      switch (command) {
        case "get_entitlement": return "pro";
        case "wireless_connect": return { ok: true };
        case "wireless_status": return { connected: true };
        case "list_devices": return [{ id: 1, serial: "MOCK:5555", name: "Synthetic TV", model: "Fixture TV", status: "device", connection: "network", device_type: deviceType, properties: null }];
        case "health_report": return { ram: { free_mb: 1024, total_mb: 2048 }, storage: { used_percent: 25 }, display: {}, top_memory: [] };
        case "app_list_for_device": case "list_installed_packages": case "list_snapshots": case "list_backups": return [];
        case "package_states": return {};
        case "find_remote": throw Error("The fixture must not ring the remote");
        default: return { ok: true, message: "fixture" };
      }
    } };
  }, { deviceType });
  await page.goto(origin);
  await page.evaluate(async (screen) => {
    const { session } = await import("/src/lib/session.svelte.ts");
    const { router } = await import("/src/lib/router.svelte.ts");
    await session.connect("MOCK", 5555);
    router.reset("dashboard");
    if (screen !== "dashboard") router.navigate(screen);
  }, screen);
  return page;
}

for (const width of [340, 384]) {
  for (const screen of TAB_SCREENS) {
    test(`${screen} at ${width}px: Find remote is the header's last control, at its right edge`, async (t) => {
      const page = await open(t, screen, { width });
      const header = page.locator(".topline").first();
      const find = header.getByRole("button", { name: "Find remote", exact: true });
      await find.waitFor();
      const layout = await header.evaluate((el) => {
        const buttons = [...el.querySelectorAll("button")];
        const last = buttons.at(-1);
        const right = Math.max(...[...el.querySelectorAll("*")].map((n) => n.getBoundingClientRect().right));
        return {
          lastName: last?.getAttribute("aria-label"),
          findRight: last?.getBoundingClientRect().right,
          right,
          headerRight: el.getBoundingClientRect().right,
          fits: el.scrollWidth <= el.clientWidth,
        };
      });
      assert.equal(layout.lastName, "Find remote");
      assert.ok(Math.abs(layout.findRight - layout.right) < 1, `nothing sits right of Find remote (${layout.findRight} vs ${layout.right})`);
      assert.ok(Math.abs(layout.findRight - layout.headerRight) < 1, "Find remote reaches the header's right edge");
      assert.equal(layout.fits, true);
      const box = await find.boundingBox();
      assert.ok(box.width >= 44 && box.height >= 44);
    });
  }
}

for (const screen of SUB_SCREENS) {
  test(`${screen} leaves Find remote out of its header`, async (t) => {
    const page = await open(t, screen);
    const header = page.locator(".topline").first();
    await header.getByRole("button", { name: "Back", exact: true }).waitFor();
    assert.equal(await page.getByRole("button", { name: "Find remote" }).count(), 0);
  });
}

test("a TV that isn't a Shield shows no Find remote on any tab", async (t) => {
  for (const screen of TAB_SCREENS) {
    const page = await open(t, screen, { deviceType: "google_tv" });
    await page.locator(".topline h3, .topline .device-selector").first().waitFor();
    assert.equal(await page.getByRole("button", { name: "Find remote" }).count(), 0, screen);
    await page.close();
  }
});
