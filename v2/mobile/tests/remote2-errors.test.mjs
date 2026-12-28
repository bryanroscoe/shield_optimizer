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

test("delayed not-sent from TV A after switching to linked TV B never falls back to TV B's ADB session", async (t) => {
  const page = await browser.newPage({ viewport: { width: 384, height: 812 }, isMobile: true, hasTouch: true });
  t.after(() => page.close());
  const errors = [];
  page.on("pageerror", (error) => errors.push(error.message));
  t.after(() => assert.deepEqual(errors, [], "no page errors"));

  await page.addInitScript(() => {
    localStorage.clear();
    window.adbSendKeyCount = 0;
    window.pendingResolveTvA = null;
    const tvA = {
      id: "r2:a",
      short: "AAA111",
      name: "Bedroom TV A",
      lastHost: "192.168.1.10",
      lastPort: 6466,
      model: "Chromecast",
      vendor: "Google",
      pairedAt: "2026-12-10T00:00:00Z",
      lastUsed: "2026-12-10T00:00:00Z",
      adbLink: null,
    };
    const tvB = {
      id: "r2:b",
      short: "BBB222",
      name: "Living Room TV B",
      lastHost: "192.168.1.42",
      lastPort: 6466,
      model: "SHIELD Android TV",
      vendor: "NVIDIA",
      pairedAt: "2026-12-10T00:00:00Z",
      lastUsed: "2026-12-10T00:00:00Z",
      adbLink: { hardwareId: "HW-B", verifiedAt: "2026-12-10T00:00:00Z", method: "adb_loopback" },
    };
    window.remote2Status = {
      tvId: null,
      generation: 0,
      liveness: "idle",
      power: "unknown",
      volume: null,
      textField: null,
      currentApp: null,
      lastError: null,
    };
    window.adbConnected = false;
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
          case "wireless_connect":
            window.adbConnected = true;
            return { ok: true, host: "192.168.1.42", message: "Connected." };
          case "wireless_status":
            return window.adbConnected
              ? { connected: true, serial: "192.168.1.42:5555", host: "192.168.1.42" }
              : { connected: false };
          case "list_devices":
            return window.adbConnected
              ? [
                  {
                    id: 1,
                    serial: "192.168.1.42:5555",
                    status: "device",
                    connection: "network",
                    model: "SHIELD Android TV",
                    product: "mdarcy",
                    device_type: "shield",
                    android_version: "11",
                    sdk_version: 30,
                    is_nvidia_shield: true,
                    properties: { serial_number: "HW-B", friendly_name: "Living Room TV B" },
                  },
                ]
              : [];
          case "send_key":
            window.adbSendKeyCount += 1;
            return { ok: true, transport: "shell" };
          case "remote2_list_saved":
            return [tvA, tvB];
          case "remote2_status":
            return window.remote2Status;
          case "remote2_connect": {
            const tv = args.tvId === "r2:a" ? tvA : tvB;
            window.remote2Status = {
              tvId: tv.id,
              generation: args.generation ?? 1,
              liveness: "live",
              power: "on",
              volume: null,
              textField: null,
              currentApp: null,
              lastError: null,
            };
            return { ok: true, code: null, message: "Connected", tv };
          }
          case "remote2_send_key":
            if (args.tvId === "r2:a") {
              return new Promise((resolve) => {
                window.pendingResolveTvA = () =>
                  resolve({
                    ok: false,
                    message: "REMOTE2_NOT_READY: TV A offline",
                    transport: "remote2",
                    delivered: "not-sent",
                  });
              });
            }
            return { ok: true, message: "Sent.", transport: "remote2", delivered: "written" };
          default:
            return null;
        }
      },
    };
  });
  await page.goto(origin);

  await page.evaluate(async () => {
    const { remote2 } = await import("/src/lib/remote2.svelte.ts");
    const { router } = await import("/src/lib/router.svelte.ts");
    await remote2.load();
    await remote2.activate("r2:a");
    router.reset("remote");
  });

  // Trigger Volume up on TV A while its remote2_send_key promise is pending.
  await page.getByRole("button", { name: "Volume up" }).click();
  await page.waitForFunction(() => Boolean(window.pendingResolveTvA));

  // Switch active TV to linked TV B (and connect TV B's ADB) BEFORE TV A's call resolves.
  await page.evaluate(async () => {
    const { session } = await import("/src/lib/session.svelte.ts");
    const { remote2 } = await import("/src/lib/remote2.svelte.ts");
    await session.connect("192.168.1.42", 5555);
    await remote2.activate("r2:b", { force: true });
    window.pendingResolveTvA();
  });
  await page.waitForTimeout(50);

  assert.equal(await page.evaluate(() => window.adbSendKeyCount), 0);
});

test("unmounting Remote while holding a D-pad key sends its matching up release", async (t) => {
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

  // Press pointerdown without pointerup, then unmount Remote by navigating away.
  await page.getByRole("button", { name: "Up", exact: true }).dispatchEvent("pointerdown");
  await page.evaluate(async () => {
    const { router } = await import("/src/lib/router.svelte.ts");
    router.reset("onboarding");
  });
  await page.waitForFunction(() =>
    window.remote2KeyLog.some((e) => e.key === "up" && e.action === "up"),
  );

  const keys = await page.evaluate(() => [...window.remote2KeyLog]);
  assert.deepEqual(
    keys.map((e) => `${e.key}:${e.action}`),
    ["up:down", "up:up"],
  );
});

test("unlinked offline Remote TV B never leaks Keyboard, Settings, Wake, or pinned Launch to connected ADB TV A", async (t) => {
  const page = await browser.newPage({ viewport: { width: 384, height: 812 }, isMobile: true, hasTouch: true });
  t.after(() => page.close());
  const errors = [];
  page.on("pageerror", (error) => errors.push(error.message));
  t.after(() => assert.deepEqual(errors, [], "no page errors"));

  await page.addInitScript(() => {
    localStorage.clear();
    localStorage.setItem(
      "atvopt.remotePins",
      JSON.stringify({ "r2:b": ["com.google.android.youtube.tv"] }),
    );
    window.adbCalls = [];
    const tvB = {
      id: "r2:b",
      short: "BBB222",
      name: "Unlinked Offline TV B",
      lastHost: "192.168.1.99",
      lastPort: 6466,
      model: "Chromecast",
      vendor: "Google",
      pairedAt: "2026-12-10T00:00:00Z",
      lastUsed: "2026-12-10T00:00:00Z",
      adbLink: null,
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
          case "wireless_connect":
            return { ok: true, host: "192.168.1.42", message: "Connected." };
          case "wireless_status":
            return { connected: true, serial: "192.168.1.42:5555", host: "192.168.1.42" };
          case "list_devices":
            return [
              {
                id: 1,
                serial: "192.168.1.42:5555",
                status: "device",
                connection: "network",
                model: "SHIELD Android TV",
                product: "mdarcy",
                device_type: "shield",
                android_version: "11",
                sdk_version: 30,
                is_nvidia_shield: true,
                properties: { serial_number: "HW-A", friendly_name: "ADB TV A" },
              },
            ];
          case "send_text":
          case "open_settings":
          case "send_key":
          case "wake_device":
          case "launch_app":
            window.adbCalls.push({ command, args });
            return { ok: true, transport: "shell", message: "ok" };
          case "remote2_list_saved":
            return [tvB];
          case "remote2_status":
            return {
              tvId: "r2:b",
              generation: 1,
              liveness: "lost",
              power: "unknown",
              volume: null,
              textField: null,
              currentApp: null,
              lastError: "REMOTE2_UNREACHABLE: offline",
            };
          case "remote2_connect":
            return {
              ok: false,
              code: "REMOTE2_UNREACHABLE",
              message: "REMOTE2_UNREACHABLE: offline",
              tv: tvB,
            };
          default:
            return null;
        }
      },
    };
  });
  await page.goto(origin);

  await page.evaluate(async () => {
    const { session } = await import("/src/lib/session.svelte.ts");
    const { remote2 } = await import("/src/lib/remote2.svelte.ts");
    const { router } = await import("/src/lib/router.svelte.ts");
    await session.connect("192.168.1.42", 5555);
    await remote2.load();
    await remote2.activate("r2:b", { force: true });
    router.reset("remote");
  });

  await page.getByRole("button", { name: "Keyboard input" }).click();
  assert.equal(await page.getByRole("dialog", { name: "Send text to TV" }).count(), 0);
  await page.getByRole("button", { name: "Settings" }).click();
  await page.getByRole("button", { name: "Wake the TV" }).click();
  await page.getByRole("button", { name: "Open YouTube" }).click();
  await page.waitForTimeout(50);

  assert.deepEqual(await page.evaluate(() => window.adbCalls), []);
});

test("queued ADB presses drop on switching Remote target and text dialog uses live generation after resume", async (t) => {
  const page = await browser.newPage({ viewport: { width: 384, height: 812 }, isMobile: true, hasTouch: true });
  t.after(() => page.close());
  const errors = [];
  page.on("pageerror", (error) => errors.push(error.message));
  t.after(() => assert.deepEqual(errors, [], "no page errors"));

  await page.addInitScript(() => {
    localStorage.clear();
    window.adbSendKeys = [];
    window.resolveSlowAdbKey = null;
    window.sentTextGens = [];
    const tvB = {
      id: "r2:b",
      short: "BBB222",
      name: "Remote TV B",
      lastHost: "192.168.1.99",
      lastPort: 6466,
      model: "Chromecast",
      vendor: "Google",
      pairedAt: "2026-12-10T00:00:00Z",
      lastUsed: "2026-12-10T00:00:00Z",
      adbLink: null,
    };
    window.remote2Status = {
      tvId: null,
      generation: 0,
      liveness: "idle",
      power: "unknown",
      volume: null,
      textField: { label: "Search" },
      currentApp: null,
      lastError: null,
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
          case "wireless_connect":
            return { ok: true, host: "192.168.1.42", message: "Connected." };
          case "wireless_status":
            return { connected: true, serial: "192.168.1.42:5555", host: "192.168.1.42" };
          case "list_devices":
            return [
              {
                id: 1,
                serial: "192.168.1.42:5555",
                status: "device",
                connection: "network",
                model: "SHIELD Android TV",
                product: "mdarcy",
                device_type: "shield",
                android_version: "11",
                sdk_version: 30,
                is_nvidia_shield: true,
                properties: { serial_number: "HW-A", friendly_name: "ADB TV A" },
              },
            ];
          case "send_key":
            window.adbSendKeys.push(args.key);
            if (window.adbSendKeys.length === 1) {
              return new Promise((resolve) => {
                window.resolveSlowAdbKey = () => resolve({ ok: true, transport: "shell" });
              });
            }
            return { ok: true, transport: "shell" };
          case "remote2_list_saved":
            return [tvB];
          case "remote2_status":
            return { ...window.remote2Status };
          case "remote2_connect":
            window.remote2Status = {
              tvId: tvB.id,
              generation: args.generation ?? 1,
              liveness: "live",
              power: "on",
              volume: null,
              textField: { label: "Search" },
              currentApp: null,
              lastError: null,
            };
            return { ok: true, code: null, message: "Connected", tv: tvB };
          case "remote2_send_text":
            window.sentTextGens.push(args.generation);
            if (args.generation !== window.remote2Status.generation) {
              return { ok: false, message: "REMOTE2_STALE: old gen", transport: "remote2", delivered: "not-sent" };
            }
            return { ok: true, message: "Sent.", transport: "remote2", delivered: "written" };
          default:
            return null;
        }
      },
    };
  });
  await page.goto(origin);

  // 1) Start on ADB TV A, queue two ADB presses while the first stalls, then switch target to Remote TV B.
  await page.evaluate(async () => {
    const { session } = await import("/src/lib/session.svelte.ts");
    const { remote2 } = await import("/src/lib/remote2.svelte.ts");
    const { router } = await import("/src/lib/router.svelte.ts");
    await session.connect("192.168.1.42", 5555);
    await remote2.load();
    remote2.setTarget({ kind: "adb" });
    router.reset("remote");
  });

  await page.getByRole("button", { name: "Volume up" }).click();
  await page.getByRole("button", { name: "Volume down" }).click();
  await page.waitForFunction(() => Boolean(window.resolveSlowAdbKey));

  await page.evaluate(async () => {
    const { remote2 } = await import("/src/lib/remote2.svelte.ts");
    await remote2.activate("r2:b", { force: true });
    window.resolveSlowAdbKey();
  });
  await page.waitForTimeout(50);

  // Only the already-in-flight first ADB press reached `send_key`; the queued second was invalidated.
  assert.deepEqual(await page.evaluate(() => window.adbSendKeys), ["volume_up"]);

  // 2) Open Send text dialog on Remote TV B, suspend + resume (bumping status.generation), then Send!
  await page.getByRole("button", { name: "Keyboard input" }).click();
  await page.getByRole("dialog", { name: "Send text to TV" }).waitFor();
  await page.getByLabel("Text to send").fill("Andor");

  const newGen = await page.evaluate(async () => {
    const { remote2 } = await import("/src/lib/remote2.svelte.ts");
    const oldGen = remote2.status.generation;
    window.remote2Status.liveness = "lost";
    await remote2.resume();
    if (remote2.status.generation <= oldGen) {
      throw new Error(`expected generation bump: ${oldGen} -> ${remote2.status.generation}`);
    }
    return remote2.status.generation;
  });

  await page.getByRole("button", { name: "Send text", exact: true }).click();
  await page.waitForFunction(() => window.sentTextGens.length === 1);
  assert.deepEqual(await page.evaluate(() => window.sentTextGens), [newGen]);
  assert.equal(await page.getByRole("dialog", { name: "Send text to TV" }).count(), 0);
});

test("verified offline Remote v2 + ADB TV reaches Wake-on-LAN and retries both transports", async (t) => {
  const page = await browser.newPage({ viewport: { width: 384, height: 812 }, isMobile: true, hasTouch: true });
  t.after(() => page.close());
  const errors = [];
  page.on("pageerror", (error) => errors.push(error.message));
  t.after(() => assert.deepEqual(errors, [], "no page errors"));

  await page.addInitScript(() => {
    localStorage.clear();
    localStorage.setItem(
      "atv.savedDevices.v1",
      JSON.stringify([
        {
          host: "192.168.1.42",
          connectPort: 5555,
          name: "Living Room TV B",
          deviceType: "shield",
          hardwareId: "HW-B",
          mac: "AA:BB:CC:DD:EE:FF",
          lastUsed: "2026-12-10T00:00:00.000Z",
        },
      ]),
    );
    window.wakeCalls = [];
    window.adbConnectCalls = 0;
    window.remote2ConnectCalls = 0;
    const tvB = {
      id: "r2:b",
      short: "BBB222",
      name: "Living Room TV B",
      lastHost: "192.168.1.42",
      lastPort: 6466,
      model: "SHIELD Android TV",
      vendor: "NVIDIA",
      pairedAt: "2026-12-10T00:00:00Z",
      lastUsed: "2026-12-10T00:00:00Z",
      adbLink: { hardwareId: "HW-B", verifiedAt: "2026-12-10T00:00:00Z", method: "adb_loopback" },
    };
    window.remote2Status = {
      tvId: null,
      generation: 0,
      liveness: "idle",
      power: "unknown",
      volume: null,
      textField: null,
      currentApp: null,
      lastError: null,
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
          case "wireless_connect":
            window.adbConnectCalls += 1;
            return { ok: true, host: "192.168.1.42", message: "Connected." };
          case "wireless_status":
            return { connected: true, serial: "192.168.1.42:5555", host: "192.168.1.42" };
          case "list_devices":
            return [
              {
                id: 1,
                serial: "192.168.1.42:5555",
                status: "device",
                connection: "network",
                model: "SHIELD Android TV",
                product: "mdarcy",
                device_type: "shield",
                android_version: "11",
                sdk_version: 30,
                is_nvidia_shield: true,
                properties: { serial_number: "HW-B", friendly_name: "Living Room TV B" },
              },
            ];
          case "wake_device":
            window.wakeCalls.push({ mac: args.mac, host: args.host ?? null });
            return { sent: 1 };
          case "remote_warm":
            return { transport: "channel", message: "Fast control channel ready." };
          case "remote2_list_saved":
            return [tvB];
          case "remote2_status":
            return { ...window.remote2Status };
          case "remote2_connect":
            window.remote2ConnectCalls += 1;
            window.remote2Status = {
              tvId: tvB.id,
              generation: args.generation ?? 1,
              liveness: "live",
              power: "on",
              volume: null,
              textField: null,
              currentApp: null,
              lastError: null,
            };
            return { ok: true, code: null, message: "Connected", tv: tvB };
          default:
            return null;
        }
      },
    };
  });
  await page.goto(origin);

  await page.evaluate(async () => {
    const { session } = await import("/src/lib/session.svelte.ts");
    const { remote2 } = await import("/src/lib/remote2.svelte.ts");
    const { router } = await import("/src/lib/router.svelte.ts");
    await session.connect("192.168.1.42", 5555);
    await remote2.load();
    await remote2.activate("r2:b", { force: true });
    router.reset("remote");
  });

  // Simulate deep sleep dropping both transports while keeping the verified ADB hardware id.
  await page.evaluate(async () => {
    const { session } = await import("/src/lib/session.svelte.ts");
    const { remote2 } = await import("/src/lib/remote2.svelte.ts");
    window.remote2Status = { ...window.remote2Status, liveness: "lost" };
    remote2.status = { ...window.remote2Status };
    session.liveness = "lost";
    window.adbConnectCalls = 0;
    window.remote2ConnectCalls = 0;
    window.wakeCalls = [];
  });

  await page.getByRole("button", { name: "Wake the TV" }).click();
  await page.getByText("Sent Wake-on-LAN packet to the TV.").waitFor();
  await page.waitForFunction(() => window.adbConnectCalls >= 1 && window.remote2ConnectCalls >= 1);
  assert.deepEqual(await page.evaluate(() => window.wakeCalls), [
    { mac: "aa:bb:cc:dd:ee:ff", host: "192.168.1.42" },
  ]);
});

test("releases a held Remote v2 D-pad key even if preferred transport switches to ADB mid-hold", async (t) => {
  const page = await browser.newPage({ viewport: { width: 384, height: 812 }, isMobile: true, hasTouch: true });
  t.after(() => page.close());
  const errors = [];
  page.on("pageerror", (error) => errors.push(error.message));
  t.after(() => assert.deepEqual(errors, [], "no page errors"));

  await page.addInitScript(() => {
    localStorage.clear();
    localStorage.setItem("atv.remoteTransportPref.v1", "adb");
    window.r2Keys = [];
    const tvB = {
      id: "r2:b",
      short: "BBB222",
      name: "Living Room TV B",
      lastHost: "192.168.1.42",
      lastPort: 6466,
      model: "SHIELD Android TV",
      vendor: "NVIDIA",
      pairedAt: "2026-12-10T00:00:00Z",
      lastUsed: "2026-12-10T00:00:00Z",
      adbLink: { hardwareId: "HW-B", verifiedAt: "2026-12-10T00:00:00Z", method: "adb_loopback" },
    };
    window.remote2Status = {
      tvId: null,
      generation: 0,
      liveness: "idle",
      power: "unknown",
      volume: null,
      textField: null,
      currentApp: null,
      lastError: null,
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
          case "wireless_connect":
            return { ok: true, host: "192.168.1.42", message: "Connected." };
          case "wireless_status":
            return { connected: true, serial: "192.168.1.42:5555", host: "192.168.1.42" };
          case "list_devices":
            return [
              {
                id: 1,
                serial: "192.168.1.42:5555",
                status: "device",
                connection: "network",
                model: "SHIELD Android TV",
                product: "mdarcy",
                device_type: "shield",
                android_version: "11",
                sdk_version: 30,
                is_nvidia_shield: true,
                properties: { serial_number: "HW-B", friendly_name: "Living Room TV B" },
              },
            ];
          case "remote_warm":
            return { transport: "channel", message: "Fast control channel ready." };
          case "remote2_list_saved":
            return [tvB];
          case "remote2_status":
            return { ...window.remote2Status };
          case "remote2_connect":
            window.remote2Status = {
              tvId: tvB.id,
              generation: args.generation ?? 1,
              liveness: "live",
              power: "on",
              volume: null,
              textField: null,
              currentApp: null,
              lastError: null,
            };
            return { ok: true, code: null, message: "Connected", tv: tvB };
          case "remote2_send_key":
            window.r2Keys.push({ tvId: args.tvId, key: args.key, action: args.action });
            return { ok: true, message: "Sent.", transport: "remote2", delivered: "written" };
          default:
            return null;
        }
      },
    };
  });
  await page.goto(origin);

  // Start with Remote v2 live while linked ADB is reconnecting, so Remote v2 is active.
  await page.evaluate(async () => {
    const { session } = await import("/src/lib/session.svelte.ts");
    const { remote2 } = await import("/src/lib/remote2.svelte.ts");
    const { router } = await import("/src/lib/router.svelte.ts");
    await session.connect("192.168.1.42", 5555);
    session.liveness = "connecting";
    await remote2.load();
    await remote2.activate("r2:b");
    router.reset("remote");
  });

  const dpadDown = page.getByRole("button", { name: "Down", exact: true });
  await dpadDown.dispatchEvent("pointerdown");
  await page.waitForFunction(() => window.r2Keys.some((k) => k.key === "down" && k.action === "down"));

  // Linked ADB becomes live mid-hold, flipping routeFor() to ADB while Remote v2 stays live.
  await page.evaluate(async () => {
    const { session } = await import("/src/lib/session.svelte.ts");
    session.liveness = "live";
  });
  await page.locator('[data-testid="connection-pill"][data-connection="adb"].live').waitFor();

  await dpadDown.dispatchEvent("pointerup");
  await page.waitForFunction(() => window.r2Keys.some((k) => k.key === "down" && k.action === "up"));

  assert.deepEqual(await page.evaluate(() => window.r2Keys), [
    { tvId: "r2:b", key: "down", action: "down" },
    { tvId: "r2:b", key: "down", action: "up" },
  ]);
});

test("unexpected Remote v2 live drop silently recovers (bounded against flapping), ignores suspend/NOT_PAIRED, and retries on network return", async (t) => {
  const page = await browser.newPage({ viewport: { width: 384, height: 812 }, isMobile: true, hasTouch: true });
  t.after(() => page.close());
  const errors = [];
  page.on("pageerror", (error) => errors.push(error.message));
  t.after(() => assert.deepEqual(errors, [], "no page errors"));

  await page.addInitScript(() => {
    localStorage.clear();
    window.remote2ConnectCount = 0;
    window.connectOutcome = "ok";
    window.holdNextConnect = false;
    window.releaseHeldConnect = null;
    const tv = {
      id: "r2:living",
      short: "1122·3344",
      name: "Living Room TV",
      lastHost: "192.168.1.50",
      lastPort: 6466,
      model: "SHIELD Android TV",
      vendor: "NVIDIA",
      pairedAt: "2026-12-10T00:00:00Z",
      lastUsed: "2026-12-10T00:00:00Z",
      adbLink: null,
    };
    window.remote2Status = {
      tvId: null,
      generation: 0,
      liveness: "idle",
      power: "unknown",
      volume: null,
      textField: null,
      currentApp: null,
      lastError: null,
    };
    const callbacks = new Map();
    let nextId = 0;
    window.eventListeners = [];
    window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener: () => {} };
    window.__TAURI_INTERNALS__ = {
      transformCallback: (callback) => {
        callbacks.set(++nextId, callback);
        return nextId;
      },
      invoke: async (command, args = {}) => {
        if (command === "plugin:event|listen") {
          window.eventListeners.push({ event: args.event, handler: args.handler, id: ++nextId });
          return nextId;
        }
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
          case "wireless_status":
            return { connected: false };
          case "list_devices":
            return [];
          case "remote2_take_launch_target":
            return null;
          case "remote2_list_saved":
            return [tv];
          case "remote2_status":
            return { ...window.remote2Status };
          case "remote2_connect": {
            window.remote2ConnectCount += 1;
            const finish = (outcome) => {
              if (outcome === "ok") {
                window.remote2Status = {
                  tvId: tv.id,
                  generation: args.generation ?? 1,
                  liveness: "live",
                  power: "on",
                  volume: null,
                  textField: null,
                  currentApp: null,
                  lastError: null,
                };
                return { ok: true, code: null, message: "Connected", tv };
              }
              if (outcome === "not_paired") {
                const msg = "REMOTE2_NOT_PAIRED: This phone isn't paired as a remote for that TV yet.";
                window.remote2Status = {
                  tvId: tv.id,
                  generation: args.generation ?? 1,
                  liveness: "lost",
                  power: "unknown",
                  volume: null,
                  textField: null,
                  currentApp: null,
                  lastError: msg,
                };
                return { ok: false, code: "NOT_PAIRED", message: msg, tv };
              }
              const msg = "REMOTE2_UNREACHABLE: Could not reach that TV on the network.";
              window.remote2Status = {
                tvId: tv.id,
                generation: args.generation ?? 1,
                liveness: "lost",
                power: "unknown",
                volume: null,
                textField: null,
                currentApp: null,
                lastError: msg,
              };
              return { ok: false, code: "UNREACHABLE", message: msg, tv };
            };
            if (window.holdNextConnect) {
              window.holdNextConnect = false;
              return new Promise((resolve) => {
                window.releaseHeldConnect = (outcome = window.connectOutcome) => resolve(finish(outcome));
              });
            }
            return finish(window.connectOutcome);
          }
          default:
            return null;
        }
      },
    };
    window.emitTauriEvent = (event, payload) => {
      for (const listener of window.eventListeners) {
        if (listener.event === event) callbacks.get(listener.handler)?.({ event, id: listener.id, payload });
      }
    };
  });
  await page.goto(origin);

  await page.evaluate(async () => {
    const { remote2 } = await import("/src/lib/remote2.svelte.ts");
    const { router } = await import("/src/lib/router.svelte.ts");
    window.__remote2 = remote2;
    await remote2.load();
    await remote2.activate("r2:living");
    router.reset("remote");
  });
  await page.waitForFunction(() => window.eventListeners.some((l) => l.event === "remote2-state"));

  // 1) Transient live -> lost event triggers 1 silent reconnect and returns the app itself to live.
  await page.evaluate(() => {
    window.remote2ConnectCount = 0;
    window.emitTauriEvent("remote2-state", {
      ...window.remote2Status,
      liveness: "lost",
      lastError: "REMOTE2_LOST: The TV stopped answering the remote.",
    });
  });
  await page.waitForFunction(
    () => window.remote2ConnectCount === 1 && window.__remote2.status.liveness === "live",
  );
  assert.equal(await page.locator('[data-testid="remote2-lost-banner"]').count(), 0);

  // 2) Flapping TV (reaches live then immediately drops again before stability window) stops instead of looping.
  await page.evaluate(() => {
    window.remote2ConnectCount = 0;
    window.emitTauriEvent("remote2-state", {
      ...window.remote2Status,
      liveness: "lost",
      lastError: "REMOTE2_LOST: The TV stopped answering the remote.",
    });
  });
  await page.locator('[data-testid="remote2-lost-banner"]').waitFor();
  assert.equal(await page.evaluate(() => window.remote2ConnectCount), 0);

  // 3) Key-failure refreshStatus() seeing backend lost-with-error before remote2-state still silently recovers.
  await page.evaluate(async () => {
    await window.__remote2.activate("r2:living");
    window.remote2ConnectCount = 0;
    window.remote2Status = {
      ...window.remote2Status,
      liveness: "lost",
      lastError: "REMOTE2_LOST: The TV stopped answering the remote.",
    };
    await window.__remote2.refreshStatus();
  });
  await page.waitForFunction(
    () => window.remote2ConnectCount === 1 && window.__remote2.status.liveness === "live",
  );

  // 4) Background suspend (lastError: null) does NOT auto-reconnect.
  await page.evaluate(async () => {
    await window.__remote2.activate("r2:living");
    window.remote2ConnectCount = 0;
    window.emitTauriEvent("remote2-state", {
      ...window.remote2Status,
      liveness: "lost",
      lastError: null,
    });
  });
  await page.waitForTimeout(50);
  assert.equal(await page.evaluate(() => window.remote2ConnectCount), 0);

  // 5) NOT_PAIRED connect failure (liveness: "idle") never auto-redials on network-changed or resume().
  await page.evaluate(async () => {
    window.connectOutcome = "not_paired";
    await window.__remote2.activate("r2:living");
    window.remote2ConnectCount = 0;
    await window.__remote2.resume();
    window.emitTauriEvent("network-changed", { reason: "changed" });
  });
  await page.waitForTimeout(1150);
  assert.equal(await page.evaluate(() => window.remote2ConnectCount), 0);

  // 6) Network "changed" while a stale-route dial is in flight queues one settled retry without looping.
  await page.evaluate(async () => {
    window.connectOutcome = "ok";
    await window.__remote2.activate("r2:living");
    window.remote2ConnectCount = 0;
    window.connectOutcome = "unreachable";
    window.emitTauriEvent("remote2-state", {
      ...window.remote2Status,
      liveness: "lost",
      lastError: "REMOTE2_LOST: The TV stopped answering the remote.",
    });
  });
  await page.locator('[data-testid="remote2-lost-banner"]').waitFor();
  assert.equal(await page.evaluate(() => window.remote2ConnectCount), 1);

  await page.evaluate(() => {
    window.remote2ConnectCount = 0;
    window.holdNextConnect = true;
    window.connectOutcome = "ok";
  });
  await page.getByRole("button", { name: "Retry" }).click();
  await page.waitForFunction(() => Boolean(window.releaseHeldConnect));
  await page.evaluate(() => {
    window.emitTauriEvent("network-changed", { reason: "changed" });
  });
  // Wait past the 1 s createNetworkProbe debounce so pendingNetworkRetry is latched while dialing.
  await page.waitForTimeout(1150);
  await page.evaluate(() => {
    const release = window.releaseHeldConnect;
    window.releaseHeldConnect = null;
    // Fail the held stale-route attempt; pendingNetworkRetry should immediately run a second attempt that succeeds.
    release("unreachable");
  });
  await page.waitForFunction(
    () => window.remote2ConnectCount === 2 && window.__remote2.status.liveness === "live",
  );
  assert.equal(await page.locator('[data-testid="remote2-lost-banner"]').count(), 0);

  // 7) A permanent error blocks automatic redials, but the Retry button still dials.
  await page.evaluate(async () => {
    window.remote2ConnectCount = 0;
    window.emitTauriEvent("remote2-state", {
      ...window.remote2Status,
      liveness: "lost",
      lastError: "REMOTE2_IDENTITY_CHANGED: That address answered as a different TV.",
    });
    await window.__remote2.resume();
  });
  await page.locator('[data-testid="remote2-lost-banner"]').waitFor();
  assert.equal(await page.evaluate(() => window.remote2ConnectCount), 0);
  await page.getByRole("button", { name: "Retry" }).click();
  await page.waitForFunction(
    () => window.remote2ConnectCount === 1 && window.__remote2.status.liveness === "live",
  );
  assert.equal(await page.locator('[data-testid="remote2-lost-banner"]').count(), 0);
});
