// Remote-only boot stack & persistence across relaunch (SIMULATED: Node TS transpile + Playwright).
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { after, before, test } from "node:test";
import { chromium } from "playwright";
import { startViteServer } from "./helpers/vite-harness.mjs";

const ts = (await import(process.env.TYPESCRIPT_MODULE || "typescript")).default;
const compilerOptions = { module: ts.ModuleKind.ES2022, target: ts.ScriptTarget.ES2022 };
const launchModeSource = await readFile(new URL("../src/lib/launchMode.ts", import.meta.url), "utf8");
const launchModeJs = ts.transpileModule(launchModeSource, { compilerOptions }).outputText;
const launchMode = await import(`data:text/javascript;base64,${Buffer.from(launchModeJs).toString("base64")}`);

test("bootStack unit rules respect launchTarget and remoteAuto", () => {
  assert.deepEqual(
    launchMode.bootStack(() => ({ mode: "remote", remote: { id: "r2:a", name: "TV" }, remoteAuto: true }), null),
    ["remote"],
  );
  assert.deepEqual(
    launchMode.bootStack(() => ({ mode: "remote", remote: { id: "r2:a", name: "TV" }, remoteAuto: false }), null),
    ["onboarding"],
  );
  assert.deepEqual(
    launchMode.bootStack(() => ({ mode: "full", remoteAuto: false }), { mode: "remote", remoteId: "r2:a" }),
    ["remote"],
  );
  assert.deepEqual(
    launchMode.bootStack(() => ({ mode: "remote", remote: { id: "r2:a", name: "TV" }, remoteAuto: true }), { mode: "full", remoteId: null }),
    ["onboarding"],
  );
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

function installBackend(options) {
  if (!options.keepStorage) {
    localStorage.clear();
  }
  if (options.initialLaunchMode) {
    localStorage.setItem("atv.launch.v1", JSON.stringify(options.initialLaunchMode));
  }
  window.remote2Saved = options.remote2Saved ?? [];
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
        case "license_info":
          return null;
        case "wireless_discover":
          return { devices: [], message: "" };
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
        case "remote2_connect": {
          const tv = window.remote2Saved.find((x) => x.id === args.tvId) ?? null;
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
          return { ok: true, code: null, message: "Connected", tv };
        }
        case "remote2_disconnect":
          window.remote2Status = {
            tvId: null,
            generation: args.generation ?? 1,
            liveness: "idle",
            power: "unknown",
            volume: null,
            textField: null,
            currentApp: null,
            lastError: null,
          };
          return null;
        default:
          return null;
      }
    },
  };
}

test("remoteAuto relaunches directly into Remote without Onboarding flash, and Disconnect returns to Onboarding on next boot", async (t) => {
  const remote2Saved = [
    {
      id: "r2:shield",
      short: "112233",
      name: "Living Room Shield",
      lastHost: "192.168.1.42",
      lastPort: 6466,
      model: "SHIELD Android TV",
      vendor: "NVIDIA",
      pairedAt: "2026-12-10T00:00:00Z",
      lastUsed: "2026-12-10T00:00:00Z",
      adbLink: null,
    },
  ];
  const context = await browser.newContext({
    viewport: { width: 384, height: 812 },
    isMobile: true,
    hasTouch: true,
  });
  t.after(() => context.close());

  const page = await context.newPage();
  const errors = [];
  page.on("pageerror", (error) => errors.push(error.message));
  t.after(() => assert.deepEqual(errors, [], "no page errors"));

  await page.addInitScript(installBackend, {
    initialLaunchMode: {
      mode: "remote",
      remote: { id: "r2:shield", name: "Living Room Shield" },
      remoteAuto: true,
    },
    remote2Saved,
  });
  await page.goto(origin);

  await page.locator('[data-testid="remote-switcher-pill"]').waitFor();
  await page.getByText("Living Room Shield").waitFor();
  assert.equal(await page.getByText("Use as a remote").count(), 0);
  // Every tab is there; the ones that need ADB say so.
  const tabs = page.locator('nav[aria-label="Main"]');
  assert.deepEqual(
    await tabs.getByRole("button").evaluateAll((els) => els.map((el) => el.getAttribute("aria-label") ?? el.innerText.trim().split("\n").pop())),
    ["Home, needs ADB", "Apps, needs ADB", "Remote", "Tweaks, needs ADB", "More"],
  );

  // Explicit Disconnect in switcher flips remoteAuto to false and navigates to Onboarding.
  await page.locator('[data-testid="remote-switcher-pill"]').click();
  await page.getByRole("dialog", { name: "Switch TV" }).waitFor();
  await page.getByRole("button", { name: "Disconnect", exact: true }).click();
  await page.getByRole("button", { name: /Use as a remote/ }).waitFor();

  const stored = await page.evaluate(() => JSON.parse(localStorage.getItem("atv.launch.v1") || "null"));
  assert.equal(stored?.remoteAuto, false);

  // Next boot lands on Onboarding when keeping storage without forcing initialLaunchMode.
  const page2 = await context.newPage();
  page2.on("pageerror", (error) => errors.push(error.message));
  await page2.addInitScript(installBackend, { keepStorage: true, remote2Saved });
  await page2.goto(origin);
  await page2.getByRole("button", { name: /Use as a remote/ }).waitFor();
});
