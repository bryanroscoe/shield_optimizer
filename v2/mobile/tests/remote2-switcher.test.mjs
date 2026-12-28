// TV Switcher identity merging, switching without leaving Remote, and ADB-gated UI visibility (SIMULATED).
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

function installBackend() {
  localStorage.clear();
  localStorage.setItem(
    "atv.savedDevices.v1",
    JSON.stringify([
      {
        host: "192.168.1.42",
        connectPort: 5555,
        name: "Living Room Shield",
        deviceType: "shield",
        hardwareId: "0323220012345",
        lastUsed: "2026-12-10T00:00:00.000Z",
      },
      {
        host: "192.168.1.99",
        connectPort: 5555,
        name: "Guest ADB TV",
        deviceType: "googletv",
        hardwareId: "HW-GUEST-99",
        lastUsed: "2026-12-09T00:00:00.000Z",
      },
    ]),
  );
  localStorage.setItem(
    "atvopt.remotePins",
    JSON.stringify({
      "0323220012345": ["com.netflix.ninja"],
      "r2:bedroom": ["com.google.android.youtube.tv", "com.example.customtv"],
    }),
  );
  localStorage.setItem("atv.remoteScreenView.v1", "1");

  window.remote2Saved = [
    {
      id: "r2:shield",
      short: "4A91F2",
      name: "Living Room Shield",
      lastHost: "192.168.1.42",
      lastPort: 6466,
      model: "SHIELD Android TV",
      vendor: "NVIDIA",
      pairedAt: "2026-12-10T00:00:00Z",
      lastUsed: "2026-12-10T00:00:00Z",
      adbLink: { hardwareId: "0323220012345", verifiedAt: "2026-12-10T00:00:00Z", method: "adb_loopback" },
    },
    {
      // Same IP as Guest ADB TV is intentionally NOT merged when hardwareId doesn't match / isn't verified!
      id: "r2:bedroom",
      short: "8C3E10",
      name: "Bedroom Google TV",
      lastHost: "192.168.1.99",
      lastPort: 6466,
      model: "Chromecast",
      vendor: "Google",
      pairedAt: "2026-12-10T00:00:00Z",
      lastUsed: "2026-12-10T00:00:00Z",
      adbLink: null,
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
  window.adbConnected = true;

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
          window.adbConnected = true;
          return { ok: true, host: "192.168.1.42", message: "Connected." };
        case "wireless_disconnect":
          window.adbConnected = false;
          return { ok: true, message: "Disconnected." };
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
                  properties: { serial_number: "0323220012345", friendly_name: "Living Room Shield" },
                },
              ]
            : [];
        case "device_profile":
          return {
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
            properties: { serial_number: "0323220012345", friendly_name: "Living Room Shield" },
            package_count: 10,
            tier: "FullySupported",
            profile_id: "nvidia-mdarcy-30",
          };
        case "list_apps":
          return [];
        case "list_launchable_apps":
          return [{ package: "com.netflix.ninja", name: "Netflix" }];
        case "capture_screen_frame":
          return {
            base64: "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==",
            width: 1,
            height: 1,
          };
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
          window.remote2Status = { ...window.remote2Status, tvId: null, liveness: "idle" };
          return null;
        case "remote2_verify_adb_link":
          return { linked: true, reason: "match", tv: window.remote2Saved[0] };
        default:
          return null;
      }
    },
  };
}

test("buildSwitcherRows merges ONLY on verified adbLink.hardwareId, never same IP", async (t) => {
  const page = await browser.newPage({ viewport: { width: 384, height: 812 }, isMobile: true, hasTouch: true });
  t.after(() => page.close());
  const errors = [];
  page.on("pageerror", (error) => errors.push(error.message));
  t.after(() => assert.deepEqual(errors, [], "no page errors"));

  await page.addInitScript(installBackend);
  await page.goto(origin);

  const rows = await page.evaluate(async () => {
    const { buildSwitcherRows } = await import("/src/components/TvSwitcherSheet.svelte");
    return buildSwitcherRows(
      [
        {
          id: "r2:linked",
          short: "111111",
          name: "Linked Shield",
          lastHost: "10.0.0.5",
          lastPort: 6466,
          model: null,
          vendor: null,
          pairedAt: "2026-12-10T00:00:00Z",
          lastUsed: "2026-12-10T00:00:00Z",
          adbLink: { hardwareId: "hw-match", verifiedAt: "2026-12-10T00:00:00Z" },
        },
        {
          id: "r2:same-ip-unverified",
          short: "222222",
          name: "Same IP Unverified",
          lastHost: "192.168.1.99",
          lastPort: 6466,
          model: null,
          vendor: null,
          pairedAt: "2026-12-10T00:00:00Z",
          lastUsed: "2026-12-10T00:00:00Z",
          adbLink: null,
        },
        {
          id: "r2:mismatch",
          short: "333333",
          name: "Mismatch Link",
          lastHost: "192.168.1.99",
          lastPort: 6466,
          model: null,
          vendor: null,
          pairedAt: "2026-12-10T00:00:00Z",
          lastUsed: "2026-12-10T00:00:00Z",
          adbLink: { hardwareId: "hw-other", verifiedAt: "2026-12-10T00:00:00Z" },
        },
      ],
      [
        { host: "192.168.1.50", connectPort: 5555, name: "Shield ADB", deviceType: "shield", hardwareId: "hw-match", lastUsed: "2026-12-10T00:00:00Z" },
        { host: "192.168.1.99", connectPort: 5555, name: "Same IP ADB", deviceType: "googletv", hardwareId: "hw-real", lastUsed: "2026-12-10T00:00:00Z" },
      ],
    );
  });

  // 3 remotes (only r2:linked merged with Shield ADB) + 1 unmerged Same IP ADB = 4 rows.
  assert.equal(rows.length, 4);
  assert.equal(rows[0].remoteTv?.id, "r2:linked");
  assert.equal(rows[0].adbDevice?.hardwareId, "hw-match");
  assert.equal(rows[1].remoteTv?.id, "r2:same-ip-unverified");
  assert.equal(rows[1].adbDevice, null);
  assert.equal(rows[2].remoteTv?.id, "r2:mismatch");
  assert.equal(rows[2].adbDevice, null);
  assert.equal(rows[3].remoteTv, null);
  assert.equal(rows[3].adbDevice?.name, "Same IP ADB");
});

test("switching TV stays on Remote, hides unlinked ADB-only UI, and scopes pins per TV id", async (t) => {
  const page = await browser.newPage({ viewport: { width: 384, height: 812 }, isMobile: true, hasTouch: true });
  t.after(() => page.close());
  const errors = [];
  page.on("pageerror", (error) => errors.push(error.message));
  t.after(() => assert.deepEqual(errors, [], "no page errors"));

  await page.addInitScript(installBackend);
  await page.goto(origin);

  await page.evaluate(async () => {
    const { session } = await import("/src/lib/session.svelte.ts");
    const { remote2 } = await import("/src/lib/remote2.svelte.ts");
    const { router } = await import("/src/lib/router.svelte.ts");
    await session.connect("192.168.1.42", 5555);
    await remote2.load();
    await remote2.activate("r2:shield", { force: true });
    router.reset("dashboard");
    router.navigate("remote");
  });

  // On linked Living Room Shield: Screen View, Find remote, Compat toggle, and Netflix pin are visible.
  await page.locator('[data-testid="screen-view"]').waitFor();
  await page.getByRole("button", { name: "Find remote" }).waitFor();
  await page.locator('[data-testid="connection-pill"]').click();
  await page.getByLabel("Compatibility mode (slower, universal)").waitFor();
  await page.getByRole("dialog", { name: "Connection" }).getByRole("button", { name: "Close" }).click();
  await page.getByRole("button", { name: "Open Netflix" }).waitFor();

  // Open switcher and switch to unlinked Bedroom Google TV (shares IP 192.168.1.99 with Guest ADB TV!).
  await page.locator('[data-testid="remote-switcher-pill"]').click();
  await page.getByRole("dialog", { name: "Switch TV" }).waitFor();
  await page.getByRole("button", { name: /Bedroom Google TV/ }).click();

  // Still on Remote; Bedroom Google TV pins (YouTube friendly label + custom package id) are shown,
  // ADB-only widgets for Bedroom Google TV are hidden even while another ADB TV is connected.
  await page.getByRole("button", { name: "Open YouTube" }).waitFor();
  await page.getByRole("button", { name: "Open com.example.customtv" }).waitFor();
  assert.equal(await page.getByRole("button", { name: "Open Netflix" }).count(), 0);
  assert.equal(await page.locator('[data-testid="screen-view"]').count(), 0);
  assert.equal(await page.getByRole("button", { name: "Find remote" }).count(), 0);
  await page.locator('[data-testid="connection-pill"]').click();
  await page.getByRole("dialog", { name: "Connection" }).waitFor();
  assert.equal(await page.getByLabel("Compatibility mode (slower, universal)").count(), 0);
  await page.getByRole("dialog", { name: "Connection" }).getByRole("button", { name: "Close" }).click();
  assert.equal(await page.locator('nav[aria-label="Main"]').count(), 1);
});
