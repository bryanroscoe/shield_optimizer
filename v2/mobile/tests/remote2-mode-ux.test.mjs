// Remote v2 UX fixes: header alignment & sizing, post-ADB Remote entry,
// one-line header, Connection list, tabs that need ADB, separate Apps section,
// Remote-only pinning (common + custom), and pin migration (SIMULATED).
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

function installBackend(options = {}) {
  localStorage.clear();
  localStorage.setItem("atv.autoConnect.v1", "0");
  if (options.savedDevices) {
    localStorage.setItem("atv.savedDevices.v1", JSON.stringify(options.savedDevices));
  }
  if (options.pins) {
    localStorage.setItem("atvopt.remotePins", JSON.stringify(options.pins));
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
  window.adbConnected = Boolean(options.adbConnected);
  window.adbDevice = options.adbDevice ?? {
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
    properties: { serial_number: "HW-SHIELD-1", friendly_name: "Bedroom Shield" },
  };
  window.launchedPackages = [];
  window.calls = [];
  window.failRemote2Connect = Boolean(options.failRemote2Connect);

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
          window.adbConnected = true;
          return { ok: true, host: args.host ?? "192.168.1.42", message: "Connected." };
        case "wireless_disconnect":
          window.adbConnected = false;
          return { ok: true, message: "Disconnected." };
        case "wireless_status":
          return window.adbConnected
            ? { connected: true, serial: window.adbDevice.serial, host: "192.168.1.42" }
            : { connected: false };
        case "list_devices":
          return window.adbConnected ? [window.adbDevice] : [];
        case "device_profile":
          return { ...window.adbDevice, package_count: 10, tier: "FullySupported", profile_id: "nvidia-mdarcy-30" };
        case "health_report":
          return { ram: { free_mb: 1024, total_mb: 2048 }, storage: { used_percent: 25 }, display: {}, top_memory: [] };
        case "app_list_for_device":
        case "list_launchable_apps":
          return [{ package: "com.netflix.ninja", name: "Netflix" }];
        case "list_installed_packages":
        case "list_other_packages":
        case "boot_packages":
        case "recent_background_packages":
        case "user_installed_packages":
        case "list_snapshots":
        case "list_backups":
          return [];
        case "package_states":
        case "app_memory_map":
        case "app_storage_map":
        case "app_usage_map":
          return {};
        case "remote_warm":
          return { transport: "channel", message: "Fast control channel ready." };
        case "send_key":
          return { ok: true, transport: "channel", message: "" };
        case "remote2_take_launch_target":
          return null;
        case "remote2_list_saved":
          return window.remote2Saved;
        case "remote2_status":
          return window.remote2Status;
        case "remote2_discover":
          return { tvs: [], error: null };
        case "remote2_pair_start":
          return { pairingId: "pair-1", identity: { id: "r2:new", short: "AAAAAA" }, alreadySaved: false };
        case "remote2_connect": {
          const tv = window.remote2Saved.find((x) => x.id === args.tvId) ?? null;
          if (window.failRemote2Connect || !tv) {
            window.remote2Status = {
              tvId: args.tvId,
              generation: args.generation ?? 1,
              liveness: "lost",
              power: "unknown",
              volume: null,
              textField: null,
              currentApp: null,
              lastError: "REMOTE2_LOST: The TV stopped answering the remote.",
            };
            return {
              ok: false,
              code: "REMOTE2_LOST",
              message: "REMOTE2_LOST: The TV stopped answering the remote.",
              tv,
            };
          }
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
        case "remote2_launch_app":
          window.launchedPackages.push(args.package);
          return { ok: true, message: "Sent.", transport: "remote2", delivered: "written" };
        case "remote2_verify_adb_link":
          if (options.linkReason) return { linked: false, reason: options.linkReason, tv: null };
          return { linked: false, reason: "no-remote-service", tv: window.remote2Saved[0] ?? null };
        default:
          return null;
      }
    },
  };
}

const LINKED_TV = {
  id: "r2:shield",
  short: "4A91F2",
  name: "Bedroom Shield",
  lastHost: "192.168.1.42",
  lastPort: 6466,
  model: "SHIELD Android TV",
  vendor: "NVIDIA",
  pairedAt: "2026-12-10T00:00:00Z",
  lastUsed: "2026-12-10T00:00:00Z",
  adbLink: { hardwareId: "HW-SHIELD-1", verifiedAt: "2026-12-10T00:00:00Z", method: "adb-loopback-cert" },
};

const SAVED_ADB = {
  host: "192.168.1.42",
  connectPort: 5555,
  name: "Bedroom Shield",
  deviceType: "shield",
  hardwareId: "HW-SHIELD-1",
  lastUsed: "2026-12-10T00:00:00.000Z",
};

test("one-line header, help position and sizing stay inside 384x812 and 412x915 viewports", async (t) => {
  for (const vp of [
    { width: 384, height: 812 },
    { width: 412, height: 915 },
  ]) {
    const page = await browser.newPage({ viewport: vp, isMobile: true, hasTouch: true });
    const errors = [];
    page.on("pageerror", (e) => errors.push(e.message));
    await page.addInitScript(installBackend, {
      savedDevices: [SAVED_ADB],
      remote2Saved: [LINKED_TV],
      adbConnected: true,
    });
    await page.goto(origin);
    await page.evaluate(async () => {
      const { session } = await import("/src/lib/session.svelte.ts");
      const { remote2 } = await import("/src/lib/remote2.svelte.ts");
      const { router } = await import("/src/lib/router.svelte.ts");
      await session.connect("192.168.1.42", 5555);
      await remote2.load();
      remote2.setTarget({ kind: "adb" });
      router.reset("dashboard");
      router.navigate("remote");
    });
    await page.locator('[data-testid="connection-pill"]').waitFor();
    const layout = await page.evaluate((width) => {
      const topline = document.querySelector(".topline");
      const rects = [
        '[data-testid="remote-switcher-pill"]',
        '[data-testid="connection-pill"]',
        'button[aria-label="Find remote"]',
      ].map((sel) => topline.querySelector(sel).getBoundingClientRect());
      const centers = rects.map((r) => r.top + r.height / 2);
      const dock = document.querySelector("[data-shortcuts]").getBoundingClientRect();
      const help = [...document.querySelectorAll(".help-link")].at(-1).getBoundingClientRect();
      return {
        overflow: document.documentElement.scrollWidth > window.innerWidth,
        centerSpread: Math.max(...centers) - Math.min(...centers),
        inOrder: rects[0].right <= rects[1].left && rects[1].right <= rects[2].left,
        fits: rects[0].left >= 0 && rects[2].right <= width + 1,
        tall: rects.every((r) => r.height >= 44 && r.width >= 44),
        appsFits: dock.x >= 0 && dock.x + dock.width <= width + 1,
        helpBelowApps: help.top >= dock.bottom,
      };
    }, vp.width);
    assert.equal(layout.overflow, false, `${vp.width}x${vp.height} horizontal overflow`);
    assert.ok(layout.centerSpread < 1, `TV, connection and Find remote share one line (${layout.centerSpread}px)`);
    assert.equal(layout.inOrder, true, "TV, then connection, then Find remote");
    assert.equal(layout.fits, true, "header fits the viewport");
    assert.equal(layout.tall, true, "44px targets");
    assert.equal(layout.appsFits, true, "Apps section fits viewport");
    assert.equal(layout.helpBelowApps, true, "Remote controls help is at the bottom");
    assert.deepEqual(errors, []);
    await page.close();
  }
});

test("connecting via ADB clears a stale failed remote2 target so Remote tab opens cleanly in ADB mode", async (t) => {
  const page = await browser.newPage({ viewport: { width: 384, height: 812 }, isMobile: true, hasTouch: true });
  t.after(() => page.close());
  const errors = [];
  page.on("pageerror", (e) => errors.push(e.message));
  t.after(() => assert.deepEqual(errors, []));

  await page.addInitScript(installBackend, {
    savedDevices: [SAVED_ADB],
    remote2Saved: [{ ...LINKED_TV, adbLink: null }],
    failRemote2Connect: true,
  });
  await page.goto(origin);

  await page.evaluate(async () => {
    const { remote2 } = await import("/src/lib/remote2.svelte.ts");
    const { router } = await import("/src/lib/router.svelte.ts");
    const { preferences } = await import("/src/lib/preferences.svelte.ts");
    preferences.setRemoteTransportPref("remote2");
    await remote2.load();
    await remote2.activate("r2:shield");
    router.reset("remote");
  });
  await page.locator('[data-testid="remote2-lost-banner"]').waitFor();

  // Go back to Onboarding and connect via ADB (emulates HandleConnected in App.svelte).
  await page.evaluate(async () => {
    const { router } = await import("/src/lib/router.svelte.ts");
    router.reset("onboarding");
  });
  await page.getByRole("button", { name: /Bedroom Shield/ }).first().click();
  await page.waitForFunction(() => document.querySelector(".device-name")?.textContent?.includes("Bedroom Shield"));

  await page.getByRole("button", { name: "Remote", exact: true }).click();
  await page.locator('[data-testid="connection-pill"]').waitFor();
  assert.equal(await page.locator('[data-testid="remote2-lost-banner"]').count(), 0, "no stale REMOTE2_LOST banner");
  assert.equal(
    await page.evaluate(() => localStorage.getItem("atv.remoteTransportPref.v1")),
    "auto",
    "a leftover Remote only choice does not apply to the new TV",
  );
  assert.match(await page.locator('[data-testid="connection-pill"]').innerText(), /ADB/);
});

test("from ADB, the Connection list switches to a paired Wi-Fi remote or starts pairing one", async (t) => {
  // 1) Linked TV: one tap switches.
  const page1 = await browser.newPage({ viewport: { width: 384, height: 812 }, isMobile: true, hasTouch: true });
  await page1.addInitScript(installBackend, {
    savedDevices: [SAVED_ADB],
    remote2Saved: [LINKED_TV],
    adbConnected: true,
  });
  await page1.goto(origin);
  await page1.evaluate(async () => {
    const { session } = await import("/src/lib/session.svelte.ts");
    const { remote2 } = await import("/src/lib/remote2.svelte.ts");
    const { router } = await import("/src/lib/router.svelte.ts");
    const { preferences } = await import("/src/lib/preferences.svelte.ts");
    preferences.setRemoteTransportPref("adb");
    await session.connect("192.168.1.42", 5555);
    await remote2.load();
    remote2.setTarget({ kind: "adb" });
    router.reset("dashboard");
    router.navigate("remote");
  });
  await page1.locator('[data-testid="connection-pill"][data-connection="adb"].live').click();
  await page1.locator('[data-option="remote2"]').click();
  await page1.locator('[data-testid="connection-pill"][data-connection="remote2"].live').waitFor();
  assert.equal(await page1.getByRole("dialog", { name: "Connection" }).count(), 0);
  await page1.close();

  // 2) No pairing: the same row opens RemoteSetup pre-targeted to the TV's IP.
  const page2 = await browser.newPage({ viewport: { width: 384, height: 812 }, isMobile: true, hasTouch: true });
  await page2.addInitScript(installBackend, {
    savedDevices: [SAVED_ADB],
    remote2Saved: [],
    adbConnected: true,
  });
  await page2.goto(origin);
  await page2.evaluate(async () => {
    const { session } = await import("/src/lib/session.svelte.ts");
    const { remote2 } = await import("/src/lib/remote2.svelte.ts");
    const { router } = await import("/src/lib/router.svelte.ts");
    await session.connect("192.168.1.42", 5555);
    await remote2.load();
    remote2.setTarget({ kind: "adb" });
    router.reset("dashboard");
    router.navigate("remote");
  });
  await page2.locator('[data-testid="connection-pill"]').click();
  await page2.locator('[data-option="remote2"]').getByText("Not set up").waitFor();
  assert.equal(await page2.locator('[data-option="auto"]').isDisabled(), true);
  await page2.locator('[data-option="remote2"]').click();
  await page2.getByRole("heading", { name: "Enter TV pairing code" }).waitFor();
  await page2.getByText(/192\.168\.1\.42/).waitFor();
  await page2.close();
});

test("the Connection list connects a saved ADB TV and switches Wi-Fi remote <-> ADB <-> Auto", async (t) => {
  const page = await browser.newPage({ viewport: { width: 384, height: 812 }, isMobile: true, hasTouch: true });
  t.after(() => page.close());
  const errors = [];
  page.on("pageerror", (e) => errors.push(e.message));
  t.after(() => assert.deepEqual(errors, []));

  await page.addInitScript(installBackend, {
    savedDevices: [SAVED_ADB],
    remote2Saved: [LINKED_TV],
    adbConnected: false,
  });
  await page.goto(origin);
  await page.evaluate(async () => {
    const { remote2 } = await import("/src/lib/remote2.svelte.ts");
    const { router } = await import("/src/lib/router.svelte.ts");
    const { preferences } = await import("/src/lib/preferences.svelte.ts");
    preferences.setRemoteTransportPref("remote2");
    await remote2.load();
    await remote2.activate("r2:shield");
    router.reset("remote");
  });

  const pill = page.locator('[data-testid="connection-pill"]');
  const live = (kind) => page.locator(`[data-testid="connection-pill"][data-connection="${kind}"].live`);
  const pick = async (option) => {
    await pill.click();
    await page.locator(`[data-option="${option}"]`).click();
  };
  const selected = async () => {
    await pill.click();
    const key = await page.locator('[data-option][aria-pressed="true"]').getAttribute("data-option");
    await page.getByRole("dialog", { name: "Connection" }).getByRole("button", { name: "Close" }).click();
    return key;
  };

  // Only the Wi-Fi remote is connected, so it is the one marked.
  await live("remote2").waitFor();
  assert.equal(await selected(), "remote2");

  // One tap on ADB connects the saved TV proven to be this one, and unlocks the tabs.
  const home = page.locator('nav[aria-label="Main"]').getByRole("button", { name: "Home, needs ADB" });
  await home.waitFor();
  await pick("adb");
  await live("adb").waitFor();
  await home.waitFor({ state: "detached" });
  assert.equal(await selected(), "adb");

  await pick("remote2");
  await live("remote2").waitFor();
  assert.equal(await selected(), "remote2");
  await pick("adb");
  await live("adb").waitFor();
  await pick("auto");
  await live("remote2").waitFor();
  assert.equal(await selected(), "auto");
  assert.equal(await page.evaluate(() => localStorage.getItem("atv.remoteTransportPref.v1")), "auto");
});

test("a tab that needs ADB offers the connection, opens itself once connected and leaves the remote alone", async (t) => {
  const page = await browser.newPage({ viewport: { width: 384, height: 812 }, isMobile: true, hasTouch: true });
  t.after(() => page.close());
  const errors = [];
  page.on("pageerror", (e) => errors.push(e.message));
  t.after(() => assert.deepEqual(errors, []));

  await page.addInitScript(installBackend, {
    savedDevices: [SAVED_ADB],
    remote2Saved: [LINKED_TV],
    adbConnected: false,
  });
  await page.goto(origin);
  await page.evaluate(async () => {
    const { remote2 } = await import("/src/lib/remote2.svelte.ts");
    const { router } = await import("/src/lib/router.svelte.ts");
    const { setRemoteLaunchMode } = await import("/src/lib/launchMode.ts");
    await remote2.load();
    await remote2.activate("r2:shield");
    setRemoteLaunchMode("r2:shield", "Bedroom Shield", true);
    router.reset("remote");
  });
  const launch = () => page.evaluate(() => JSON.parse(localStorage.getItem("atv.launch.v1")));
  const current = () => page.evaluate(async () => [...(await import("/src/lib/router.svelte.ts")).router.stack]);
  const tabs = page.locator('nav[aria-label="Main"]');
  const before = await launch();

  // Not now: nothing connects, still on Remote.
  await tabs.getByRole("button", { name: "Apps, needs ADB" }).click();
  const gate = page.getByRole("dialog", { name: "Apps needs ADB" });
  await gate.getByRole("button", { name: "Not now" }).click();
  await gate.waitFor({ state: "detached" });
  assert.deepEqual(await current(), ["remote"]);

  // More works without ADB, marks its ADB tools, and Back returns to Remote, not an empty Home.
  await tabs.getByRole("button", { name: "More", exact: true }).click();
  assert.deepEqual(await current(), ["remote", "more"]);
  await page.getByRole("button", { name: /^Files/ }).getByText("Needs ADB").waitFor();
  await page.getByRole("button", { name: /^Files/ }).click();
  await page.getByRole("dialog", { name: "Files needs ADB" }).getByRole("button", { name: "Not now" }).click();
  await page.evaluate(async () => (await import("/src/lib/router.svelte.ts")).router.back());
  assert.deepEqual(await current(), ["remote"]);

  await tabs.getByRole("button", { name: "Apps, needs ADB" }).click();
  await gate.getByRole("button", { name: "Connect over ADB" }).click();
  await page.waitForFunction(async () => (await import("/src/lib/router.svelte.ts")).router.current === "apps");
  assert.deepEqual(await launch(), before, "the app still opens on Remote next time");
  await tabs.getByRole("button", { name: "Remote", exact: true }).click();
  await page.locator('[data-testid="connection-pill"][data-connection="remote2"].live').waitFor();
});

test("an unlinked remote never assumes a saved ADB TV is the same TV", async (t) => {
  const page = await browser.newPage({ viewport: { width: 384, height: 812 }, isMobile: true, hasTouch: true });
  t.after(() => page.close());
  await page.addInitScript(installBackend, {
    savedDevices: [SAVED_ADB],
    remote2Saved: [{ ...LINKED_TV, adbLink: null }],
    adbConnected: false,
  });
  await page.goto(origin);
  await page.evaluate(async () => {
    const { remote2 } = await import("/src/lib/remote2.svelte.ts");
    const { router } = await import("/src/lib/router.svelte.ts");
    await remote2.load();
    await remote2.activate("r2:shield");
    router.reset("remote");
  });
  // Same address, no verified link: no Shield-only control, and the person picks the TV.
  assert.equal(await page.getByRole("button", { name: /Find remote/ }).count(), 0);
  await page.getByRole("button", { name: "Home, needs ADB" }).click();
  const gate = page.getByRole("dialog", { name: "Home needs ADB" });
  await gate.getByRole("button", { name: /Bedroom Shield.*Connect/ }).waitFor();
  assert.equal(await gate.getByRole("button", { name: "Connect over ADB" }).count(), 0);
  await gate.getByRole("button", { name: "Not now" }).click();

  await page.locator('[data-testid="connection-pill"]').click();
  await page.locator('[data-option="adb"]').click();
  await page.getByRole("dialog", { name: "Connection" }).getByRole("button", { name: /Bedroom Shield.*Connect/ }).waitFor();
});

test("connecting ADB from the app list keeps it open and reads the TV's apps", async (t) => {
  const page = await browser.newPage({ viewport: { width: 384, height: 812 }, isMobile: true, hasTouch: true });
  t.after(() => page.close());
  await page.addInitScript(installBackend, {
    savedDevices: [SAVED_ADB],
    remote2Saved: [LINKED_TV],
    adbConnected: false,
  });
  await page.goto(origin);
  await page.evaluate(async () => {
    const { remote2 } = await import("/src/lib/remote2.svelte.ts");
    const { router } = await import("/src/lib/router.svelte.ts");
    await remote2.load();
    await remote2.activate("r2:shield");
    router.reset("remote");
  });
  await page.locator("[data-shortcuts]").getByRole("button", { name: "Open or pin an app" }).click();
  const sheet = page.getByRole("dialog", { name: "Open an app" });
  await sheet.getByText("Common TV apps").waitFor();
  await sheet.getByRole("button", { name: "Connect ADB" }).click();
  await page.getByRole("dialog", { name: "The app list needs ADB" }).getByRole("button", { name: "Connect over ADB" }).click();
  await sheet.getByRole("heading", { name: "Apps on this TV" }).waitFor();
  await sheet.getByRole("button", { name: "Open Netflix", exact: true }).waitFor();
  assert.equal(await sheet.getByRole("button", { name: "Open YouTube", exact: true }).count(), 0);
});

test("Type is dimmed without a focused TV field, and goes over ADB when Auto has both", async (t) => {
  const page = await browser.newPage({ viewport: { width: 384, height: 812 }, isMobile: true, hasTouch: true });
  t.after(() => page.close());
  await page.addInitScript(installBackend, {
    savedDevices: [SAVED_ADB],
    remote2Saved: [LINKED_TV],
    adbConnected: false,
  });
  await page.goto(origin);
  await page.evaluate(async () => {
    const { remote2 } = await import("/src/lib/remote2.svelte.ts");
    const { router } = await import("/src/lib/router.svelte.ts");
    await remote2.load();
    await remote2.activate("r2:shield");
    router.reset("remote");
  });
  const type = page.getByRole("button", { name: "Keyboard input" });
  await page.locator(".control-btn.unavailable").waitFor();
  await type.click();
  await page.getByText("Select a text field on the TV first.").waitFor();
  await page.getByRole("button", { name: "Dismiss" }).click();

  await page.evaluate(async () => {
    const { session } = await import("/src/lib/session.svelte.ts");
    await session.connect("192.168.1.42", 5555);
  });
  await page.locator('[data-testid="connection-pill"][data-connection="remote2"].live').waitFor();
  await page.locator(".control-btn.unavailable").waitFor({ state: "detached" });
  await type.click();
  const dialog = page.getByRole("dialog", { name: "Send text to TV" });
  await dialog.getByLabel("Text to send").fill("The Bear");
  await dialog.getByRole("button", { name: "Send text", exact: true }).click();
  await page.waitForFunction(() => window.calls.some((c) => c.command === "send_text"));
  const sent = await page.evaluate(() => window.calls.filter((c) => /send_text$/.test(c.command)).map((c) => c.command));
  assert.deepEqual(sent, ["send_text"]);
});

test("Remote-only Apps section supports pinning common TV apps, custom package IDs, launch, and migration on link", async (t) => {
  const page = await browser.newPage({ viewport: { width: 384, height: 812 }, isMobile: true, hasTouch: true });
  t.after(() => page.close());
  const errors = [];
  page.on("pageerror", (e) => errors.push(e.message));
  t.after(() => assert.deepEqual(errors, []));

  await page.addInitScript(installBackend, {
    savedDevices: [],
    remote2Saved: [{ ...LINKED_TV, adbLink: null }],
    adbConnected: false,
  });
  await page.goto(origin);
  await page.evaluate(async () => {
    const { remote2 } = await import("/src/lib/remote2.svelte.ts");
    const { router } = await import("/src/lib/router.svelte.ts");
    await remote2.load();
    await remote2.activate("r2:shield");
    router.reset("remote");
  });

  const appsSection = page.locator('[data-shortcuts]');
  await appsSection.getByRole("button", { name: "Open or pin an app" }).click();

  const sheet = page.getByRole("dialog", { name: "Open an app" });
  await sheet.getByText("Common TV apps").waitFor();
  await sheet.getByRole("button", { name: "Pin YouTube" }).click();
  await sheet.getByRole("button", { name: "Pin Plex" }).click();
  await sheet.getByLabel("Package ID").fill("com.example.stream");
  await sheet.locator(".custom-pkg-box").getByRole("button", { name: "Pin", exact: true }).click();
  await sheet.getByText("3 of 8 pinned").waitFor();
  await sheet.getByRole("button", { name: "Done" }).click();

  await appsSection.getByRole("button", { name: "Open YouTube" }).click();
  await appsSection.getByRole("button", { name: "Open com.example.stream" }).click();
  await page.waitForFunction(() => window.launchedPackages.length === 2);
  assert.deepEqual(await page.evaluate(() => window.launchedPackages), [
    "com.google.android.youtube.tv",
    "com.example.stream",
  ]);

  // Simulate verifying the ADB link for r2:shield -> HW-SHIELD-1 and confirm pins migrate cleanly.
  await page.evaluate(async () => {
    const { remote2 } = await import("/src/lib/remote2.svelte.ts");
    remote2.saved = remote2.saved.map((tv) =>
      tv.id === "r2:shield"
        ? { ...tv, adbLink: { hardwareId: "HW-SHIELD-1", verifiedAt: "2026-12-19T00:00:00Z", method: "adb-loopback-cert" } }
        : tv,
    );
    remote2.epoch += 1;
  });
  await page.waitForFunction(() => {
    const stored = JSON.parse(localStorage.getItem("atvopt.remotePins") || "{}");
    return Array.isArray(stored["HW-SHIELD-1"]) && !stored["r2:shield"];
  });
  const storedPins = await page.evaluate(() => JSON.parse(localStorage.getItem("atvopt.remotePins") || "{}"));
  assert.deepEqual(storedPins, {
    "HW-SHIELD-1": ["com.google.android.youtube.tv", "com.plexapp.android", "com.example.stream"],
  });
});

test("BottomTabs centers prominent Remote tab with settings_remote and Remote labels Recents/Wake/Settings", async (t) => {
  for (const vp of [
    { width: 320, height: 640 },
    { width: 384, height: 812 },
    { width: 412, height: 915 },
  ]) {
    const page = await browser.newPage({ viewport: vp, isMobile: true, hasTouch: true });
    const errors = [];
    page.on("pageerror", (e) => errors.push(e.message));
    await page.addInitScript(installBackend, {
      savedDevices: [SAVED_ADB],
      remote2Saved: [LINKED_TV],
      adbConnected: true,
    });
    await page.goto(origin);
    await page.evaluate(async () => {
      const { session } = await import("/src/lib/session.svelte.ts");
      const { remote2 } = await import("/src/lib/remote2.svelte.ts");
      const { router } = await import("/src/lib/router.svelte.ts");
      await session.connect("192.168.1.42", 5555);
      await remote2.load();
      remote2.setTarget({ kind: "adb" });
      router.reset("dashboard");
      router.navigate("remote");
    });
    await page.getByRole("button", { name: "Wake the TV", exact: true }).waitFor();

    const check = await page.evaluate(() => {
      const tabs = [...document.querySelectorAll(".bottom-tabs .tab-btn")];
      const labels = tabs.map((b) => b.querySelector(".tab-label")?.textContent?.trim());
      const centerIcon = tabs[2]?.querySelector(".msr");
      const sideIcon = tabs[0]?.querySelector(".msr");
      const centerFontSize = centerIcon ? parseFloat(getComputedStyle(centerIcon).fontSize) : 0;
      const sideFontSize = sideIcon ? parseFloat(getComputedStyle(sideIcon).fontSize) : 0;

      const recentsBtn = document.querySelector('button[aria-label="Recents"]');
      const recentsIcon = recentsBtn?.querySelector(".msr")?.textContent?.trim();
      const recentsText = recentsBtn?.textContent ?? "";

      const wakeBtn = document.querySelector('button[aria-label="Wake the TV"]');
      const wakeIcon = wakeBtn?.querySelector(".msr")?.textContent?.trim();
      const wakeText = wakeBtn?.textContent ?? "";

      const utilButtons = [...document.querySelectorAll(".keyboard-controls .control-btn")];
      const utilClipped = utilButtons
        .filter((b) => b.scrollWidth > b.clientWidth + 1)
        .map((b) => b.getAttribute("aria-label"));
      const utilMinHeight = Math.min(...utilButtons.map((b) => b.getBoundingClientRect().height));

      return {
        overflow: document.documentElement.scrollWidth > window.innerWidth,
        labels,
        centerIconName: centerIcon?.textContent?.trim(),
        centerLarger: centerFontSize > sideFontSize,
        hasCenterBadge: Boolean(tabs[2]?.querySelector(".center-icon-badge")),
        recentsIcon,
        recentsHasLabel: recentsText.includes("Recents"),
        wakeIcon,
        wakeHasLabel: wakeText.includes("Wake"),
        utilClipped,
        utilMinHeight,
      };
    });

    assert.equal(check.overflow, false, `${vp.width}px horizontal overflow`);
    assert.deepEqual(check.labels, ["Home", "Apps", "Remote", "Tweaks", "More"]);
    assert.equal(check.centerIconName, "settings_remote");
    assert.equal(check.centerLarger, true, "center Remote icon larger than side tabs");
    assert.equal(check.hasCenterBadge, true, "center Remote tab has prominent badge");
    assert.equal(check.recentsIcon, "apps");
    assert.equal(check.recentsHasLabel, true);
    assert.equal(check.wakeIcon, "bolt");
    assert.equal(check.wakeHasLabel, true);
    assert.deepEqual(check.utilClipped, [], `${vp.width}px utility buttons clipped`);
    assert.ok(check.utilMinHeight >= 44, `${vp.width}px utility button height ${check.utilMinHeight}`);
    assert.deepEqual(errors, []);
    await page.close();
  }
});

test("a failed Remote v2 press is reported or falls back while the target is the linked ADB TV", async (t) => {
  const page = await browser.newPage({ viewport: { width: 384, height: 812 }, isMobile: true, hasTouch: true });
  t.after(() => page.close());
  await page.addInitScript(installBackend, { savedDevices: [SAVED_ADB], remote2Saved: [LINKED_TV] });
  await page.goto(origin);
  await page.evaluate(async () => {
    const { session } = await import("/src/lib/session.svelte.ts");
    const { remote2 } = await import("/src/lib/remote2.svelte.ts");
    const { router } = await import("/src/lib/router.svelte.ts");
    const { preferences } = await import("/src/lib/preferences.svelte.ts");
    preferences.setRemoteTransportPref("auto");
    await session.connect("192.168.1.42", 5555);
    await remote2.load();
    await remote2.activate("r2:shield");
    remote2.setTarget({ kind: "adb" });
    router.reset("remote");
    const invoke = window.__TAURI_INTERNALS__.invoke;
    window.__TAURI_INTERNALS__.invoke = (command, args) =>
      command === "remote2_send_key"
        ? Promise.resolve({ ok: false, message: "The TV dropped that press.", transport: "remote2", delivered: window.delivered })
        : invoke(command, args);
    window.delivered = "unknown";
  });
  await page.locator('[data-testid="connection-pill"][data-connection="remote2"].live').waitFor();
  const adbPresses = () => page.evaluate(() => window.calls.filter((c) => c.command === "send_key").length);

  await page.getByRole("button", { name: "Mute" }).click();
  await page.getByText("The TV dropped that press.").waitFor();
  assert.equal(await adbPresses(), 0, "a press that may have landed is never replayed");

  await page.evaluate(() => (window.delivered = "not-sent"));
  await page.getByRole("button", { name: "Mute" }).click();
  await page.waitForFunction(() => window.calls.some((c) => c.command === "send_key"));
  assert.equal(await adbPresses(), 1);
});

async function openRemoteWithBothConnections(t, options, pref) {
  const page = await browser.newPage({ viewport: { width: 384, height: 812 }, isMobile: true, hasTouch: true });
  t.after(() => page.close());
  await page.addInitScript(installBackend, options);
  await page.goto(origin);
  await page.evaluate(async (chosenPref) => {
    const { session } = await import("/src/lib/session.svelte.ts");
    const { remote2 } = await import("/src/lib/remote2.svelte.ts");
    const { router } = await import("/src/lib/router.svelte.ts");
    const { preferences } = await import("/src/lib/preferences.svelte.ts");
    preferences.setRemoteTransportPref(chosenPref);
    await remote2.load();
    await session.connect("192.168.1.42", 5555);
    await remote2.activate("r2:shield");
    router.reset("remote");
  }, pref);
  return page;
}

test("the lost banner offers ADB only when it reaches the same verified TV", async (t) => {
  const lost = { savedDevices: [SAVED_ADB], remote2Saved: [LINKED_TV], failRemote2Connect: true };
  const useAdb = (page) =>
    page.locator('[data-testid="remote2-lost-banner"]').getByRole("button", { name: "Use ADB" });

  const same = await openRemoteWithBothConnections(t, lost, "remote2");
  await useAdb(same).click();
  await same.locator('[data-testid="connection-pill"][data-connection="adb"].live').waitFor();

  const adbDevice = {
    id: 1,
    serial: "192.168.1.42:5555",
    status: "device",
    connection: "network",
    model: "Other TV",
    device_type: "google_tv",
    properties: { serial_number: "HW-OTHER-2", friendly_name: "Other TV" },
  };
  const other = await openRemoteWithBothConnections(
    t,
    { ...lost, savedDevices: [], adbDevice },
    "remote2",
  );
  await other.locator('[data-testid="remote2-lost-banner"]').waitFor();
  assert.equal(await useAdb(other).count(), 0);
});

test("pins saved in Remote mode follow the TV when the link is recorded in ADB mode", async (t) => {
  const page = await browser.newPage({ viewport: { width: 384, height: 812 }, isMobile: true, hasTouch: true });
  t.after(() => page.close());
  await page.addInitScript(installBackend, {
    savedDevices: [SAVED_ADB],
    remote2Saved: [{ ...LINKED_TV, adbLink: null }],
    pins: { "r2:shield": ["com.plexapp.android"] },
  });
  await page.goto(origin);
  await page.evaluate(async (linked) => {
    const { session } = await import("/src/lib/session.svelte.ts");
    const { remote2 } = await import("/src/lib/remote2.svelte.ts");
    const { router } = await import("/src/lib/router.svelte.ts");
    await session.connect("192.168.1.42", 5555);
    await remote2.load();
    remote2.setTarget({ kind: "adb" });
    router.reset("remote");
    remote2.saved = [linked];
  }, LINKED_TV);
  await page.getByRole("button", { name: "Open Plex" }).waitFor();
  assert.deepEqual(await page.evaluate(() => JSON.parse(localStorage.getItem("atvopt.remotePins"))), {
    "HW-SHIELD-1": ["com.plexapp.android"],
  });
});

test("a linked TV whose Remote key changed is checked again once, and an old pairing loses the link", async (t) => {
  const page = await openRemoteWithBothConnections(
    t,
    { savedDevices: [SAVED_ADB], remote2Saved: [LINKED_TV] },
    "auto",
  );
  const checks = () =>
    page.evaluate(() => window.calls.filter((c) => c.command === "remote2_verify_adb_link").length);
  await page.locator('[data-testid="connection-pill"][data-connection="remote2"].live').waitFor();
  assert.equal(await checks(), 0, "a working link is not checked again");

  await page.evaluate(async () => {
    const { remote2 } = await import("/src/lib/remote2.svelte.ts");
    remote2.status = {
      ...remote2.status,
      liveness: "lost",
      lastError: "REMOTE2_IDENTITY_CHANGED: This TV has a new identity.",
    };
  });
  await page.waitForFunction(() => window.calls.some((c) => c.command === "remote2_verify_adb_link"));

  const saved = await page.evaluate(async (tv) => {
    const { remote2 } = await import("/src/lib/remote2.svelte.ts");
    const repaired = { ...tv, id: "r2:repaired" };
    remote2.saved = [tv, { ...repaired, adbLink: null }];
    const invoke = window.__TAURI_INTERNALS__.invoke;
    window.__TAURI_INTERNALS__.invoke = (command, args) =>
      command === "remote2_verify_adb_link"
        ? Promise.resolve({ linked: true, reason: "match", tv: repaired })
        : invoke(command, args);
    await remote2.verifyAdbLink("r2:repaired", "192.168.1.42:5555");
    return remote2.saved.map((item) => [item.id, item.adbLink?.hardwareId ?? null]);
  }, LINKED_TV);
  assert.deepEqual(saved, [
    ["r2:shield", null],
    ["r2:repaired", "HW-SHIELD-1"],
  ]);
  assert.equal(await checks(), 1);
});

test("app icons name the TV they are for, retry on the next connection, and keep big ones out of storage", async (t) => {
  const page = await browser.newPage();
  t.after(() => page.close());
  await page.addInitScript(installBackend, {});
  await page.goto(origin);
  const result = await page.evaluate(async () => {
    const { appIcons } = await import("/src/lib/appIcons.svelte.ts");
    const pkg = "com.netflix.ninja";
    const big = "A".repeat(200 * 1024);
    const requests = [];
    let answer = () => Promise.reject(new Error("A different TV answered."));
    const invoke = window.__TAURI_INTERNALS__.invoke;
    window.__TAURI_INTERNALS__.invoke = (command, args) => {
      if (command !== "get_app_icon") return invoke(command, args);
      requests.push(args.expectedHardwareId);
      return answer();
    };
    const settle = () => new Promise((resolve) => setTimeout(resolve, 50));
    const ask = async (generation) => {
      appIcons.ensureIcons("HW-SHIELD-1", "192.168.1.42:5555", generation, [pkg]);
      await settle();
    };
    await ask(1);
    await ask(1);
    const afterMismatch = appIcons.get("HW-SHIELD-1", pkg);
    answer = () => Promise.resolve({ package: pkg, mime: "image/png", base64: big });
    await ask(2);
    return {
      requests,
      afterMismatch,
      shown: appIcons.get("HW-SHIELD-1", pkg) !== null,
      stored: localStorage.getItem("atvopt.appIcons.v1"),
    };
  });
  assert.deepEqual(result.requests, ["HW-SHIELD-1", "HW-SHIELD-1"]);
  assert.equal(result.afterMismatch, null);
  assert.equal(result.shown, true);
  assert.equal(result.stored, "{}");
});

const TV_B = { ...LINKED_TV, id: "r2:b", short: "BBBBBB", name: "TV B", lastHost: "192.168.1.60", adbLink: null };

async function openWifiRemote(t, options, id = "r2:shield") {
  const page = await browser.newPage({ viewport: { width: 384, height: 812 }, isMobile: true, hasTouch: true });
  t.after(() => page.close());
  const errors = [];
  page.on("pageerror", (e) => errors.push(e.message));
  t.after(() => assert.deepEqual(errors, []));
  await page.addInitScript(installBackend, { savedDevices: [SAVED_ADB], adbConnected: false, ...options });
  await page.goto(origin);
  await page.evaluate(async (id) => {
    const { remote2 } = await import("/src/lib/remote2.svelte.ts");
    const { router } = await import("/src/lib/router.svelte.ts");
    const { setRemoteLaunchMode } = await import("/src/lib/launchMode.ts");
    await remote2.load();
    await remote2.activate(id);
    setRemoteLaunchMode(id, remote2.active.name, true);
    router.reset("remote");
  }, id);
  return page;
}

// Holds every ADB dial until `window.finishDial()`.
const holdDial = (page) =>
  page.evaluate(() => {
    const invoke = window.__TAURI_INTERNALS__.invoke;
    window.__TAURI_INTERNALS__.invoke = async (command, args) => {
      if (command === "wireless_connect") await new Promise((resolve) => (window.finishDial = resolve));
      return invoke(command, args);
    };
  });
const finishDial = async (page) => {
  await page.evaluate(() => window.finishDial());
  await page.waitForTimeout(300);
};
const remoteState = (page) =>
  page.evaluate(async () => {
    const { remote2 } = await import("/src/lib/remote2.svelte.ts");
    const { session } = await import("/src/lib/session.svelte.ts");
    const { router } = await import("/src/lib/router.svelte.ts");
    return {
      target: { ...remote2.target },
      launch: JSON.parse(localStorage.getItem("atv.launch.v1")),
      pref: localStorage.getItem("atv.remoteTransportPref.v1") ?? "auto",
      adb: session.isConnected,
      screen: router.current,
    };
  });
const connection = (page) => page.getByRole("dialog", { name: "Connection" });

for (const from of ["the Connection list", "the needs-ADB sheet"]) {
  test(`an ADB dial left behind in ${from} never takes Remote off the TV picked next`, async (t) => {
    const linked = from === "the Connection list";
    const page = await openWifiRemote(t, { remote2Saved: [{ ...LINKED_TV, ...(linked ? {} : { adbLink: null }) }, TV_B] });
    await holdDial(page);
    if (linked) {
      await page.getByTestId("connection-pill").click();
      await page.locator('[data-option="adb"]').click();
      await page.waitForFunction(() => window.finishDial);
      await connection(page).getByRole("button", { name: "Close" }).click();
    } else {
      await page.getByRole("button", { name: "Apps, needs ADB" }).click();
      const gate = page.getByRole("dialog", { name: "Apps needs ADB" });
      await gate.getByRole("button", { name: /Bedroom Shield.*Connect/ }).click();
      await page.waitForFunction(() => window.finishDial);
      await gate.getByRole("button", { name: "Not now" }).click();
    }
    await page.getByTestId("remote-switcher-pill").click();
    await page.getByRole("dialog", { name: "Switch TV" }).getByRole("button", { name: /TV B/ }).click();
    const before = await remoteState(page);
    assert.deepEqual(before.target, { kind: "remote2", id: "r2:b" });
    await finishDial(page);
    assert.deepEqual(await remoteState(page), before);
    assert.equal(before.launch.remote.id, "r2:b");
    assert.equal(before.adb, false, "the dial for the TV left behind is canceled");
  });
}

test("closing the Connection list drops the choice still connecting, and its late error", async (t) => {
  const page = await openWifiRemote(t, { remote2Saved: [LINKED_TV] });
  await holdDial(page);
  const before = await remoteState(page);
  await page.getByTestId("connection-pill").click();
  await page.locator('[data-option="adb"]').click();
  await page.waitForFunction(() => window.finishDial);
  await connection(page).getByRole("button", { name: "Close" }).click();
  await finishDial(page);
  assert.deepEqual(await remoteState(page), { ...before, adb: true }, "ADB joins, the remote stays on Wi-Fi");
  await page.getByTestId("connection-pill").click();
  assert.equal(await connection(page).getByRole("alert").count(), 0);
  assert.equal(await page.locator('[data-option="auto"]').getAttribute("aria-pressed"), "true");
});

test("choosing a different TV's ADB says so and changes nothing", async (t) => {
  const page = await openWifiRemote(t, { remote2Saved: [TV_B], linkReason: "different-tv" }, "r2:b");
  const before = await remoteState(page);
  await page.getByRole("button", { name: "Apps, needs ADB" }).click();
  const gate = page.getByRole("dialog", { name: "Apps needs ADB" });
  await gate.getByRole("button", { name: /Bedroom Shield.*Connect/ }).click();
  await gate.getByText("Bedroom Shield at 192.168.1.42 is a different TV from TV B.").waitFor();
  assert.deepEqual(await remoteState(page), before);
});

test("connecting a TV from Devices makes the next launch open that TV", async (t) => {
  const page = await openWifiRemote(t, { remote2Saved: [TV_B] }, "r2:b");
  await page.evaluate(async () => (await import("/src/lib/router.svelte.ts")).router.push("devices"));
  await page.getByRole("button", { name: /^(Connect|Reconnect)/ }).first().click();
  await page.waitForFunction(async () => (await import("/src/lib/router.svelte.ts")).router.current === "dashboard");
  const { launch, target } = await remoteState(page);
  assert.equal(target.kind, "adb");
  assert.equal(launch.mode, "full");
  assert.equal(launch.remoteAuto, false);
});

const dropAdb = (page) =>
  page.evaluate(async () => {
    (await import("/src/lib/session.svelte.ts")).session.liveness = "lost";
  });

test("a dropped ADB connection stays selected in the Connection list and reconnects from it", async (t) => {
  const page = await browser.newPage({ viewport: { width: 384, height: 812 }, isMobile: true, hasTouch: true });
  t.after(() => page.close());
  await page.addInitScript(installBackend, { savedDevices: [SAVED_ADB], remote2Saved: [], adbConnected: true });
  await page.goto(origin);
  await page.evaluate(async () => {
    const { session } = await import("/src/lib/session.svelte.ts");
    const { remote2 } = await import("/src/lib/remote2.svelte.ts");
    const { router } = await import("/src/lib/router.svelte.ts");
    await session.connect("192.168.1.42", 5555);
    remote2.setTarget({ kind: "adb" });
    router.reset("dashboard");
    router.navigate("remote");
  });
  await dropAdb(page);

  await page.locator("[data-shortcuts] .apps-key").click();
  const apps = page.getByRole("dialog", { name: "Open an app" });
  await apps.getByRole("button", { name: "Reconnect ADB" }).waitFor();
  assert.equal(await apps.getByText("Wi-Fi remote").count(), 0);
  await apps.getByRole("button", { name: "Done" }).click();

  await page.getByTestId("connection-pill").click();
  const adb = page.locator('[data-option="adb"]');
  assert.equal(await adb.getAttribute("aria-pressed"), "true");
  await adb.getByText("Not reachable. Tap to reconnect").waitFor();
  await adb.click();
  await connection(page).waitFor({ state: "detached" });
  const { adb: live, pref } = await remoteState(page);
  assert.equal(live, true);
  assert.equal(pref, "auto", "one connection is no reason to turn Auto off");
});

test("Auto starts the Wi-Fi remote at once when ADB has dropped", async (t) => {
  const page = await openRemoteWithBothConnections(t, { savedDevices: [SAVED_ADB], remote2Saved: [LINKED_TV], adbConnected: true }, "adb");
  await page.evaluate(async () => (await import("/src/lib/remote2.svelte.ts")).remote2.setTarget({ kind: "adb" }));
  await dropAdb(page);
  await holdDial(page);
  await page.getByTestId("connection-pill").click();
  await page.locator('[data-option="auto"]').click();
  await page.locator('[data-testid="connection-pill"][data-connection="remote2"].live').waitFor();
  assert.equal(await page.locator('[data-option="auto"]').getAttribute("aria-pressed"), "true");
  assert.equal((await remoteState(page)).pref, "auto");
});

test("retrying the only Wi-Fi remote keeps Auto for when ADB is added", async (t) => {
  const page = await openWifiRemote(t, { savedDevices: [], remote2Saved: [TV_B], failRemote2Connect: true }, "r2:b");
  await page.getByTestId("connection-pill").click();
  await page.locator('[data-option="remote2"]').click();
  assert.equal((await remoteState(page)).pref, "auto");
});

test("focus moves to the unlocked control after connecting from Find remote", async (t) => {
  const page = await openWifiRemote(t, { remote2Saved: [LINKED_TV] });
  await page.getByRole("button", { name: "Find remote, needs ADB" }).click();
  await page.getByRole("dialog", { name: "Find remote needs ADB" }).getByRole("button", { name: "Connect over ADB" }).click();
  await page.waitForFunction(() => document.activeElement?.getAttribute("aria-label") === "Find remote");
});

test("Emergency recovery offers the ADB connection it needs", async (t) => {
  const page = await openWifiRemote(t, { remote2Saved: [LINKED_TV] });
  await page.evaluate(async () => (await import("/src/lib/router.svelte.ts")).router.navigate("more"));
  await page.locator(".ghost-btn", { hasText: "Emergency recovery" }).click();
  await page.getByRole("dialog", { name: "Emergency recovery needs ADB" }).getByRole("button", { name: "Connect over ADB" }).waitFor();
});

const SAVED_DEN = { ...SAVED_ADB, host: "192.168.1.70", name: "Den TV", hardwareId: "HW-DEN-1", deviceType: "google_tv" };
const dials = (page) =>
  page.evaluate(() => window.calls.filter((c) => c.command === "wireless_connect").map((c) => c.args.host));

async function openAdbRemote(t, options, videoDir) {
  const viewport = { width: 384, height: 812 };
  const page = await browser.newPage({
    viewport, isMobile: true, hasTouch: true,
    ...(videoDir ? { recordVideo: { dir: videoDir, size: viewport } } : {}),
  });
  t.after(() => page.close());
  await page.addInitScript(installBackend, { savedDevices: [SAVED_ADB], remote2Saved: [], adbConnected: true, ...options });
  await page.goto(origin);
  await page.evaluate(async () => {
    const { session } = await import("/src/lib/session.svelte.ts");
    const { remote2 } = await import("/src/lib/remote2.svelte.ts");
    const { router } = await import("/src/lib/router.svelte.ts");
    await remote2.load();
    await session.connect("192.168.1.42", 5555);
    remote2.setTarget({ kind: "adb" });
    router.reset("dashboard");
    router.navigate("remote");
  });
  return page;
}

test("Other tabs name their ADB TV while Remote is on an unlinked TV", async (t) => {
  const dir = process.env.RELEASE_PHONE_EVIDENCE === "1" ? "evidence/release-phone" : null;
  const page = await openAdbRemote(t, { remote2Saved: [LINKED_TV, TV_B], linkReason: "different-tv" }, dir);
  const note = page.getByRole("status").filter({ hasText: "Other tabs" });
  const choose = async (name) => {
    await page.getByTestId("remote-switcher-pill").click();
    const list = page.getByRole("dialog", { name: "Switch TV" });
    if (dir) await page.waitForTimeout(700);
    await list.getByRole("button", { name }).click();
  };
  const before = await dials(page);
  assert.equal(await note.count(), 0);
  await choose(/TV B/);
  await note.getByText("Bedroom Shield", { exact: true }).waitFor();
  assert.match(await page.getByTestId("remote-switcher-pill").innerText(), /TV B/);
  assert.deepEqual(await dials(page), before);
  if (dir) {
    await page.screenshot({ path: `${dir}/other-tabs.png` });
    await page.waitForTimeout(1600);
  }
  await choose(/Bedroom Shield/);
  await note.waitFor({ state: "detached" });
  assert.deepEqual(await dials(page), before);
  if (dir) {
    await page.waitForTimeout(900);
    const video = page.video();
    await page.close();
    await video.saveAs(`${dir}/other-tabs-simulated.webm`);
    await video.delete();
  }
});

test("Other tabs stay explicit when the TV names and addresses match without a verified link", async (t) => {
  const page = await openAdbRemote(t, { remote2Saved: [{ ...LINKED_TV, adbLink: null }] });
  await page.setViewportSize({ width: 320, height: 720 });
  await page.addStyleTag({ content: "html { text-size-adjust: 150% !important; }" });
  await page.evaluate(async () => (await import("/src/lib/remote2.svelte.ts")).remote2.activate("r2:shield"));
  const note = page.getByRole("status").filter({ hasText: "Other tabs" });
  await note.getByText("Bedroom Shield", { exact: true }).waitFor();
  assert.match(await note.innerText(), /192\.168\.1\.42/);
  assert.ok(await note.evaluate(el => el.scrollWidth <= el.clientWidth && el.getBoundingClientRect().right <= innerWidth));
  await page.evaluate(async () => (await import("/src/lib/session.svelte.ts")).session.disconnect());
  await note.waitFor({ state: "detached" });
});

test("the Connection list waits while another TV is being dialed", async (t) => {
  const page = await openAdbRemote(t, { savedDevices: [SAVED_ADB, SAVED_DEN], remote2Saved: [LINKED_TV] });
  await holdDial(page);
  await page.getByTestId("remote-switcher-pill").click();
  await page.getByRole("dialog", { name: "Switch TV" }).getByRole("button", { name: /Den TV/ }).click();
  await page.waitForFunction(() => window.finishDial);
  await page.getByTestId("connection-pill").click();
  await connection(page).getByText("Den TV").waitFor();
  const adb = page.locator('[data-option="adb"]');
  await adb.getByText("Connecting…").waitFor();
  assert.equal(await adb.isDisabled(), true);
  // Bedroom Shield's own remote isn't offered under Den TV's name.
  assert.equal(await page.locator('[data-option="remote2"]').isDisabled(), true);
  await page.locator('[data-option="remote2"]').getByText("Not set up").waitFor();
});

test("retrying a lost Wi-Fi remote keeps Auto when ADB is saved but not connected", async (t) => {
  const page = await openWifiRemote(t, { remote2Saved: [LINKED_TV], failRemote2Connect: true });
  await page.getByTestId("connection-pill").click();
  await page.locator('[data-option="remote2"]').click();
  assert.equal((await remoteState(page)).pref, "auto");
});

test("checking a connected ADB TV against the wrong remote leaves its connection alone", async (t) => {
  const page = await openAdbRemote(t, { remote2Saved: [TV_B], linkReason: "different-tv" });
  await page.evaluate(async () => (await import("/src/lib/remote2.svelte.ts")).remote2.activate("r2:b"));
  const before = await remoteState(page);
  const dialed = await dials(page);
  await page.getByTestId("connection-pill").click();
  await page.locator('[data-option="adb"]').click();
  await connection(page).getByRole("button", { name: /Bedroom Shield.*Connect/ }).click();
  await connection(page).getByText(/is a different TV from TV B/).waitFor();
  assert.deepEqual(await remoteState(page), before);
  assert.deepEqual(await dials(page), dialed);
});

test("a wrong ADB pick goes back to the TV that was connected", async (t) => {
  const page = await openAdbRemote(t, { savedDevices: [SAVED_ADB, SAVED_DEN], remote2Saved: [TV_B], linkReason: "different-tv" });
  await page.evaluate(async () => {
    const den = { ...window.adbDevice, serial: "192.168.1.70:5555", model: "Den", properties: { serial_number: "HW-DEN-1" } };
    const shield = window.adbDevice;
    const invoke = window.__TAURI_INTERNALS__.invoke;
    window.__TAURI_INTERNALS__.invoke = (command, args) => {
      if (command === "wireless_connect") window.adbDevice = args.host === "192.168.1.70" ? den : shield;
      return invoke(command, args);
    };
    await (await import("/src/lib/remote2.svelte.ts")).remote2.activate("r2:b");
  });
  await page.getByTestId("connection-pill").click();
  await page.locator('[data-option="adb"]').click();
  await connection(page).getByRole("button", { name: /Den TV.*Connect/ }).click();
  await connection(page).getByText(/Den TV at 192.168.1.70 is a different TV from TV B/).waitFor();
  await page.waitForFunction(async () => {
    const { session } = await import("/src/lib/session.svelte.ts");
    return session.isConnected && session.host === "192.168.1.42";
  });
});

test("a remote that isn't connected never calls the ADB TV a different one", async (t) => {
  // Its saved key may be out of date, so a mismatch proves nothing.
  const page = await openWifiRemote(t, { remote2Saved: [TV_B], linkReason: "different-tv", failRemote2Connect: true }, "r2:b");
  await page.getByTestId("connection-pill").click();
  await page.locator('[data-option="adb"]').click();
  await connection(page).getByRole("button", { name: /Bedroom Shield.*Connect/ }).click();
  await page.locator('[data-testid="connection-pill"][data-connection="adb"].live').waitFor();
});

test("opening a remote from Devices wins over an ADB dial still running there", async (t) => {
  const page = await openWifiRemote(t, { remote2Saved: [TV_B] }, "r2:b");
  await page.evaluate(async () => {
    const { remote2 } = await import("/src/lib/remote2.svelte.ts");
    const { router } = await import("/src/lib/router.svelte.ts");
    await remote2.deactivate(false);
    router.push("devices");
  });
  await holdDial(page);
  await page.getByRole("button", { name: /^(Connect|Reconnect)/ }).first().click();
  await page.waitForFunction(() => window.finishDial);
  await page.getByRole("button", { name: "Open", exact: true }).click();
  const before = await remoteState(page);
  assert.equal(before.screen, "remote");
  await finishDial(page);
  assert.deepEqual(await remoteState(page), before);
});

test("reopening the needs-ADB sheet finishes with the dial it left running", async (t) => {
  const page = await openWifiRemote(t, { remote2Saved: [LINKED_TV] });
  await holdDial(page);
  const gate = page.getByRole("dialog", { name: "Apps needs ADB" });
  await page.getByRole("button", { name: "Apps, needs ADB" }).click();
  await gate.getByRole("button", { name: "Connect over ADB" }).click();
  await page.waitForFunction(() => window.finishDial);
  await gate.getByRole("button", { name: "Not now" }).click();
  await page.getByRole("button", { name: "Apps, needs ADB" }).click();
  assert.equal(await gate.getByRole("button", { name: "Connect over ADB" }).isEnabled(), true);
  await finishDial(page);
  assert.equal((await remoteState(page)).screen, "apps");
});

test("opening the remote already in use from Devices also wins over a dial to another TV", async (t) => {
  const page = await openWifiRemote(t, { savedDevices: [SAVED_ADB, SAVED_DEN], remote2Saved: [LINKED_TV] });
  await page.evaluate(async () => (await import("/src/lib/router.svelte.ts")).router.push("devices"));
  await holdDial(page);
  await page.locator(".o-row, li, .other-row").filter({ hasText: "Den TV" }).getByRole("button", { name: /^(Connect|Reconnect)/ }).first().click();
  await page.waitForFunction(() => window.finishDial);
  await page.getByRole("button", { name: "Open", exact: true }).click();
  const before = await remoteState(page);
  assert.deepEqual(before.target, { kind: "remote2", id: "r2:shield" });
  await finishDial(page);
  assert.deepEqual(await remoteState(page), before);
});

test("a wrong ADB pick never stays connected when going back fails", async (t) => {
  const page = await openAdbRemote(t, { savedDevices: [SAVED_ADB, SAVED_DEN], remote2Saved: [TV_B], linkReason: "different-tv" });
  await page.evaluate(async () => {
    const den = { ...window.adbDevice, serial: "192.168.1.70:5555", model: "Den", properties: { serial_number: "HW-DEN-1" } };
    const invoke = window.__TAURI_INTERNALS__.invoke;
    window.__TAURI_INTERNALS__.invoke = async (command, args) => {
      if (command === "wireless_connect") {
        if (args.host !== "192.168.1.70") return { ok: false, message: "No route to host." };
        window.adbDevice = den;
      }
      return invoke(command, args);
    };
    await (await import("/src/lib/remote2.svelte.ts")).remote2.activate("r2:b");
  });
  await page.getByTestId("connection-pill").click();
  await page.locator('[data-option="adb"]').click();
  await connection(page).getByRole("button", { name: /Den TV.*Connect/ }).click();
  await connection(page).getByText(/is a different TV from TV B/).waitFor();
  await page.waitForTimeout(300);
  assert.equal((await remoteState(page)).adb, false);
  assert.equal(await page.evaluate(() => localStorage.getItem("atv.autoConnect.v1")), "1", "auto-connect stays as it was");
});
