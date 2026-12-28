// Connecting feedback and post-failure network hints on Remote and ADB ConnectionBanner (SIMULATED).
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
  window.phoneNetworkPayload = {
    state: options.networkState ?? "local",
    localSubnets: options.localSubnets ?? [],
  };
  window.connectResolvers = [];
  window.connectMode = options.connectMode ?? "pending";
  window.connectErrorCode = options.connectErrorCode ?? "TIMEOUT";
  window.connectErrorMessage =
    options.connectErrorMessage ?? "REMOTE2_TIMEOUT: The TV took too long to answer the remote.";
  window.adbDevice = options.adbDevice ?? null;

  window.remote2Saved = [
    {
      id: "r2:living",
      short: "4A91F2",
      name: "Living Room TV",
      lastHost: options.tvHost ?? "192.168.1.88",
      lastPort: 6466,
      model: "SHIELD Android TV",
      vendor: "NVIDIA",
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

  window.__TAURI_INTERNALS__ = {
    invoke: async (command, args = {}) => {
      switch (command) {
        case "phone_network":
          return { ...window.phoneNetworkPayload };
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
        case "wireless_status":
          return window.adbDevice
            ? { connected: true, serial: `${window.adbDevice.host}:5555`, host: window.adbDevice.host }
            : { connected: false };
        case "wireless_connect":
          return window.adbDevice
            ? { ok: true, host: window.adbDevice.host, message: "Connected." }
            : { ok: false, message: "Connection timed out." };
        case "list_devices":
          return window.adbDevice
            ? [
                {
                  id: 1,
                  serial: `${window.adbDevice.host}:5555`,
                  status: "device",
                  connection: "network",
                  model: "SHIELD Android TV",
                  product: "mdarcy",
                  device_type: "shield",
                  android_version: "11",
                  sdk_version: 30,
                  is_nvidia_shield: true,
                  properties: { serial_number: "HW-LIVING", friendly_name: window.adbDevice.name },
                },
              ]
            : [];
        case "device_profile":
          return {
            id: 1,
            serial: `${window.adbDevice.host}:5555`,
            status: "device",
            connection: "network",
            model: "SHIELD Android TV",
            product: "mdarcy",
            device_type: "shield",
            android_version: "11",
            sdk_version: 30,
            is_nvidia_shield: true,
            properties: { serial_number: "HW-LIVING", friendly_name: window.adbDevice.name },
            package_count: 10,
            tier: "FullySupported",
            profile_id: "nvidia-mdarcy-30",
          };
        case "remote2_take_launch_target":
          return null;
        case "remote2_list_saved":
          return window.remote2Saved;
        case "remote2_status":
          return { ...window.remote2Status };
        case "remote2_connect": {
          const finish = (ok) => {
            if (ok) {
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
            window.remote2Status = {
              tvId: args.tvId,
              generation: args.generation ?? 1,
              liveness: "lost",
              power: "unknown",
              volume: null,
              textField: null,
              currentApp: null,
              lastError: window.connectErrorMessage,
            };
            return {
              ok: false,
              code: window.connectErrorCode,
              message: window.connectErrorMessage,
              tv: window.remote2Saved[0],
            };
          };
          if (window.connectMode === "pending") {
            return new Promise((resolve) => {
              window.connectResolvers.push((ok) => resolve(finish(ok)));
            });
          }
          return finish(window.connectMode === "ok");
        }
        default:
          return null;
      }
    },
  };
}

async function openPage(t, options = {}) {
  const page = await browser.newPage({ viewport: { width: 384, height: 812 }, isMobile: true, hasTouch: true });
  t.after(() => page.close());
  const errors = [];
  page.on("pageerror", (error) => errors.push(error.message));
  t.after(() => assert.deepEqual(errors, [], "no page errors"));
  if (options.fakeClock) await page.clock.install();
  await page.addInitScript(installBackend, options);
  await page.goto(origin);
  return page;
}

test("isDifferentNetworkHost and networkHintForHost classify IPv4, IPv6, loopback, link-local, and states safely", async (t) => {
  const page = await openPage(t);
  const results = await page.evaluate(async () => {
    const { isDifferentNetworkHost, networkHintForHost } = await import("/src/lib/phoneNetwork.svelte.ts");
    return {
      sameV4: isDifferentNetworkHost("192.168.1.88", "local", ["192.168.1.0/24"]),
      diffV4: isDifferentNetworkHost("192.168.1.88", "local", ["10.42.0.0/16"]),
      multiMatch: isDifferentNetworkHost("192.168.1.88", "local", ["10.42.0.0/16", "192.168.0.0/16"]),
      v4MappedDiff: isDifferentNetworkHost("::ffff:192.168.1.88", "local", ["10.42.0.0/16"]),
      sameV6: isDifferentNetworkHost("[fd12::42]", "local", ["fd12:0:0:0:0:0:0:0/64"]),
      diffV6: isDifferentNetworkHost("[fd99::42]", "local", ["fd12:0:0:0:0:0:0:0/64"]),
      crossFamilyUnknown: isDifferentNetworkHost("192.168.1.88", "local", ["fd12::/64"]),
      loopbackIgnored: isDifferentNetworkHost("127.0.0.1", "local", ["10.42.0.0/16"]),
      linkLocalIgnored: isDifferentNetworkHost("[fe80::1%wlan0]", "local", ["fd12::/64"]),
      linkLocalV4Ignored: isDifferentNetworkHost("169.254.1.50", "local", ["192.168.1.0/24"]),
      linkLocalV4MappedIgnored: isDifferentNetworkHost("::ffff:169.254.1.50", "local", ["192.168.1.0/24"]),
      linkLocalSubnetIgnored: isDifferentNetworkHost("192.168.1.88", "local", ["169.254.0.0/16"]),
      hostnameIgnored: isDifferentNetworkHost("shield.local", "local", ["10.42.0.0/16"]),
      emptySubnetsUnknown: isDifferentNetworkHost("192.168.1.88", "local", []),
      otherStateUnknown: isDifferentNetworkHost("192.168.1.88", "other", ["10.42.0.0/16"]),
      offlineHint: networkHintForHost("192.168.1.88", "offline", []),
      cellularHint: networkHintForHost("192.168.1.88", "cellular_only", []),
      diffHint: networkHintForHost("192.168.1.88", "local", ["10.42.0.0/16"]),
      sameHint: networkHintForHost("192.168.1.88", "local", ["192.168.1.0/24"]),
    };
  });

  assert.equal(results.sameV4, false);
  assert.equal(results.diffV4, true);
  assert.equal(results.multiMatch, false);
  assert.equal(results.v4MappedDiff, true);
  assert.equal(results.sameV6, false);
  assert.equal(results.diffV6, true);
  assert.equal(results.crossFamilyUnknown, false);
  assert.equal(results.loopbackIgnored, false);
  assert.equal(results.linkLocalIgnored, false);
  assert.equal(results.linkLocalV4Ignored, false);
  assert.equal(results.linkLocalV4MappedIgnored, false);
  assert.equal(results.linkLocalSubnetIgnored, false);
  assert.equal(results.hostnameIgnored, false);
  assert.equal(results.emptySubnetsUnknown, false);
  assert.equal(results.otherStateUnknown, false);
  assert.equal(results.offlineHint?.kind, "offline");
  assert.equal(results.cellularHint?.kind, "cellular_only");
  assert.equal(results.diffHint?.kind, "different_network");
  assert.equal(results.sameHint, null);
});

test("Remote shows header connecting indicator during initial dial, keeps in-place banner on Retry, and clears on connect", async (t) => {
  const page = await openPage(t, {
    networkState: "local",
    localSubnets: ["192.168.1.0/24"],
    connectMode: "pending",
  });

  await page.evaluate(async () => {
    const { remote2 } = await import("/src/lib/remote2.svelte.ts");
    const { router } = await import("/src/lib/router.svelte.ts");
    await remote2.load();
    void remote2.activate("r2:living");
    router.reset("remote");
  });

  // Initial dial: header badge + pulsing pill dot, no lost banner yet.
  await page.locator('[data-testid="connection-pill"].connecting').waitFor();
  assert.equal(
    await page.locator('[data-testid="connection-pill"].connecting').getAttribute("aria-label"),
    "Connection: Wi-Fi remote, connecting",
  );
  assert.equal(await page.locator('[data-testid="remote-switcher-pill"] .s-dot.connecting').count(), 1);
  assert.equal(await page.locator('[data-testid="remote2-lost-banner"]').count(), 0);
  assert.equal(await page.locator('[data-testid="remote2-connecting-banner"]').count(), 0);

  // Timeout: friendly lost banner without raw REMOTE2_TIMEOUT prefix.
  await page.evaluate(() => window.connectResolvers.shift()(false));
  const lost = page.locator('[data-testid="remote2-lost-banner"]');
  await lost.waitFor();
  const lostText = await lost.innerText();
  assert.match(lostText, /Remote disconnected/);
  assert.match(lostText, /Check that it's on and on the same Wi-Fi/);
  assert.doesNotMatch(lostText, /REMOTE2_TIMEOUT/);
  assert.equal(await lost.locator("[data-network-hint]").count(), 0);

  // Tap Retry: banner transitions in-place to connecting (doesn't vanish).
  await lost.getByRole("button", { name: "Retry" }).click();
  const connectingBanner = page.locator('[data-testid="remote2-connecting-banner"]');
  await connectingBanner.waitFor();
  assert.match(await connectingBanner.innerText(), /Connecting to Living Room TV…/);
  assert.equal(await connectingBanner.getByRole("button", { name: "Retrying…" }).isDisabled(), true);
  assert.equal(await page.locator('[data-testid="connection-pill"].connecting').count(), 1);
  assert.equal(await page.locator('[data-testid="remote-switcher-pill"] .s-dot.connecting').count(), 1);

  // Retry succeeds: banner clears, dot turns live, badge switches to Remote.
  await page.evaluate(() => window.connectResolvers.shift()(true));
  await connectingBanner.waitFor({ state: "detached" });
  await page.locator('[data-testid="remote-switcher-pill"] .s-dot.live').waitFor();
  assert.equal(await page.locator('[data-testid="connection-pill"].connecting').count(), 0);
  assert.match(await page.locator('[data-testid="connection-pill"]').innerText(), /Wi-Fi/);
});

test("Remote lost banner shows different-network, mobile-data, and offline hints, but never on identity mismatch", async (t) => {
  const page = await openPage(t, {
    networkState: "local",
    localSubnets: ["10.42.0.0/16"],
    connectMode: "fail",
  });

  await page.evaluate(async () => {
    const { remote2 } = await import("/src/lib/remote2.svelte.ts");
    const { router } = await import("/src/lib/router.svelte.ts");
    await remote2.load();
    await remote2.activate("r2:living");
    router.reset("remote");
  });

  const lost = page.locator('[data-testid="remote2-lost-banner"]');
  await lost.waitFor();
  const diffHint = lost.locator('[data-network-hint="different_network"]');
  await diffHint.waitFor();
  assert.match(await diffHint.innerText(), /last address isn't on your phone's current network/);

  // Switch to offline: hint updates to offline.
  await page.evaluate(async () => {
    const { phoneNetwork } = await import("/src/lib/phoneNetwork.svelte.ts");
    phoneNetwork.report("offline");
  });
  await lost.locator('[data-network-hint="offline"]').waitFor();

  // Switch to cellular_only: hint updates to mobile data after settle.
  await page.evaluate(async () => {
    const { phoneNetwork } = await import("/src/lib/phoneNetwork.svelte.ts");
    phoneNetwork.report("cellular_only");
  });
  assert.equal(await lost.locator("[data-network-hint]").count(), 0, "the offline hint is gone at once");
  await lost.locator('[data-network-hint="cellular_only"][data-cellular-notice]').waitFor({ timeout: 4000 });

  // Identity changed error: we reached a TV, so no network hint should appear.
  await page.evaluate(async () => {
    const { phoneNetwork } = await import("/src/lib/phoneNetwork.svelte.ts");
    const { remote2 } = await import("/src/lib/remote2.svelte.ts");
    window.phoneNetworkPayload = { state: "local", localSubnets: ["10.42.0.0/16"] };
    phoneNetwork.report("local", ["10.42.0.0/16"]);
    window.connectErrorCode = "IDENTITY_CHANGED";
    window.connectErrorMessage = "REMOTE2_IDENTITY_CHANGED: A different TV answered at this address. Nothing was sent.";
    await remote2.activate("r2:living");
  });
  await lost.waitFor();
  assert.match(await lost.innerText(), /A different TV answered/);
  assert.doesNotMatch(await lost.innerText(), /REMOTE2_IDENTITY_CHANGED/);
  assert.equal(await lost.locator("[data-network-hint]").count(), 0);
});

test("Retry dials again after a permanent error instead of doing nothing", async (t) => {
  const page = await openPage(t, {
    connectMode: "fail",
    connectErrorCode: "IDENTITY_CHANGED",
    connectErrorMessage: "REMOTE2_IDENTITY_CHANGED: A different TV answered at this address. Nothing was sent.",
  });
  await page.evaluate(async () => {
    const { remote2 } = await import("/src/lib/remote2.svelte.ts");
    const { router } = await import("/src/lib/router.svelte.ts");
    await remote2.load();
    await remote2.activate("r2:living");
    router.reset("remote");
  });
  const lost = page.locator('[data-testid="remote2-lost-banner"]');
  await lost.waitFor();
  await page.evaluate(() => (window.connectMode = "pending"));
  await lost.getByRole("button", { name: "Retry" }).click();
  await page.locator('[data-testid="remote2-connecting-banner"]').waitFor();
  assert.equal(await page.evaluate(() => window.connectResolvers.length), 1);
});

test("Silent recovery shows only the header badge until it fails", async (t) => {
  const page = await openPage(t, { connectMode: "ok" });
  await page.evaluate(async () => {
    const { remote2 } = await import("/src/lib/remote2.svelte.ts");
    const { router } = await import("/src/lib/router.svelte.ts");
    await remote2.load();
    await remote2.activate("r2:living");
    router.reset("remote");
  });
  const badge = page.locator('[data-testid="connection-pill"].connecting');
  const connectingBanner = page.locator('[data-testid="remote2-connecting-banner"]');
  const lost = page.locator('[data-testid="remote2-lost-banner"]');
  await page.locator('[data-testid="remote-switcher-pill"] .s-dot.live').waitFor();

  await page.evaluate(async () => {
    const { remote2 } = await import("/src/lib/remote2.svelte.ts");
    window.connectMode = "pending";
    window.remote2Status = {
      ...window.remote2Status,
      liveness: "lost",
      lastError: "REMOTE2_LOST: The TV closed the connection.",
    };
    void remote2.refreshStatus();
  });
  await badge.waitFor();
  assert.equal(await connectingBanner.count(), 0);
  assert.equal(await lost.count(), 0);

  await page.evaluate(() => window.connectResolvers.shift()(false));
  await lost.waitFor();

  await page.evaluate(async () => {
    const { remote2 } = await import("/src/lib/remote2.svelte.ts");
    void remote2.resume();
  });
  await connectingBanner.waitFor();
});

test("ADB ConnectionBanner surfaces different-network and offline hints when lost", async (t) => {
  const page = await openPage(t, {
    networkState: "local",
    localSubnets: ["10.42.0.0/16"],
    adbDevice: { host: "192.168.1.42", name: "Living Room Shield" },
  });

  await page.evaluate(async () => {
    const { session } = await import("/src/lib/session.svelte.ts");
    const { router } = await import("/src/lib/router.svelte.ts");
    await session.connect("192.168.1.42", 5555);
    session.liveness = "lost";
    session.reconnectFailure = "Connection timed out: the TV didn't answer.";
    router.reset("dashboard");
  });

  const banner = page.locator(".conn-banner.lost");
  await banner.waitFor();
  await banner.locator('[data-network-hint="different_network"]').waitFor();

  await page.evaluate(async () => {
    const { phoneNetwork } = await import("/src/lib/phoneNetwork.svelte.ts");
    phoneNetwork.report("offline");
  });
  await banner.locator('[data-network-hint="offline"]').waitFor();

  await page.evaluate(async () => {
    const { phoneNetwork } = await import("/src/lib/phoneNetwork.svelte.ts");
    phoneNetwork.report("local", ["192.168.1.0/24"]);
  });
  assert.equal(await banner.locator("[data-network-hint]").count(), 0);
});

test("A hotspot started while the subnet hint shows clears it without a network callback", async (t) => {
  const page = await openPage(t, {
    networkState: "local",
    localSubnets: ["10.42.0.0/16"],
    connectMode: "fail",
    fakeClock: true,
  });
  await page.evaluate(async () => {
    const { remote2 } = await import("/src/lib/remote2.svelte.ts");
    const { router } = await import("/src/lib/router.svelte.ts");
    await remote2.load();
    await remote2.activate("r2:living");
    router.reset("remote");
  });
  const hint = page.locator('[data-testid="remote2-lost-banner"] [data-network-hint="different_network"]');
  await hint.waitFor();
  await page.evaluate(() => (window.phoneNetworkPayload = { state: "local", localSubnets: [] }));
  await page.clock.runFor(10_000);
  await hint.waitFor({ state: "detached" });
});

test("A linked ADB redial leaves Remote v2's Retry usable", async (t) => {
  const page = await openPage(t, {
    connectMode: "fail",
    connectErrorCode: "NOT_PAIRED",
    connectErrorMessage: "REMOTE2_NOT_PAIRED: The TV no longer knows this phone.",
    adbDevice: { host: "192.168.1.88", name: "Living Room Shield" },
  });
  await page.evaluate(async () => {
    const { session } = await import("/src/lib/session.svelte.ts");
    const { remote2 } = await import("/src/lib/remote2.svelte.ts");
    const { router } = await import("/src/lib/router.svelte.ts");
    window.remote2Saved[0].adbLink = { hardwareId: "HW-LIVING", verifiedAt: "2026-12-10T00:00:00Z" };
    await session.connect("192.168.1.88", 5555);
    session.liveness = "lost";
    await remote2.load();
    await remote2.activate("r2:living");
    router.reset("remote");
  });
  const lost = page.locator('[data-testid="remote2-lost-banner"]');
  await lost.waitFor();
  await page.evaluate(async () => {
    const { session } = await import("/src/lib/session.svelte.ts");
    session.liveness = "reconnecting";
  });
  await page.locator('[data-testid="connection-pill"].connecting').waitFor();
  assert.equal(await page.locator('[data-testid="remote2-connecting-banner"]').count(), 0);
  assert.equal(await lost.getByRole("button", { name: "Retry" }).isEnabled(), true);
});

test("Switching ADB TVs names the TV being dialed, not the one left behind", async (t) => {
  const page = await openPage(t, { adbDevice: { host: "192.168.1.42", name: "Living Room Shield" } });
  await page.evaluate(async () => {
    const { session } = await import("/src/lib/session.svelte.ts");
    const { router } = await import("/src/lib/router.svelte.ts");
    await session.connect("192.168.1.42", 5555);
    router.reset("remote");
    const invoke = window.__TAURI_INTERNALS__.invoke;
    window.__TAURI_INTERNALS__.invoke = (command, args) =>
      command === "wireless_connect"
        ? new Promise((resolve) => (window.failSwitch = () => resolve({ ok: false, message: "Connection timed out." })))
        : invoke(command, args);
    void session.connectSaved({
      host: "192.168.1.60",
      connectPort: 5555,
      name: "Bedroom TV",
      hardwareId: "HW-BEDROOM",
      lastUsed: "2026-12-10T00:00:00Z",
    });
  });
  const pill = page.locator('[data-testid="remote-switcher-pill"]');
  await page.locator('[data-testid="connection-pill"].connecting').waitFor();
  assert.match(await pill.innerText(), /Bedroom TV/);
  await page.evaluate(() => window.failSwitch());
  await pill.getByText("Living Room Shield").waitFor();
});

test("An unverifiable TV answered over ADB, so no network hint shows", async (t) => {
  const page = await openPage(t, {
    networkState: "local",
    localSubnets: ["10.42.0.0/16"],
    adbDevice: { host: "192.168.1.42", name: "Living Room Shield" },
  });
  await page.evaluate(async () => {
    const { session } = await import("/src/lib/session.svelte.ts");
    const { router } = await import("/src/lib/router.svelte.ts");
    await session.connect("192.168.1.42", 5555);
    session.liveness = "lost";
    session.reconnectFailure = "Connection timed out: the TV didn't answer.";
    router.reset("dashboard");
  });
  const banner = page.locator(".conn-banner.lost");
  await banner.locator('[data-network-hint="different_network"]').waitFor();
  await page.evaluate(async () => {
    const { session } = await import("/src/lib/session.svelte.ts");
    session.reconnectFailure = "Couldn't verify the saved TV's identity. Scan for TVs or enter its address to connect as a new TV.";
  });
  await banner.getByText("Couldn't verify the saved TV's identity").waitFor();
  assert.equal(await banner.locator("[data-network-hint]").count(), 0);
});
