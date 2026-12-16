// Remote v2 errors never trip ADB connection-lost detection or trigger ADB redial (SIMULATED).
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { after, before, test } from "node:test";
import { chromium } from "playwright";
import { startViteServer } from "./helpers/vite-harness.mjs";

const ts = (await import(process.env.TYPESCRIPT_MODULE || "typescript")).default;
const compilerOptions = { module: ts.ModuleKind.ES2022, target: ts.ScriptTarget.ES2022 };
const connEventsSrc = await readFile(new URL("../src/lib/connectionEvents.ts", import.meta.url), "utf8");
const connEventsJs = ts.transpileModule(connEventsSrc, { compilerOptions }).outputText;
const { isConnectionLostError } = await import(
  `data:text/javascript;base64,${Buffer.from(connEventsJs).toString("base64")}`
);

const REMOTE2_CODES = [
  "REMOTE2_UNREACHABLE",
  "REMOTE2_TIMEOUT",
  "REMOTE2_NOT_PAIRED",
  "REMOTE2_IDENTITY_CHANGED",
  "REMOTE2_BAD_CODE",
  "REMOTE2_CODE_REJECTED",
  "REMOTE2_PAIRING_CLOSED",
  "REMOTE2_UNSUPPORTED_TV",
  "REMOTE2_NO_TEXT_FIELD",
  "REMOTE2_NOT_READY",
  "REMOTE2_STALE",
  "REMOTE2_LOST",
];

test("isConnectionLostError returns false for every REMOTE2_* error code and true for real ADB loss", () => {
  for (const code of REMOTE2_CODES) {
    // Include real LOST_PATTERNS phrases alongside the code to verify REMOTE2_ guard wins.
    assert.equal(isConnectionLostError(`${code}: Connection to the TV was lost`), false, code);
    assert.equal(isConnectionLostError(`${code}: Not connected to a device.`), false, code);
  }
  assert.equal(isConnectionLostError("Connection to the TV was lost: broken pipe"), true);
  assert.equal(isConnectionLostError("Not connected to a device."), true);
});

let server, browser, origin;
before(async () => {
  ({ server, origin } = await startViteServer());
  browser = await chromium.launch({ headless: true });
});
after(async () => {
  await browser?.close();
  await server?.close();
});

function installBackend(options = {}) {
  localStorage.clear();
  window.wirelessConnectCount = 0;
  window.remote2ConnectCount = 0;
  window.remote2StatusCount = 0;
  window.remote2KeyLog = [];
  window.pendingRemote2Keys = [];
  window.stallRemote2Keys = Boolean(options.stallKeys);
  window.simulateLive = Boolean(options.simulateLive);
  window.failSendKey = Boolean(options.failSendKey);
  window.remote2Saved = [
    {
      id: "r2:bedroom",
      short: "8C3E10",
      name: "Bedroom Google TV",
      lastHost: "192.168.1.88",
      lastPort: 6466,
      model: "Chromecast",
      vendor: "Google",
      pairedAt: "2026-12-10T00:00:00Z",
      lastUsed: "2026-12-10T00:00:00Z",
      adbLink: null,
    },
  ];
  window.remote2Status = {
    tvId: "r2:bedroom",
    generation: 1,
    liveness: options.simulateLive ? "live" : "lost",
    power: "unknown",
    volume: null,
    textField: null,
    currentApp: null,
    lastError: "REMOTE2_LOST: TV went to sleep",
  };
  window.__TAURI_INTERNALS__ = {
    invoke: async (command, args = {}) => {
      switch (command) {
        case "phone_network":
          return { state: "local" };
        case "telemetry_settings":
          return { enabled: false, available: true, notice_seen: true, support_id: null };
        case "get_entitlement":
          return "free";
        case "billing_status":
          return {
            entitlement: "free",
            sources: [],
            distribution: "play",
            license_key_entry: false,
            available: true,
            play: { state: "not_owned" },
            offer: { product_id: "atvopt_pro", formatted_price: "$4.99", title: "Pro", name: "Pro", description: "" },
            tips_available: false,
            tip_offers: [],
            tip_pending: false,
            ack_pending: false,
            product_id: "atvopt_pro",
          };
        case "license_info":
          return null;
        case "wireless_connect":
          window.wirelessConnectCount += 1;
          return { ok: true, message: "Connected." };
        case "wireless_status":
          return { connected: false };
        case "list_devices":
          return [];
        case "remote2_take_launch_target":
          return null;
        case "remote2_list_saved":
          return window.remote2Saved;
        case "remote2_status":
          window.remote2StatusCount += 1;
          return { ...window.remote2Status };
        case "remote2_connect":
          window.remote2ConnectCount += 1;
          if (window.simulateLive) {
            window.remote2Status = {
              tvId: args.tvId,
              generation: args.generation ?? 1,
              liveness: "live",
              power: "on",
              volume: null,
              textField: null,
              currentApp: null,
              lastError: null,
            };
            return { ok: true, code: null, message: "Connected", tv: window.remote2Saved[0] };
          }
          return {
            ok: false,
            code: "REMOTE2_UNREACHABLE",
            message: "REMOTE2_UNREACHABLE: TV didn't answer",
            tv: window.remote2Saved[0],
          };
        case "remote2_send_key":
          window.remote2KeyLog.push({ key: args.key, action: args.action });
          if (window.stallRemote2Keys) {
            return new Promise((resolve) => {
              window.pendingRemote2Keys.push(() =>
                resolve({
                  ok: true,
                  message: "Sent.",
                  transport: "remote2",
                  delivered: "written",
                }),
              );
            });
          }
          if (window.failSendKey || !window.simulateLive) {
            return {
              ok: false,
              message: "REMOTE2_LOST: Connection dropped",
              transport: "remote2",
              delivered: "not-sent",
            };
          }
          return { ok: true, message: "Sent.", transport: "remote2", delivered: "written" };
        default:
          return null;
      }
    },
  };
}

test("Remote v2 failure renders inline remote2 banner without ADB ConnectionBanner or wireless_connect redial", async (t) => {
  const page = await browser.newPage({ viewport: { width: 384, height: 812 }, isMobile: true, hasTouch: true });
  t.after(() => page.close());
  const errors = [];
  page.on("pageerror", (error) => errors.push(error.message));
  t.after(() => assert.deepEqual(errors, [], "no page errors"));

  await page.addInitScript(installBackend);
  await page.goto(origin);

  await page.evaluate(async () => {
    const { remote2 } = await import("/src/lib/remote2.svelte.ts");
    const { router } = await import("/src/lib/router.svelte.ts");
    await remote2.load();
    await remote2.activate("r2:bedroom");
    router.reset("remote");
  });

  await page.locator('[data-testid="remote2-lost-banner"]').waitFor();
  assert.equal(await page.getByText(/isn't responding\. Reconnecting/).count(), 0);
  assert.equal(await page.evaluate(() => window.wirelessConnectCount), 0);
});

test("resume refreshes native status after background suspend and REMOTE2_LOST send surfaces lost banner", async (t) => {
  const page = await browser.newPage({ viewport: { width: 384, height: 812 }, isMobile: true, hasTouch: true });
  t.after(() => page.close());
  const errors = [];
  page.on("pageerror", (error) => errors.push(error.message));
  t.after(() => assert.deepEqual(errors, [], "no page errors"));

  await page.addInitScript(installBackend, { simulateLive: true });
  await page.goto(origin);

  await page.evaluate(async () => {
    const { remote2 } = await import("/src/lib/remote2.svelte.ts");
    const { router } = await import("/src/lib/router.svelte.ts");
    await remote2.load();
    await remote2.activate("r2:bedroom");
    router.reset("remote");
  });

  // Backend quietly suspended while frontend still thinks status is live (no event emitted).
  const wasLive = await page.evaluate(async () => {
    window.remote2Status.liveness = "lost";
    window.remote2StatusCount = 0;
    window.remote2ConnectCount = 0;
    const { remote2 } = await import("/src/lib/remote2.svelte.ts");
    const before = remote2.live;
    await remote2.resume();
    return before;
  });
  assert.equal(wasLive, true);

  assert.equal(await page.evaluate(() => window.remote2StatusCount > 0), true);
  assert.equal(await page.evaluate(() => window.remote2ConnectCount), 1);

  // If a press fails with REMOTE2_LOST while frontend thinks it is live, banner still appears.
  await page.evaluate(() => {
    window.remote2Status.liveness = "lost";
    window.failSendKey = true;
  });
  await page.getByRole("button", { name: "Volume up" }).click();
  await page.locator('[data-testid="remote2-lost-banner"]').waitFor();
});

test("Remote v2 queue reserves slot for D-pad up release and rejects down cleanly at capacity", async (t) => {
  const page = await browser.newPage({ viewport: { width: 384, height: 812 }, isMobile: true, hasTouch: true });
  t.after(() => page.close());
  const errors = [];
  page.on("pageerror", (error) => errors.push(error.message));
  t.after(() => assert.deepEqual(errors, [], "no page errors"));

  await page.addInitScript(installBackend, { simulateLive: true, stallKeys: true });
  await page.goto(origin);

  await page.evaluate(async () => {
    const { remote2 } = await import("/src/lib/remote2.svelte.ts");
    const { router } = await import("/src/lib/router.svelte.ts");
    await remote2.load();
    await remote2.activate("r2:bedroom");
    router.reset("remote");
  });

  const volUp = page.getByRole("button", { name: "Volume up" });
  const dpadUp = page.getByRole("button", { name: "Up", exact: true });
  const dpadDown = page.getByRole("button", { name: "Down", exact: true });

  // 6 queued short commands.
  for (let i = 0; i < 6; i++) {
    await volUp.click();
  }
  // Accepted `down` reaches 7, another short press reaches 8 (queue full), then `pointerup` MUST still send `up`.
  await dpadUp.dispatchEvent("pointerdown");
  await volUp.click();
  await dpadUp.dispatchEvent("pointerup");

  // Drain queued commands sequentially so each promise in `enqueue()` resolves.
  await page.evaluate(async () => {
    while (window.pendingRemote2Keys.length > 0 || window.remote2KeyLog.length < 9) {
      const resolveNext = window.pendingRemote2Keys.shift();
      if (resolveNext) resolveNext();
      await new Promise((r) => setTimeout(r, 10));
    }
  });

  const firstBatch = await page.evaluate(() => [...window.remote2KeyLog]);
  assert.ok(
    firstBatch.some((e) => e.key === "up" && e.action === "down"),
    "down at 6->7 queued is dispatched",
  );
  assert.ok(
    firstBatch.some((e) => e.key === "up" && e.action === "up"),
    "matching up release MUST NOT be dropped even when queuedWork === 8",
  );

  // Reset log; fill queue to 7 short presses -> new `down` must be rejected (no orphaned down or up).
  await page.evaluate(() => {
    window.remote2KeyLog = [];
  });
  for (let i = 0; i < 7; i++) {
    await volUp.click();
  }
  await dpadDown.dispatchEvent("pointerdown");
  await dpadDown.dispatchEvent("pointerup");

  await page.evaluate(async () => {
    while (window.pendingRemote2Keys.length > 0 || window.remote2KeyLog.length < 7) {
      const resolveNext = window.pendingRemote2Keys.shift();
      if (resolveNext) resolveNext();
      await new Promise((r) => setTimeout(r, 10));
    }
  });

  const secondBatch = await page.evaluate(() => [...window.remote2KeyLog]);
  assert.equal(
    secondBatch.some((e) => e.key === "down"),
    false,
    "down when queue >= 7 is rejected without stranding up",
  );
});
