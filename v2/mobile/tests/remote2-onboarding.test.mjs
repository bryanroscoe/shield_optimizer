// Remote-only onboarding and pairing flow (SIMULATED: Playwright + mocked Tauri IPC).
import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { chromium } from "playwright";
import { startViteServer } from "./helpers/vite-harness.mjs";

let server, browser, origin;
before(async () => {
  ({ server, origin } = await startViteServer());
  browser = await chromium.launch({ headless: true });
});
after(async () => {
  await browser?.close();
  await server?.close();
});

function installBackend(options) {
  localStorage.clear();
  if (options.savedDevices) {
    localStorage.setItem("atv.savedDevices.v1", JSON.stringify(options.savedDevices));
    localStorage.setItem("atv.autoConnect.v1", options.autoConnect ? "1" : "0");
  }
  if (options.launchMode) {
    localStorage.setItem("atv.launch.v1", JSON.stringify(options.launchMode));
  }
  window.calls = [];
  window.remote2Saved = options.remote2Saved ?? [];
  window.remote2Discovered = options.remote2Discovered ?? [
    {
      advertisedName: "Living Room TV",
      host: "192.168.1.91",
      port: 6467,
      identity: { id: "r2:living-room", short: "7B2D9E" },
      savedId: null,
    },
  ];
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
  let pairSeq = 0;
  const pairings = new Map();
  const deferSet = new Set(options.deferPairStartHosts ?? []);
  const deferredPairStarts = new Map();
  window.nextLaunchTarget = null;
  window.resolvePairStart = (host) => {
    const entry = deferredPairStarts.get(host);
    if (!entry) return null;
    deferredPairStarts.delete(host);
    entry.resolve();
    return entry.pairingId;
  };

  window.__TAURI_INTERNALS__ = {
    invoke: async (command, args = {}) => {
      window.calls.push({ command, args });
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
        case "wireless_discover":
          return { devices: [], message: "" };
        case "wireless_connect":
          if (options.hangAdb) return new Promise(() => {});
          return { ok: false, message: "Connection timed out" };
        case "wireless_status":
          return { connected: false };
        case "list_devices":
          return [];
        case "remote2_take_launch_target": {
          const next = window.nextLaunchTarget ?? null;
          window.nextLaunchTarget = null;
          return next;
        }
        case "remote2_list_saved":
          return window.remote2Saved;
        case "remote2_status":
          return window.remote2Status;
        case "remote2_discover":
          return { tvs: window.remote2Discovered, error: null };
        case "remote2_pair_start": {
          const pairingId = `p-${++pairSeq}`;
          const tvId =
            args.host === "192.168.1.91" ? "r2:living-room" : `r2:${args.host}`;
          const tvShort = args.host === "192.168.1.91" ? "7B2D9E" : "8C3E0F";
          if (deferSet.has(args.host)) {
            await new Promise((resolve) => {
              deferredPairStarts.set(args.host, { resolve, pairingId });
            });
          }
          pairings.set(pairingId, {
            host: args.host,
            port: args.port ?? 6467,
            advertisedName: args.advertisedName ?? null,
            tvId,
            tvShort,
          });
          return {
            pairingId,
            identity: { id: tvId, short: tvShort },
            alreadySaved: false,
          };
        }
        case "remote2_pair_finish": {
          const p = pairings.get(args.pairingId);
          if (!p) throw "REMOTE2_PAIRING_CLOSED: closed";
          if (String(args.code ?? "").toUpperCase() !== "1A2B3C") {
            throw "REMOTE2_BAD_CODE: wrong code";
          }
          pairings.delete(args.pairingId);
          const tv = {
            id: p.tvId,
            short: p.tvShort,
            name: args.name || p.advertisedName || "Living Room TV",
            lastHost: p.host,
            lastPort: 6466,
            model: "Chromecast",
            vendor: "Google",
            pairedAt: "2026-12-10T00:00:00Z",
            lastUsed: "2026-12-10T00:00:00Z",
            adbLink: null,
          };
          window.remote2Saved = [tv, ...window.remote2Saved.filter((x) => x.id !== tv.id)];
          return tv;
        }
        case "remote2_rename": {
          window.remote2Saved = window.remote2Saved.map((x) =>
            x.id === args.tvId ? { ...x, name: args.name } : x,
          );
          return window.remote2Saved.find((x) => x.id === args.tvId);
        }
        case "remote2_pair_cancel":
          pairings.delete(args.pairingId);
          return null;
        case "remote2_connect": {
          const tv = window.remote2Saved.find((x) => x.id === args.tvId) ?? null;
          window.remote2Status = {
            tvId: args.tvId,
            generation: args.generation ?? 1,
            liveness: "live",
            power: "on",
            volume: { level: 10, max: 25, muted: false },
            textField: null,
            currentApp: null,
            lastError: null,
          };
          return { ok: true, code: null, message: "Connected", tv };
        }
        default:
          return null;
      }
    },
  };
}

async function open(t, options = {}) {
  const page = await browser.newPage({
    viewport: { width: 384, height: 812 },
    isMobile: true,
    hasTouch: true,
  });
  t.after(() => page.close());
  const errors = [];
  page.on("pageerror", (error) => errors.push(error.message));
  t.after(() => assert.deepEqual(errors, [], "no page errors"));
  await page.addInitScript(installBackend, options);
  await page.goto(origin);
  return page;
}

test("scan step shows Open remote in topline and Use as a remote card without ADB", async (t) => {
  const page = await open(t);
  await page.getByRole("button", { name: "Open remote" }).waitFor();
  await page.getByRole("button", { name: /Use as a remote/ }).waitFor();
  // Clicking Open remote with no saved remote enters RemoteSetup.
  await page.getByRole("button", { name: "Open remote" }).click();
  await page.getByRole("heading", { name: "Find your TV" }).waitFor();
});

test("reconnect step exposes Open remote in topline and Use as a remote card", async (t) => {
  const page = await open(t, {
    savedDevices: [
      {
        host: "192.168.1.42",
        connectPort: 5555,
        name: "Shield TV",
        deviceType: "shield",
        hardwareId: "0323220012345",
        lastUsed: "2026-12-01T00:00:00.000Z",
      },
    ],
    autoConnect: true,
    hangAdb: true,
  });
  await page.getByRole("button", { name: "Open remote" }).waitFor();
  await page.getByRole("button", { name: /Use as a remote/ }).waitFor();
});

test("full RemoteSetup flow handles bad 6-hex code without dropping session and lands on Remote without bottom tabs", async (t) => {
  const page = await open(t);
  await page.getByRole("button", { name: /Use as a remote/ }).click();
  await page.getByRole("button", { name: /Living Room TV/ }).click();
  await page.getByRole("heading", { name: "Enter TV pairing code" }).waitFor();

  // Bad code keeps pairing session alive and shows inline error.
  const firstInput = page.getByLabel("Code character 1");
  await firstInput.fill("DEAD00");
  await page.getByRole("button", { name: "Pair", exact: true }).click();
  await page.getByText("That doesn't match the code on the TV.").waitFor();

  // Retry with valid 6-hex code succeeds.
  await firstInput.fill("1A2B3C");
  await page.getByRole("button", { name: "Pair", exact: true }).click();
  await page.getByRole("heading", { name: "Remote paired" }).waitFor();

  await page.getByLabel("Remote TV name").fill("Theater TV");
  await page.getByRole("button", { name: "Open Remote" }).click();

  // Lands on Remote root with switcher pill and no bottom tab bar.
  await page.locator('[data-testid="remote-switcher-pill"]').waitFor();
  await page.getByText("Theater TV").waitFor();
  assert.equal(await page.locator('nav[aria-label="Main"]').count(), 0);
  const stored = await page.evaluate(() => JSON.parse(localStorage.getItem("atv.launch.v1") || "null"));
  assert.equal(stored?.mode, "remote");
  assert.equal(stored?.remoteAuto, true);
  assert.equal(stored?.remote?.id, "r2:living-room");
});

test("one-tap Open remote when a Remote TV is saved goes straight to Remote", async (t) => {
  const page = await open(t, {
    remote2Saved: [
      {
        id: "r2:living-room",
        short: "7B2D9E",
        name: "Living Room Shield",
        lastHost: "192.168.1.91",
        lastPort: 6466,
        model: "SHIELD Android TV",
        vendor: "NVIDIA",
        pairedAt: "2026-12-10T00:00:00Z",
        lastUsed: "2026-12-10T00:00:00Z",
        adbLink: null,
      },
    ],
  });
  await page.getByRole("button", { name: "Open remote" }).click();
  await page.locator('[data-testid="remote-switcher-pill"]').waitFor();
  await page.getByText("Living Room Shield").waitFor();
  assert.equal(await page.locator('nav[aria-label="Main"]').count(), 0);
});

test("Back while remote2_pair_start is pending cancels the abandoned pairing session on late resolve", async (t) => {
  const page = await open(t, {
    deferPairStartHosts: ["192.168.1.91"],
    remote2Discovered: [
      {
        advertisedName: "Living Room TV",
        host: "192.168.1.91",
        port: 6467,
        identity: { id: "r2:living-room", short: "7B2D9E" },
        savedId: null,
      },
      {
        advertisedName: "Bedroom TV",
        host: "192.168.1.92",
        port: 6467,
        identity: { id: "r2:192.168.1.92", short: "8C3E0F" },
        savedId: null,
      },
    ],
  });
  await page.getByRole("button", { name: /Use as a remote/ }).click();
  await page.getByRole("button", { name: /Living Room TV/ }).click();
  await page.getByRole("heading", { name: "Enter TV pairing code" }).waitFor();
  await page.getByText(/Preparing pairing with 192\.168\.1\.91/).waitFor();

  // Navigate Back before TV 1's remote2_pair_start resolves, then pick TV 2.
  await page.getByRole("button", { name: "Back" }).click();
  await page.getByRole("heading", { name: "Find your TV" }).waitFor();
  await page.getByRole("button", { name: /Bedroom TV/ }).click();
  await page.getByRole("heading", { name: "Enter TV pairing code" }).waitFor();
  await page.getByText(/Enter the 6-character code shown on 192\.168\.1\.92/).waitFor();

  // Resolving TV 1's delayed start now must immediately cancel TV 1's pairingId
  // and leave TV 2's active pairing untouched.
  const abandonedId = await page.evaluate(() => window.resolvePairStart("192.168.1.91"));
  assert.equal(abandonedId, "p-1");
  await page.waitForFunction(
    (id) => window.calls.some((c) => c.command === "remote2_pair_cancel" && c.args?.pairingId === id),
    abandonedId,
  );
  const cancelledIds = await page.evaluate(() =>
    window.calls.filter((c) => c.command === "remote2_pair_cancel").map((c) => c.args?.pairingId),
  );
  assert.deepEqual(cancelledIds, ["p-1"]);

  // Complete pairing with TV 2.
  await page.getByLabel("Code character 1").fill("1A2B3C");
  await page.getByRole("button", { name: "Pair", exact: true }).click();
  await page.getByRole("heading", { name: "Remote paired" }).waitFor();
  await page.getByRole("button", { name: "Open Remote" }).click();
  await page.locator('[data-testid="remote-switcher-pill"]').waitFor();
  await page.getByText("Bedroom TV").waitFor();
});

test("unmounting RemoteSetup while remote2_pair_start is pending cancels the session once it resolves", async (t) => {
  const page = await open(t, { deferPairStartHosts: ["192.168.1.91"] });
  await page.getByRole("button", { name: /Use as a remote/ }).click();
  await page.getByRole("button", { name: /Living Room TV/ }).click();
  await page.getByRole("heading", { name: "Enter TV pairing code" }).waitFor();
  await page.getByText(/Preparing pairing with 192\.168\.1\.91/).waitFor();

  // Route away directly (e.g. home-screen shortcut launch) while start is in flight.
  await page.evaluate(() => {
    window.remote2Saved = [
      {
        id: "r2:saved-other",
        short: "AAAAAA",
        name: "Saved Other TV",
        lastHost: "192.168.1.50",
        lastPort: 6466,
        model: "SHIELD Android TV",
        vendor: "NVIDIA",
        pairedAt: "2026-12-10T00:00:00Z",
        lastUsed: "2026-12-10T00:00:00Z",
        adbLink: null,
      },
    ];
    window.nextLaunchTarget = { mode: "remote", remoteId: "r2:saved-other" };
    document.dispatchEvent(new Event("visibilitychange"));
  });
  await page.locator('[data-testid="remote-switcher-pill"]').waitFor();
  await page.getByText("Saved Other TV").waitFor();

  const abandonedId = await page.evaluate(() => window.resolvePairStart("192.168.1.91"));
  assert.equal(abandonedId, "p-1");
  await page.waitForFunction(
    (id) => window.calls.some((c) => c.command === "remote2_pair_cancel" && c.args?.pairingId === id),
    abandonedId,
  );
});
