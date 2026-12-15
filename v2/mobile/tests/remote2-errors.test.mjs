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

function installBackend() {
  localStorage.clear();
  window.wirelessConnectCount = 0;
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
    liveness: "lost",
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
          return window.remote2Status;
        case "remote2_connect":
          return {
            ok: false,
            code: "REMOTE2_UNREACHABLE",
            message: "REMOTE2_UNREACHABLE: TV didn't answer",
            tv: window.remote2Saved[0],
          };
        case "remote2_send_key":
          return {
            ok: false,
            message: "REMOTE2_LOST: Connection dropped",
            transport: "remote2",
            delivered: "not-sent",
          };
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
