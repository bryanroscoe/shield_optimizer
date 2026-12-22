// Remote v2 UX fixes: header alignment & sizing, post-ADB Remote entry,
// ADB-mode prompt, two-way Connection mode sheet, separate Apps section,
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
        case "package_states":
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

test("header alignment, Mode pill, and sizing stay inside 384x812 and 412x915 viewports", async (t) => {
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
    await page.locator('[data-testid="connection-mode-pill"]').waitFor();
    const layout = await page.evaluate((width) => {
      const topline = document.querySelector(".topline");
      const title = topline.querySelector("h3");
      const findBtn = topline.querySelector('button[aria-label="Find remote"]');
      const titleRect = title.getBoundingClientRect();
      const findRect = findBtn.getBoundingClientRect();
      const modeRect = document.querySelector('[data-testid="connection-mode-pill"]').getBoundingClientRect();
      const appsRect = document.querySelector('[data-shortcuts]').getBoundingClientRect();
      return {
        overflow: document.documentElement.scrollWidth > window.innerWidth,
        alignedCenterDelta: Math.abs(
          titleRect.top + titleRect.height / 2 - (findRect.top + findRect.height / 2),
        ),
        modeFits: modeRect.x >= 0 && modeRect.x + modeRect.width <= width + 1,
        appsFits: appsRect.x >= 0 && appsRect.x + appsRect.width <= width + 1,
      };
    }, vp.width);
    assert.equal(layout.overflow, false, `${vp.width}x${vp.height} horizontal overflow`);
    assert.ok(layout.alignedCenterDelta < 4, `Find remote centered with title (${layout.alignedCenterDelta}px)`);
    assert.equal(layout.modeFits, true, "Mode pill fits viewport");
    assert.equal(layout.appsFits, true, "Apps section fits viewport");
    assert.match(await page.locator('[data-testid="connection-mode-pill"]').innerText(), /Mode:/);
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
  await page.locator('[data-testid="connection-mode-pill"]').waitFor();
  assert.equal(await page.locator('[data-testid="remote2-lost-banner"]').count(), 0, "no stale REMOTE2_LOST banner");
  assert.match(await page.locator('[data-testid="connection-mode-pill"]').innerText(), /ADB/);
});

test("ADB mode prompt offers Switch to Remote (linked) or Set up Remote (unlinked) and dismisses", async (t) => {
  // 1) Linked TV: shows Switch to Remote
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
  const prompt = page1.locator('[data-testid="mode-switch-prompt"]');
  await prompt.waitFor();
  await prompt.getByRole("button", { name: "Switch to Remote" }).click();
  await page1.waitForFunction(
    () => document.querySelector('[data-testid="connection-mode-pill"]')?.textContent?.includes("Remote"),
  );
  await page1.close();

  // 2) Unlinked TV: shows Set up Remote -> opens RemoteSetup pre-targeted to TV IP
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
  const prompt2 = page2.locator('[data-testid="mode-switch-prompt"]');
  await prompt2.waitFor();
  await prompt2.getByRole("button", { name: "Set up Remote" }).click();
  await page2.getByRole("heading", { name: "Enter TV pairing code" }).waitFor();
  await page2.getByText(/192\.168\.1\.42/).waitFor();
  await page2.close();
});

test("Connection mode sheet switches Remote <-> ADB <-> Auto and Remote-only footer connects saved ADB TV", async (t) => {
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
    await remote2.load();
    await remote2.activate("r2:shield");
    router.reset("remote");
  });

  // Start in Remote-only mode -> no BottomTabs, Switch to ADB mode footer visible.
  assert.equal(await page.locator('nav[aria-label="Main"]').count(), 0);
  await page.locator('[data-testid="remote-adb-switch"]').getByRole("button", { name: "Switch to ADB mode" }).click();

  // Connects saved ADB TV in 1 tap and reveals BottomTabs.
  await page.locator('nav[aria-label="Main"]').waitFor();

  // Open Connection mode sheet and switch to ADB mode, then back to Remote mode, then Auto.
  await page.locator('[data-testid="connection-mode-pill"]').click();
  const sheet = page.getByRole("dialog", { name: "Connection mode" });
  await sheet.waitFor();
  await sheet.getByRole("button", { name: "Use ADB mode" }).click();
  await page.waitForFunction(
    () => document.querySelector('[data-testid="connection-mode-pill"]')?.textContent?.includes("ADB"),
  );

  await page.locator('[data-testid="connection-mode-pill"]').click();
  await page.getByRole("dialog", { name: "Connection mode" }).getByRole("button", { name: "Use Remote mode" }).click();
  await page.waitForFunction(
    () => document.querySelector('[data-testid="connection-mode-pill"]')?.textContent?.includes("Remote"),
  );

  await page.locator('[data-testid="connection-mode-pill"]').click();
  await page.getByRole("dialog", { name: "Connection mode" }).getByRole("button", { name: /Auto \(Recommended\)/ }).click();
  assert.equal(
    await page.evaluate(() => localStorage.getItem("atv.remoteTransportPref.v1")),
    "auto",
  );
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
  await appsSection.getByText("0 / 3").waitFor();
  await appsSection.getByRole("button", { name: "Open app" }).click();

  const sheet = page.getByRole("dialog", { name: "Apps on this TV" });
  await sheet.getByText("Common TV apps").waitFor();
  await sheet.getByRole("button", { name: "Pin YouTube" }).click();
  await sheet.getByRole("button", { name: "Pin Plex" }).click();
  await sheet.getByLabel("Package ID").fill("com.example.stream");
  await sheet.locator(".custom-pkg-box").getByRole("button", { name: "Pin", exact: true }).click();
  await sheet.getByText("3 of 3 pinned").waitFor();
  assert.equal(await sheet.getByRole("button", { name: "Pin Netflix" }).isDisabled(), true);
  await sheet.getByRole("button", { name: "Done" }).click();

  await appsSection.getByText("3 / 3").waitFor();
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
  await page.locator('[data-testid="connection-mode-pill"].remote-live').waitFor();
  const adbPresses = () => page.evaluate(() => window.calls.filter((c) => c.command === "send_key").length);

  await page.getByRole("button", { name: "Mute" }).click();
  await page.getByText("The TV dropped that press.").waitFor();
  assert.equal(await adbPresses(), 0, "a press that may have landed is never replayed");

  await page.evaluate(() => (window.delivered = "not-sent"));
  await page.getByRole("button", { name: "Mute" }).click();
  await page.waitForFunction(() => window.calls.some((c) => c.command === "send_key"));
  assert.equal(await adbPresses(), 1);
});
