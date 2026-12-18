// Mobile regressions (#460):
// 1. Dashboard TV menu -> Disconnect asks for confirmation before dropping the TV.
// 2. Onboarding discovery calls unverified adverts "device(s)" instead of "new TV".
// 3. Remote Send text modal tracks window.visualViewport so input + Send/Cancel stay above the soft keyboard.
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

function installBackend({ discoveries = [] } = {}) {
  localStorage.clear();
  localStorage.setItem("atv.autoConnect.v1", "0");
  window.calls = [];
  window.active = null;
  window.discoveries = discoveries;

  let vvHeight = window.innerHeight;
  let vvOffsetTop = 0;
  const vv = new EventTarget();
  Object.defineProperties(vv, {
    width: { get: () => window.innerWidth, enumerable: true },
    height: { get: () => vvHeight, enumerable: true },
    offsetTop: { get: () => vvOffsetTop, enumerable: true },
    offsetLeft: { get: () => 0, enumerable: true },
    pageTop: { get: () => vvOffsetTop, enumerable: true },
    pageLeft: { get: () => 0, enumerable: true },
    scale: { get: () => 1, enumerable: true },
  });
  Object.defineProperty(window, "visualViewport", {
    configurable: true,
    get: () => vv,
  });
  window.__setVisualViewport = (height, offsetTop = 0) => {
    vvHeight = height;
    vvOffsetTop = offsetTop;
    vv.dispatchEvent(new Event("resize"));
  };

  window.__TAURI_INTERNALS__ = {
    invoke: async (command, args) => {
      window.calls.push({ command, args });
      switch (command) {
        case "get_entitlement":
          return "pro";
        case "telemetry_settings":
          return { enabled: false, available: false, notice_seen: true };
        case "phone_network":
          return "local";
        case "telemetry_action":
        case "telemetry_error":
          return null;
        case "wireless_discover":
          return { devices: window.discoveries, message: "" };
        case "wireless_connect":
          window.active = { host: args.host, port: args.port };
          return { ok: true, message: `Connected to ${args.host}:${args.port}.` };
        case "wireless_disconnect":
          window.active = null;
          return { ok: true, message: "Disconnected." };
        case "wireless_status":
          return window.active ? { connected: true } : { connected: false };
        case "list_devices":
          return window.active
            ? [{
                id: 1,
                serial: `${window.active.host}:${window.active.port}`,
                name: "Living Room Shield",
                model: "SHIELD Android TV",
                status: "device",
                connection: "network",
                device_type: "shield",
                tv_evidence: "tv",
                support: { tier: "fully_supported", note: "Tested." },
                properties: {
                  friendly_name: "Living Room Shield",
                  brand: "NVIDIA",
                  model: "SHIELD Android TV",
                  device_codename: "mdarcy",
                  manufacturer: "NVIDIA",
                  android_release: "11",
                  sdk_level: "30",
                  serial_number: "SHIELD-123",
                },
              }]
            : [];
        case "health_report":
          return {
            ram: { free_mb: 2048, total_mb: 4096 },
            storage: { used_percent: 40 },
            temperature_c: 41,
            display: {},
            top_memory: [],
          };
        case "app_list_for_device":
        case "list_launchable_apps":
          return [];
        case "package_states":
          return {};
        case "remote_warm":
          return { ok: true, transport: "channel", message: "" };
        case "send_text":
          return { ok: true, transport: "channel", message: "" };
        default:
          return { ok: true, message: "" };
      }
    },
  };
}

async function createPage(t, options = {}) {
  const page = await browser.newPage({
    viewport: { width: 390, height: 844 },
    isMobile: true,
    hasTouch: true,
  });
  t.after(() => page.close());
  page.pageErrors = [];
  page.on("pageerror", (e) => page.pageErrors.push(e.message));
  await page.addInitScript(installBackend, options);
  await page.goto(origin, { waitUntil: "networkidle" });
  await page.evaluate(async () => {
    const { session } = await import("/src/lib/session.svelte.ts");
    const { router } = await import("/src/lib/router.svelte.ts");
    window.session = session;
    window.router = router;
  });
  return page;
}

test("Dashboard TV menu Disconnect asks for confirmation before disconnecting", async (t) => {
  const page = await createPage(t);
  await page.evaluate(async () => {
    await window.session.connect("192.168.1.42", 5555);
    window.router.reset("dashboard");
  });
  await page.locator(".device-selector").waitFor();

  await page.locator(".device-selector").click();
  await page.getByRole("button", { name: /Disconnect/ }).click();

  const dialog = page.getByRole("dialog", { name: "Disconnect from Living Room Shield?" });
  await dialog.waitFor();
  assert.equal(
    await page.evaluate(() => window.calls.filter((c) => c.command === "wireless_disconnect").length),
    0,
    "disconnect does not fire before confirmation",
  );

  // Cancel keeps the TV connected and leaves the Dashboard open.
  await dialog.getByRole("button", { name: "Cancel", exact: true }).click();
  await dialog.waitFor({ state: "detached" });
  assert.equal(await page.evaluate(() => window.session.isConnected), true);
  assert.equal(await page.evaluate(() => window.router.current), "dashboard");
  assert.equal(
    await page.evaluate(() => window.calls.filter((c) => c.command === "wireless_disconnect").length),
    0,
  );

  // Confirming Disconnect tears down the session and returns to onboarding.
  await page.locator(".device-selector").click();
  await page.getByRole("button", { name: /Disconnect/ }).click();
  const dialog2 = page.getByRole("dialog", { name: "Disconnect from Living Room Shield?" });
  await dialog2.waitFor();
  await dialog2.getByRole("button", { name: "Disconnect", exact: true }).click();
  await page.waitForFunction(() => window.router.current === "onboarding");
  assert.equal(
    await page.evaluate(() => window.calls.filter((c) => c.command === "wireless_disconnect").length),
    1,
  );
  assert.deepEqual(page.pageErrors, []);
});

test("Onboarding labels unverified adverts as new devices rather than new TVs", async (t) => {
  const page = await createPage(t, {
    discoveries: [
      { name: "adb-phone-1", host: "192.168.1.77", port: 37111, service: "_adb-tls-connect._tcp.", friendly_name: null },
      { name: "Living Room", host: "192.168.1.42", port: 5555, service: "_adb._tcp.", friendly_name: "Living Room" },
    ],
  });
  await page.getByRole("button", { name: /Scan network/ }).click();
  await page.getByText("2 new devices", { exact: true }).waitFor();
  assert.equal(await page.getByText(/new TV/i).count(), 0);
  assert.deepEqual(page.pageErrors, []);
});

test("Remote Send text modal stays completely inside shrinking visualViewport above soft keyboard", async (t) => {
  const page = await createPage(t);
  await page.evaluate(async () => {
    await window.session.connect("192.168.1.42", 5555);
    window.router.reset("remote");
  });
  await page.getByRole("heading", { name: "Remote", exact: true }).waitFor();

  await page.getByRole("button", { name: "Keyboard input", exact: true }).click();
  const dialog = page.getByRole("dialog", { name: "Send text to TV" });
  await dialog.waitFor();

  // Shrink visualViewport to simulate a soft keyboard occupying the lower half.
  const keyboardViewportHeight = 320;
  await page.evaluate((h) => window.__setVisualViewport(h, 0), keyboardViewportHeight);
  await page.waitForFunction(
    (h) => {
      const overlay = document.querySelector(".modal-overlay");
      return overlay && Math.round(overlay.getBoundingClientRect().height) <= h;
    },
    keyboardViewportHeight,
  );

  for (const target of [
    dialog,
    dialog.getByRole("textbox", { name: "Text to send" }),
    dialog.getByRole("button", { name: "Send text", exact: true }),
    dialog.getByRole("button", { name: "Cancel", exact: true }),
  ]) {
    const box = await target.boundingBox();
    assert.ok(box, "element has a layout box");
    assert.ok(box.y >= 0, `expected y >= 0, got ${box.y}`);
    assert.ok(
      box.y + box.height <= keyboardViewportHeight + 1,
      `expected bottom (${box.y + box.height}) <= visualViewport height (${keyboardViewportHeight})`,
    );
  }
  assert.deepEqual(page.pageErrors, []);
});
