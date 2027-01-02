import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { chromium } from "playwright";
import { startViteServer } from "./helpers/vite-harness.mjs";

let server;
let browser;
let origin;
before(async () => {
  // Use the shared harness rather than a bespoke server: it is the only place
  // that turns off the `strictPort: true` pinned in vite.config.ts for
  // `tauri android dev`. Without that override a port collision is fatal
  // instead of something Vite steps around (GitHub #113).
  ({ server, origin } = await startViteServer());
  browser = await chromium.launch({ headless: true });
});
after(async () => {
  await browser?.close();
  await server?.close();
});

async function createPage(t, options = {}) {
  const viewport = { width: 384, height: 812 };
  const page = await browser.newPage({
    viewport,
    ...(options.videoDir ? { recordVideo: { dir: options.videoDir, size: viewport } } : {}),
  });
  t.after(() => page.close());
  await page.addInitScript((options) => {
    localStorage.removeItem("atv.savedDevices.v1");
    localStorage.removeItem("atv.autoConnect.v1");
    if (options.savedDevices) {
      localStorage.setItem("atv.savedDevices.v1", JSON.stringify(options.savedDevices));
    }
    if (options.autoConnect === false) localStorage.setItem("atv.autoConnect.v1", "0");
    window.calls = [];
    window.handlers = {};
    window.pendingConnects = [];
    window.pendingProfiles = [];
    window.connectMode = options.connectMode ?? "success";
    window.profileMode = options.profileMode ?? "matching";
    window.device = (host) => ({
      id: 1, serial: `${host}:5555`, name: host, model: "Shield",
      status: "device", connection: "network", device_type: "shield",
      properties: options.initialHardwareId ? { serial_number: options.initialHardwareId } : null,
    });
    window.activeHost = options.activeHost ?? "";
    window.__TAURI_INTERNALS__ = { invoke: async (command, args) => {
      window.calls.push({ command, args });
      if (window.handlers[command]) return window.handlers[command](args);
      switch (command) {
        case "get_entitlement": return "pro";
        case "list_devices": {
          if (window.profileMode === "deferred") {
            return new Promise((resolve) => window.pendingProfiles.push({
              host: window.activeHost,
              resolve,
            }));
          }
          if (!window.activeHost || window.profileMode === "missing") return [];
          const host = window.profileMode === "wrong" ? "wrong-host" : window.activeHost;
          return [window.device(host)];
        }
        case "wireless_status": return { connected: window.activeHost !== "" };
        case "wireless_connect": {
          if (window.connectMode === "deferred") {
            return new Promise((resolve, reject) => window.pendingConnects.push({
              args,
              resolve: (result) => {
                if (result.ok) window.activeHost = args.host;
                resolve(result);
              },
              reject,
            }));
          }
          if (window.connectMode === "false") {
            return args.recovery
              ? { ok: false, approval: "required", message: "Unauthorized ADB connection." }
              : { ok: false, approval: "requested", message: "Authorization was not accepted." };
          }
          if (window.connectMode === "reject") throw new Error("Connection request rejected");
          window.activeHost = args.host;
          return { ok: true };
        }
        case "wireless_disconnect": window.activeHost = ""; return { ok: true };
        case "wireless_cancel_connect": return;
        case "wireless_discover": return { devices: [], warnings: [] };
        case "remote_warm": return { transport: "channel", message: "" };
        case "health_report": return { ram: { free_mb: 512 }, storage: {}, display: {}, top_memory: [] };
        case "app_list_for_device": return [];
        case "safety_info": return { kind: "unknown", reason: "No protection or caution rule matched this package." };
        case "prepare_optimize": return { mode: "optimize", items: ["one", "two"].map((name) => ({
          entry: { package: `com.example.${name}`, name, default_optimize: true, risk: "safe", method: "disable" },
          action: { kind: "disable" },
        })) };
        default: return { ok: true, transport: "channel", message: "done" };
      }
    } };
    if (options.events) {
      // Just enough of Tauri's event plugin for App.svelte's `listen` calls, plus
      // `emitTauriEvent` to deliver a backend event to them.
      const callbacks = new Map();
      let nextId = 0;
      window.eventListeners = [];
      window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener: () => {} };
      window.__TAURI_INTERNALS__.transformCallback = (callback) => {
        callbacks.set(++nextId, callback);
        return nextId;
      };
      window.handlers["plugin:event|listen"] = ({ event, handler }) => {
        window.eventListeners.push({ event, handler, id: ++nextId });
        return nextId;
      };
      window.emitTauriEvent = (event, payload) => {
        for (const listener of window.eventListeners) {
          if (listener.event === event) callbacks.get(listener.handler)?.({ event, id: listener.id, payload });
        }
      };
    }
  }, options);
  await page.goto(origin);
  await page.evaluate(async () => {
    const { session } = await import("/src/lib/session.svelte.ts");
    const { router } = await import("/src/lib/router.svelte.ts");
    const savedDevices = await import("/src/lib/savedDevices.ts");
    window.session = session;
    window.router = router;
    window.savedDevices = savedDevices;
    session.entitlement = "pro";
  });
  return page;
}

// `hardware` makes each fixture TV report a verified hardware id (otherwise
// the fixtures report none, and sameness is never inferred from the address).
async function open(t, screen = "remote", { hardware = false } = {}) {
  const page = await createPage(t, { activeHost: "A" });
  await page.evaluate(async ({ screen, hardware }) => {
    if (hardware) {
      window.hardware = { A: "HW-A", B: "HW-B" };
      const plain = window.device;
      window.device = (host) => ({ ...plain(host), properties: { serial_number: window.hardware[host] } });
    }
    await session.connect("A", 5555);
    router.reset("dashboard");
    router.navigate(screen);
  }, { screen, hardware });
  return page;
}

// A silent redial of the current TV (what a liveness blip triggers), held
// until `window.finishRedial()` so a test can act mid-reconnect.
async function startRedial(page) {
  await page.evaluate(() => {
    window.handlers.wireless_connect = (args) =>
      new Promise((resolve) => {
        window.finishRedial = (ok = true) => {
          if (ok) window.activeHost = args.host;
          resolve(ok ? { ok: true } : { ok: false, message: "No route to host" });
        };
      });
    window.redial = window.session.recoverOrMarkLost();
  });
  await page.waitForFunction(() => !!window.finishRedial);
}

const savedA = {
  host: "A",
  connectPort: 5555,
  name: "Living Room",
  deviceType: "shield",
  lastUsed: "2026-09-05T12:00:00.000Z",
};
const savedB = {
  host: "B",
  connectPort: 5555,
  name: "Bedroom",
  deviceType: "google_tv",
  lastUsed: "2026-09-04T12:00:00.000Z",
};

async function connectManually(page, host) {
  await page.getByRole("button", { name: "Enter IP address manually" }).click();
  await page.getByRole("textbox", { name: "TV IP address" }).fill(host);
  await page.getByRole("button", { name: "Connect (no code)" }).click();
  await page.getByRole("button", { name: "Open dashboard" }).waitFor();
}

test("surrounding whitespace in a manual IP keeps the authenticated TV selected", async (t) => {
  const page = await createPage(t);
  await page.evaluate(() => {
    window.handlers.wireless_connect = ({ host }) => {
      window.activeHost = host.trim();
      return { ok: true, message: "Connected." };
    };
  });
  const result = await page.evaluate(async () => {
    const result = await window.session.connect(" 192.0.2.10 ", 5555);
    return {
      ok: result.ok,
      live: window.session.isConnected,
      host: window.session.host,
      serial: window.session.connectedDevice?.serial,
      invokedHost: window.calls.find(c => c.command === "wireless_connect").args.host,
      savedHost: window.savedDevices.listSavedDevices()[0]?.host,
    };
  });
  assert.deepEqual(result, {
    ok: true, live: true, host: "192.0.2.10", serial: "192.0.2.10:5555",
    invokedHost: "192.0.2.10", savedHost: "192.0.2.10",
  });
});

test("a tidied manual IP connects and selects the TV under the host the backend used", async (t) => {
  const page = await createPage(t);
  await page.evaluate(() => {
    // The backend connects to 192.0.2.10 and lists the TV under it.
    window.handlers.wireless_connect = () => {
      window.activeHost = "192.0.2.10";
      return { ok: true, message: "Connected.", host: "192.0.2.10" };
    };
  });
  const result = await page.evaluate(async () => {
    const result = await window.session.connect("192.0.2.10.", 5555);
    return {
      ok: result.ok,
      live: window.session.isConnected,
      host: window.session.host,
      serial: window.session.connectedDevice?.serial,
      savedHost: window.savedDevices.listSavedDevices()[0]?.host,
    };
  });
  assert.deepEqual(result, {
    ok: true, live: true, host: "192.0.2.10", serial: "192.0.2.10:5555", savedHost: "192.0.2.10",
  });
});

test("hardware Back and direct navigation keep Optimize cancellable", async (t) => {
  const page = await open(t, "optimize");
  await page.evaluate(() => {
    window.handlers.disable_package = () => new Promise((resolve) => { window.release = resolve; });
    window.backEvents = 0;
    window.addEventListener("popstate", () => window.backEvents++);
  });
  await page.getByRole("button", { name: "Optional apps", exact: true }).click();
  await page.getByRole("group", { name: "Choice for one" })
    .getByRole("button", { name: "Disable", exact: true }).click();
  await page.getByRole("group", { name: "Choice for two" })
    .getByRole("button", { name: "Disable", exact: true }).click();
  await page.getByRole("button", { name: "Apply optimization", exact: false }).click();
  await page.getByRole("button", { name: "Apply", exact: true }).click();
  await page.waitForFunction(() => !!window.release);
  await page.evaluate(() => history.back());
  await page.waitForFunction(() => window.backEvents > 0);
  await page.evaluate(() => window.router.navigate("devices"));
  assert.equal(await page.evaluate(() => window.router.current), "optimize");
  await page.getByRole("button", { name: "Cancel", exact: true }).click();
  await page.evaluate(() => window.release({ ok: true }));
  await page.waitForFunction(() => !window.session.applyInProgress);
  assert.equal(await page.evaluate(() => window.calls.filter((c) => c.command === "disable_package").length), 1);
  assert.equal(await page.evaluate(() => window.calls.some((c) => c.command === "apply_performance_settings")), false);
});

test("Tweaks is a bottom tab and Optimize is a pushed screen; Back unwinds both to Home", async (t) => {
  const page = await open(t, "dashboard");
  const labels = await page.locator(".bottom-tabs .tab-label").allInnerTexts();
  assert.deepEqual(labels, ["Home", "Apps", "Remote", "Tweaks", "More"]);

  await page.locator(".bottom-tabs .tab-btn", { hasText: "Tweaks" }).click();
  assert.deepEqual(await page.evaluate(() => [...window.router.stack]), ["dashboard", "tweaks"]);
  await page.locator(".bottom-tabs .tab-btn.active", { hasText: "Tweaks" }).waitFor();
  await page.evaluate(() => history.back());
  await page.waitForFunction(() => window.router.current === "dashboard");

  await page.evaluate(() => window.router.navigate("optimize"));
  assert.deepEqual(await page.evaluate(() => [...window.router.stack]), ["dashboard", "optimize"]);
  await page.getByRole("heading", { name: "Optimize" }).waitFor();
  assert.equal(await page.locator(".bottom-tabs").count(), 0);
  await page.evaluate(() => history.back());
  await page.waitForFunction(() => window.router.current === "dashboard");
  assert.deepEqual(await page.evaluate(() => [...window.router.stack]), ["dashboard"]);
});

test("Back closes an open Dashboard dialog instead of leaving the app", async (t) => {
  const page = await open(t, "dashboard");
  await page.evaluate(() => { window.backEvents = 0; window.addEventListener("popstate", () => window.backEvents++); });
  await page.locator(".action-btn", { hasText: "Reboot" }).click();
  const dialog = page.getByRole("dialog", { name: "Reboot the TV?" });
  await dialog.waitFor();
  // At the root, the open dialog alone is what gives Back somewhere to go.
  await page.evaluate(() => history.back());
  await dialog.waitFor({ state: "detached" });
  assert.deepEqual(await page.evaluate(() => [...window.router.stack]), ["dashboard"]);
  assert.equal(await page.evaluate(() => window.calls.some((c) => c.command === "reboot_device")), false);
});

async function backModals(page) {
  await page.evaluate(async () => {
    const { modal } = await import("/src/lib/modal.ts");
    window.openModals = [];
    window.refuseClose = false;
    window.openTestModal = (name) => {
      const node = document.createElement("div");
      node.style.cssText = "position:fixed;inset:0";
      node.innerHTML = `<div role="dialog" aria-label="${name}"><button>${name}</button></div>`;
      document.body.append(node);
      const action = modal(node, { onClose() {
        if (window.refuseClose) return;
        action.destroy();
        node.remove();
        window.openModals = window.openModals.filter((n) => n !== name);
      } });
      window.openModals.push(name);
    };
  });
}
const pressBack = async (page) => {
  const before = await page.evaluate(() => window.backEvents);
  await page.evaluate(() => history.back());
  await page.waitForFunction((n) => window.backEvents > n, before);
  // Let the close settle and the spare history entry come back.
  await page.evaluate(() => new Promise((resolve) => setTimeout(resolve, 50)));
};

test("Back closes stacked modals top first, then pops the screen underneath", async (t) => {
  const page = await open(t, "more");
  await page.evaluate(() => { window.backEvents = 0; window.addEventListener("popstate", () => window.backEvents++); });
  await backModals(page);
  await page.evaluate(() => { openTestModal("Sheet"); openTestModal("Confirm"); });
  await pressBack(page);
  assert.deepEqual(await page.evaluate(() => window.openModals), ["Sheet"]);
  assert.deepEqual(await page.evaluate(() => [...window.router.stack]), ["dashboard", "more"]);
  await pressBack(page);
  assert.deepEqual(await page.evaluate(() => window.openModals), []);
  assert.deepEqual(await page.evaluate(() => [...window.router.stack]), ["dashboard", "more"]);
  await pressBack(page);
  assert.deepEqual(await page.evaluate(() => [...window.router.stack]), ["dashboard"]);
});

test("Back cannot dismiss a modal mid-apply or one that refuses to close", async (t) => {
  const page = await open(t, "more");
  await page.evaluate(() => { window.backEvents = 0; window.addEventListener("popstate", () => window.backEvents++); });
  await backModals(page);
  await page.evaluate(() => { openTestModal("Applying"); window.session.applyInProgress = true; });
  await pressBack(page);
  assert.deepEqual(await page.evaluate(() => window.openModals), ["Applying"]);
  assert.deepEqual(await page.evaluate(() => [...window.router.stack]), ["dashboard", "more"]);

  // A modal whose own close refuses (as it would refuse Escape) stays up too.
  await page.evaluate(() => { window.session.applyInProgress = false; window.refuseClose = true; });
  await pressBack(page);
  assert.deepEqual(await page.evaluate(() => window.openModals), ["Applying"]);
  assert.deepEqual(await page.evaluate(() => [...window.router.stack]), ["dashboard", "more"]);

  await page.evaluate(() => { window.refuseClose = false; });
  await pressBack(page);
  assert.deepEqual(await page.evaluate(() => window.openModals), []);
  assert.deepEqual(await page.evaluate(() => [...window.router.stack]), ["dashboard", "more"]);
});

test("remote queue is discarded after navigation and a TV switch", async (t) => {
  const page = await open(t);
  await page.evaluate(() => {
    window.handlers.send_key = () => new Promise((resolve) => { window.release = resolve; });
  });
  await page.getByRole("button", { name: "Volume up", exact: true }).click();
  await page.getByRole("button", { name: "Volume down", exact: true }).click();
  await page.evaluate(async () => {
    window.router.navigate("dashboard");
    await window.session.connect("B", 5555);
    window.release({ ok: true, transport: "channel" });
  });
  await page.evaluate(() => new Promise((resolve) => setTimeout(resolve, 30)));
  const calls = await page.evaluate(() => window.calls.filter((c) => c.command === "send_key"));
  assert.deepEqual(calls.map((c) => c.args.serial), ["A:5555"]);
});

test("Send Text and Settings stay bound to the TV they were opened on", async (t) => {
  const page = await open(t);
  // Send Text opened on A closes when the session moves to B; nothing reaches B.
  await page.getByRole("button", { name: "Keyboard input", exact: true }).click();
  await page.getByRole("textbox", { name: "Text to send" }).fill("secret");
  await page.evaluate(() => window.session.connect("B", 5555));
  await page.getByRole("dialog", { name: "Send text to TV" }).waitFor({ state: "detached" });
  await page.getByText("The TV connection changed, so Send text was closed.").waitFor();
  assert.equal(await page.evaluate(() => window.calls.some((c) => c.command === "send_text")), false);

  // A Settings press queued behind a slow key on A is dropped after the switch.
  await page.evaluate(async () => {
    await window.session.connect("A", 5555);
    window.handlers.send_key = () => new Promise((resolve) => { window.release = resolve; });
  });
  await page.getByRole("button", { name: "Volume up", exact: true }).click();
  await page.getByRole("button", { name: "Settings", exact: true }).click();
  await page.evaluate(async () => {
    await window.session.connect("B", 5555);
    window.release({ ok: true, transport: "channel" });
  });
  await page.evaluate(() => new Promise((resolve) => setTimeout(resolve, 30)));
  assert.equal(await page.evaluate(() => window.calls.some((c) => c.command === "open_settings")), false);

  // Lost link: neither opens anything.
  await page.evaluate(() => { window.session.liveness = "lost"; });
  await page.getByRole("button", { name: "Keyboard input", exact: true }).click();
  await page.getByRole("button", { name: "Settings", exact: true }).click();
  assert.equal(await page.getByRole("dialog", { name: "Send text to TV" }).count(), 0);
  assert.equal(await page.evaluate(() => window.calls.some((c) => c.command === "open_settings")), false);
});

test("Send Text survives a silent reconnect to the same verified TV, but never sends over a dead link", async (t) => {
  const page = await open(t, "remote", { hardware: true });
  await page.getByRole("button", { name: "Keyboard input", exact: true }).click();
  const dialog = page.getByRole("dialog", { name: "Send text to TV" });
  const box = page.getByRole("textbox", { name: "Text to send" });
  await box.fill("a long wifi passphrase");
  const before = await page.evaluate(() => ({ generation: window.session.generation, epoch: window.session.deviceEpoch }));

  // Mid-reconnect: the dialog and the text stay, and Send refuses honestly.
  await startRedial(page);
  assert.equal(await page.evaluate(() => window.session.isConnected), false);
  await dialog.getByRole("button", { name: "Send text", exact: true }).click();
  await page.getByText(/isn't responding\. Nothing was sent; your text is kept/).waitFor();
  assert.equal(await page.evaluate(() => window.calls.some((c) => c.command === "send_text")), false);
  assert.equal(await box.inputValue(), "a long wifi passphrase");

  // Back on the same TV (same hardware id): still open, still typed, and it sends.
  await page.evaluate(async () => { window.finishRedial(true); await window.redial; });
  const after = await page.evaluate(() => ({ generation: window.session.generation, epoch: window.session.deviceEpoch, live: window.session.isConnected }));
  assert.notEqual(after.generation, before.generation, "the redial is a new connection");
  assert.deepEqual({ epoch: after.epoch, live: after.live }, { epoch: before.epoch, live: true }, "but the same TV");
  assert.equal(await dialog.count(), 1);
  assert.equal(await box.inputValue(), "a long wifi passphrase");
  await dialog.getByRole("button", { name: "Send text", exact: true }).click();
  await dialog.waitFor({ state: "detached" });
  const sent = await page.evaluate(() => window.calls.filter((c) => c.command === "send_text").map((c) => [c.args.serial, c.args.text]));
  assert.deepEqual(sent, [["A:5555", "a long wifi passphrase"]]);
});

test("Send Text closes when a reconnect reaches a different or unverifiable TV", async (t) => {
  // A different hardware id answering at the same address.
  const page = await open(t, "remote", { hardware: true });
  await page.getByRole("button", { name: "Keyboard input", exact: true }).click();
  await page.getByRole("textbox", { name: "Text to send" }).fill("secret");
  await startRedial(page);
  await page.evaluate(async () => { window.hardware.A = "HW-OTHER"; window.finishRedial(true); await window.redial; });
  await page.getByRole("dialog", { name: "Send text to TV" }).waitFor({ state: "detached" });
  await page.getByText("The TV connection changed, so Send text was closed.").waitFor();
  assert.equal(await page.evaluate(() => window.session.isConnected), false);
  assert.match(await page.evaluate(() => window.session.reconnectFailure), /different TV answered/);
  await page.locator(".nav-row").getByRole("button", { name: /home/i }).click();
  assert.equal(await page.evaluate(() => window.calls.some((c) => c.command === "send_key")), false);

  // A TV that reports no hardware id: the address alone proves nothing.
  const idless = await open(t, "remote");
  await idless.getByRole("button", { name: "Keyboard input", exact: true }).click();
  await idless.getByRole("textbox", { name: "Text to send" }).fill("secret");
  await startRedial(idless);
  await idless.evaluate(async () => { window.finishRedial(true); await window.redial; });
  await idless.getByRole("dialog", { name: "Send text to TV" }).waitFor({ state: "detached" });
  for (const p of [page, idless]) {
    assert.equal(await p.evaluate(() => window.calls.some((c) => c.command === "send_text")), false);
  }
});

test("a saved TV is not auto-opened if a different hardware ID answers", async (t) => {
  const page = await createPage(t, {
    initialHardwareId: "replacement",
    savedDevices: [{ ...savedA, hardwareId: "original" }],
  });
  await page.getByText(/A different TV answered at this address/).waitFor();
  assert.equal(await page.getByText(/Allow debugging\?/).count(), 0);
  assert.equal(await page.getByText(/isn't reachable right now/).count(), 0);
  assert.equal(await page.evaluate(() => window.router.current), "onboarding");
  assert.equal(await page.evaluate(() => window.session.isConnected), false);
  const calls = await page.evaluate(() => window.calls);
  const connect = calls.find((call) => call.command === "wireless_connect");
  assert.equal(connect.args.expectedHardwareId, "original");
  assert.equal(calls.find((call) => call.command === "wireless_cancel_connect").args.canceledRequestId, connect.args.requestId);
  assert.deepEqual(await page.evaluate(() => JSON.parse(localStorage.getItem("atv.savedDevices.v1")).map((row) => row.hardwareId)), ["original"]);
});

test("network return retries an unverified TV but waits for choice after a confirmed swap", async (t) => {
  const page = await open(t, "remote", { hardware: true });
  const disposition = await page.evaluate(async () => {
    window.handlers.wireless_connect = () => ({
      ok: false, identity_mismatch: "unverified", message: "Couldn't verify the saved TV's identity.",
    });
    await window.session.recoverOrMarkLost();
    const before = window.session.isConnected;
    delete window.handlers.wireless_connect;
    await window.session.onNetworkChange("changed");
    const recovered = window.session.isConnected;
    window.handlers.wireless_connect = () => ({
      ok: false, identity_mismatch: "changed", message: "A different TV answered at this address.",
    });
    await window.session.recoverOrMarkLost();
    const calls = window.calls.filter((call) => call.command === "wireless_connect").length;
    await window.session.onNetworkChange("changed");
    return { before, recovered, stayedOffline: !window.session.isConnected,
      retried: window.calls.filter((call) => call.command === "wireless_connect").length !== calls };
  });
  assert.deepEqual(disposition, { before: false, recovered: true, stayedOffline: true, retried: false });
});

test("the mobile Remote Tab control sends the Android Tab action", async (t) => {
  const page = await open(t, "remote");
  await page.setViewportSize({ width: 275, height: 610 });
  const keyboardRow = page.locator(".keyboard-controls");
  assert.equal(await keyboardRow.evaluate((row) => row.scrollWidth <= row.clientWidth &&
    [...row.querySelectorAll("button")].every((button) => button.getBoundingClientRect().width >= 44)), true);
  await page.getByRole("button", { name: "Tab key" }).click();
  await page.waitForFunction(() => window.calls.some((call) => call.command === "send_key" && call.args.key === "tab"));
});

test("ordinary remote taps cannot accumulate an unlimited backlog", async (t) => {
  const page = await open(t);
  await page.evaluate(() => {
    window.handlers.send_key = async () => {
      if (!window.release) await new Promise((resolve) => { window.release = resolve; });
      return { ok: true, transport: "channel" };
    };
  });
  await page.getByRole("button", { name: "Volume up", exact: true }).click();
  await page.getByRole("button", { name: "Volume down", exact: true }).evaluate((button) => {
    for (let i = 0; i < 30; i++) button.click();
  });
  await page.evaluate(() => window.release());
  await page.waitForFunction(() => window.calls.filter((c) => c.command === "send_key").length === 8);
  assert.equal(await page.evaluate(() => window.calls.filter((c) => c.command === "send_key").length), 8);
});

test("failed health refresh preserves the last report and exposes the error", async (t) => {
  const page = await open(t);
  const state = await page.evaluate(async () => {
    await window.session.loadHealth();
    window.handlers.health_report = () => { throw new Error("Health report timed out"); };
    await window.session.loadHealth(true);
    return { free: window.session.health.ram.free_mb, error: window.session.healthError };
  });
  assert.equal(state.free, 512);
  assert.match(state.error, /timed out/);
});

test("one failed recovery stays lost until an explicit retry", async (t) => {
  const page = await open(t);
  const result = await page.evaluate(async () => {
    window.calls = [];
    window.handlers.wireless_status = () => ({ connected: false });
    window.handlers.wireless_connect = () => ({ ok: false });
    await window.session.checkLiveness();
    await window.session.checkLiveness();
    await window.session.recoverOrMarkLost();
    const automatic = window.calls.filter((c) => c.command === "wireless_connect").length;
    const lost = window.session.liveness;
    delete window.handlers.wireless_connect;
    await window.session.reconnect();
    return { automatic, lost, retried: window.session.isConnected };
  });
  assert.deepEqual(result, { automatic: 1, lost: "lost", retried: true });
});

async function openWithNetworkEvents(t) {
  const page = await createPage(t, { activeHost: "A", events: true });
  await page.evaluate(async () => {
    await window.session.connect("A", 5555);
    window.router.reset("dashboard");
  });
  await page.waitForFunction(() => window.eventListeners.some((l) => l.event === "network-changed"));
  await page.evaluate(() => {
    window.calls = [];
    // The phone moved networks: the old socket is dead, a fresh connect works.
    window.handlers.wireless_status = () => ({ connected: false });
  });
  return page;
}

test("a phone network change probes the TV within seconds, not on the heartbeat", async (t) => {
  const page = await openWithNetworkEvents(t);
  const started = Date.now();
  await page.evaluate(() => window.emitTauriEvent("network-changed", { reason: "changed" }));
  await page.waitForFunction(
    () => window.session.liveness === "live" && window.calls.some((c) => c.command === "wireless_connect"),
    null,
    { timeout: 5_000 },
  );
  const elapsed = Date.now() - started;
  const commands = await page.evaluate(() => window.calls.map((c) => c.command));
  assert.equal(commands.filter((c) => c === "wireless_status").length, 1);
  assert.equal(commands.filter((c) => c === "wireless_connect").length, 1, "the one silent redial");
  assert.equal(await page.evaluate(() => window.calls.find(c => c.command === "wireless_connect").args.recovery), true, "automatic redial is labeled as recovery for auth diagnostics");
  assert.ok(elapsed >= 900, `waited for the network to settle (${elapsed} ms)`);
});

test("a network that comes back redials a lost session once, with no tap on Retry", async (t) => {
  const page = await openWithNetworkEvents(t);
  // The Wi-Fi went away: the probe fails and the one silent redial finds no route.
  await page.evaluate(async () => {
    window.handlers.wireless_connect = () => ({ ok: false, message: "Network is unreachable: no route." });
    await window.session.checkLiveness();
  });
  assert.equal(await page.evaluate(() => window.session.liveness), "lost");
  await page.evaluate(() => {
    window.calls = [];
    delete window.handlers.wireless_connect;
    window.emitTauriEvent("network-changed", { reason: "changed" });
  });
  await page.waitForFunction(() => window.session.liveness === "live", null, { timeout: 5_000 });
  const commands = await page.evaluate(() => window.calls.map((c) => c.command));
  assert.equal(commands.filter((c) => c === "wireless_connect").length, 1);
  assert.equal(commands.filter((c) => c === "wireless_status").length, 0, "a lost session is not probed first");
});

test("a lost session spends no redial on a network loss or on the heartbeat", async (t) => {
  const page = await openWithNetworkEvents(t);
  const connects = await page.evaluate(async () => {
    window.handlers.wireless_connect = () => ({ ok: false, message: "Network is unreachable: no route." });
    await window.session.checkLiveness();
    window.calls = [];
    await window.session.onNetworkChange("lost");
    await window.session.checkLiveness();
    const afterLoss = window.calls.filter((c) => c.command === "wireless_connect").length;
    // A returning network that still can't reach the TV leaves the banner up.
    await window.session.onNetworkChange("addresses");
    const afterReturn = window.calls.filter((c) => c.command === "wireless_connect").length;
    await window.session.checkLiveness();
    return { afterLoss, afterReturn, final: window.calls.filter((c) => c.command === "wireless_connect").length, liveness: window.session.liveness };
  });
  assert.deepEqual(connects, { afterLoss: 0, afterReturn: 1, final: 1, liveness: "lost" });
});

test("a network change after an explicit disconnect dials nothing", async (t) => {
  const page = await openWithNetworkEvents(t);
  await page.evaluate(async () => {
    await window.session.disconnect();
    window.calls = [];
    await window.session.onNetworkChange("changed");
  });
  assert.deepEqual(await page.evaluate(() => window.calls.map((c) => c.command)), []);
});

test("a network change while the app is hidden leaves the probe to the resume check", async (t) => {
  const page = await openWithNetworkEvents(t);
  await page.evaluate(() => {
    Object.defineProperty(document, "visibilityState", { configurable: true, get: () => "hidden" });
    window.emitTauriEvent("network-changed", { reason: "changed" });
  });
  await page.evaluate(() => new Promise((resolve) => setTimeout(resolve, 1_500)));
  const probes = await page.evaluate(() =>
    window.calls.filter((c) => c.command === "wireless_status" || c.command === "wireless_connect").length,
  );
  assert.equal(probes, 0);
  assert.equal(await page.evaluate(() => window.session.liveness), "live");
});

test("a silent recovery onto a different device does not inherit the old saved row or its name (#154 follow-up)", async (t) => {
  const page = await createPage(t, {
    savedDevices: [{ ...savedA, fingerprint: { model: "Shield TV Pro", manufacturer: "NVIDIA" } }],
    activeHost: "A",
  });
  await page.evaluate(async () => {
    await window.session.connect("A", 5555);
    window.router.reset("dashboard");
  });
  const result = await page.evaluate(async () => {
    window.calls = [];
    window.handlers.wireless_status = () => ({ connected: false });
    window.handlers.wireless_connect = () => ({ ok: true });
    // A different, id-less TV now answers at the same address: same serial
    // string (adb has no hardware id for it either), but a disagreeing
    // model/manufacturer and its own reported name.
    window.handlers.list_devices = () => [{
      id: 2,
      serial: "A:5555",
      name: "Reported device",
      model: "Chromecast with Google TV",
      status: "device",
      connection: "network",
      device_type: "google_tv",
      properties: {
        friendly_name: null,
        brand: "google",
        model: "Chromecast with Google TV",
        device_codename: "",
        manufacturer: "Google",
        android_release: "",
        sdk_level: "",
        build_id: "",
        board_platform: "",
      },
    }];
    // The cheap probe finds the TV unreachable and triggers one silent
    // recovery attempt -- the path under test.
    await window.session.checkLiveness();
    const rows = window.savedDevices.listSavedDevices();
    return {
      liveness: window.session.liveness,
      identityNote: window.session.identityNote,
      deviceLabel: window.session.deviceLabel,
      rowCount: rows.length,
      oldRowIntact: rows.some(
        (r) => r.name === "Living Room" && r.fingerprint?.model === "Shield TV Pro",
      ),
    };
  });
  assert.equal(result.liveness, "live");
  assert.match(result.identityNote, /different device/i);
  assert.notEqual(result.deviceLabel, "Living Room");
  assert.equal(result.rowCount, 2);
  assert.equal(result.oldRowIntact, true);
});

test("a silent recovery's different-device note shows immediately on whatever screen is already open, and clears itself (#154 follow-up)", async (t) => {
  // The user never leaves Remote, so no screen's onMount ever runs again --
  // only a global, reactive consumer can show this.
  const page = await open(t, "remote");
  // Give the already-connected row A a fingerprint to disagree with. Seeded
  // directly in storage since this TV connected before the test installed a
  // custom list_devices handler.
  await page.evaluate(() => {
    const rows = JSON.parse(localStorage.getItem("atv.savedDevices.v1"));
    for (const row of rows) {
      if (row.host === "A") row.fingerprint = { model: "Shield TV Pro", manufacturer: "NVIDIA" };
    }
    localStorage.setItem("atv.savedDevices.v1", JSON.stringify(rows));
  });
  await page.evaluate(() => {
    window.handlers.wireless_status = () => ({ connected: false });
    window.handlers.wireless_connect = () => ({ ok: true });
    window.handlers.list_devices = () => [{
      id: 2,
      serial: "A:5555",
      name: "Reported device",
      model: "Chromecast with Google TV",
      status: "device",
      connection: "network",
      device_type: "google_tv",
      properties: {
        friendly_name: null,
        brand: "google",
        model: "Chromecast with Google TV",
        device_codename: "",
        manufacturer: "Google",
        android_release: "",
        sdk_level: "",
        build_id: "",
        board_platform: "",
      },
    }];
    void window.session.checkLiveness();
  });
  await page.waitForFunction(() => !!document.querySelector(".toast"));
  assert.equal(await page.evaluate(() => window.router.current), "remote");
  const toastText = await page.evaluate(() => document.querySelector(".toast")?.textContent ?? "");
  assert.match(toastText, /different device/i);
  await page.waitForFunction(() => window.session.identityNote === "", { timeout: 6000 });
  assert.equal(await page.evaluate(() => !!document.querySelector(".toast")), false);
});

test("the Devices screen hands its different-device note on to Dashboard instead of losing it on navigate (#154 follow-up)", async (t) => {
  const page = await createPage(t, {
    savedDevices: [
      { ...savedA, hardwareId: "shield-a" },
      { ...savedB, fingerprint: { model: "Shield TV Pro", manufacturer: "NVIDIA" } },
    ],
    activeHost: "A",
  });
  await page.evaluate(() => {
    // A reports its saved hardware id, so it never shows up in "Other TVs"
    // once connected. Connecting to the saved Bedroom row (B) instead lands
    // on a different, id-less TV that disagrees with its stored fingerprint.
    window.handlers.list_devices = () => {
      if (window.activeHost === "A") {
        return [{
          ...window.device("A"),
          properties: { friendly_name: null, serial_number: "shield-a" },
        }];
      }
      if (window.activeHost !== "B") return [window.device(window.activeHost)];
      return [{
        id: 3,
        serial: "B:5555",
        name: "Reported device",
        model: "Chromecast with Google TV",
        status: "device",
        connection: "network",
        device_type: "google_tv",
        properties: {
          friendly_name: null,
          brand: "google",
          model: "Chromecast with Google TV",
          device_codename: "",
          manufacturer: "Google",
          android_release: "",
          sdk_level: "",
          build_id: "",
          board_platform: "",
        },
      }];
    };
  });
  await page.evaluate(async () => {
    await window.session.connect("A", 5555);
    window.router.reset("dashboard");
    window.router.navigate("devices");
  });
  await page.getByRole("button", { name: "Connect", exact: true }).click();
  await page.waitForFunction(() => window.router.current === "dashboard");
  // The global identity-note banner (App.svelte) is what must still be
  // showing here -- it survived the navigate that unmounted Devices and its
  // own local toast.
  const toastText = await page.evaluate(() => document.querySelector(".toast")?.textContent ?? "");
  assert.match(toastText, /different device/i);
  // It clears itself on its own timeout rather than lingering forever.
  await page.waitForFunction(() => window.session.identityNote === "", { timeout: 6000 });
});

test("canceled connect cannot update the session when its old reply arrives", async (t) => {
  const page = await open(t);
  const result = await page.evaluate(async () => {
    window.handlers.wireless_connect = () => new Promise((resolve) => { window.releaseConnect = resolve; });
    let attempt = 0;
    const old = window.session.connect("B", 5555, (generation) => { attempt = generation; });
    await window.session.cancelConnect(attempt);
    window.releaseConnect({ ok: true });
    const canceled = await old;
    window.handlers.wireless_connect = () => ({ ok: false });
    await window.session.connect("C", 5555);
    return { canceled: canceled.ok, serial: window.session.serial, host: window.session.host,
      canceledNative: window.calls.some((c) => c.command === "wireless_cancel_connect") };
  });
  assert.deepEqual(result, { canceled: false, serial: "A:5555", host: "A", canceledNative: true });
});

test("Dashboard Reboot confirmed after a TV switch sends nothing, and a lost link disables it", async (t) => {
  const page = await open(t, "dashboard");
  const reboot = page.locator(".action-btn", { hasText: "Reboot" });
  await reboot.click();
  await page.evaluate(() => window.session.connect("B", 5555));
  await page.getByRole("button", { name: "Reboot", exact: true }).click();
  await page.getByText("The TV connection changed. Nothing was sent.").waitFor();
  assert.equal(await page.evaluate(() => window.calls.some((c) => c.command === "reboot_device")), false);

  // A reply that lands after the session moved on is still reported, naming
  // the TV it was sent to (B), and does not disconnect the new TV (A).
  await page.evaluate(() => {
    window.handlers.reboot_device = () => new Promise((resolve) => { window.releaseReboot = resolve; });
  });
  await reboot.click();
  await page.getByRole("button", { name: "Reboot", exact: true }).click();
  await page.waitForFunction(() => !!window.releaseReboot);
  const label = await page.evaluate(() => window.session.deviceLabel);
  await page.evaluate(async () => {
    await window.session.connect("A", 5555);
    window.releaseReboot({ ok: true, message: "" });
  });
  await page.getByText(`${label}: Reboot command sent.`, { exact: true }).waitFor();
  assert.equal(await page.getByText("Reboot command sent.", { exact: true }).count(), 0, "not worded as the current TV's");
  assert.deepEqual(await page.evaluate(() => [...window.router.stack]), ["dashboard"]);
  assert.equal(await page.evaluate(() => window.session.serial), "A:5555");

  await page.evaluate(() => { window.session.liveness = "lost"; });
  assert.equal(await reboot.isDisabled(), true);
});

test("Dashboard Reboot confirmed across a reconnect to the same TV asks to confirm again", async (t) => {
  const page = await open(t, "dashboard", { hardware: true });
  await page.locator(".action-btn", { hasText: "Reboot" }).click();
  await startRedial(page);
  await page.evaluate(async () => { window.finishRedial(true); await window.redial; });
  await page.getByRole("button", { name: "Reboot", exact: true }).click();
  await page.getByText("The TV reconnected, so the reboot wasn't sent. Confirm Reboot again.").waitFor();
  assert.equal(await page.evaluate(() => window.calls.some((c) => c.command === "reboot_device")), false);
});

test("a reboot whose TV drops the socket still reports success and disconnects that TV", async (t) => {
  const page = await open(t, "dashboard", { hardware: true });
  await page.evaluate(() => {
    window.handlers.reboot_device = () => new Promise((resolve) => { window.releaseReboot = resolve; });
  });
  await page.locator(".action-btn", { hasText: "Reboot" }).click();
  await page.getByRole("button", { name: "Reboot", exact: true }).click();
  await page.waitForFunction(() => !!window.releaseReboot);
  // The TV goes down: the session starts a silent redial (a new generation)
  // that fails, before the reboot reply arrives.
  await startRedial(page);
  await page.evaluate(async () => { window.finishRedial(false); await window.redial; });
  assert.equal(await page.evaluate(() => window.session.liveness), "lost");
  // The toast is on Dashboard, which the disconnect then leaves, so record it.
  await page.evaluate(() => {
    window.seenText = [];
    new MutationObserver(() => window.seenText.push(document.body.innerText)).observe(document.body, {
      childList: true, subtree: true, characterData: true,
    });
    window.releaseReboot({ ok: true, message: "" });
  });
  await page.waitForFunction(() => window.router.current === "onboarding");
  assert.ok(
    await page.evaluate(() => window.seenText.some((text) => text.includes("Reboot command sent."))),
    "the result was shown for the TV it was sent to",
  );
  assert.equal(await page.evaluate(() => window.calls.some((c) => c.command === "wireless_disconnect")), true);
});

test("stale reboot completion cannot disconnect a newer session", async (t) => {
  const page = await open(t);
  const result = await page.evaluate(async () => {
    const target = { serial: window.session.serial, epoch: window.session.deviceEpoch };
    await window.session.connect("B", 5555);
    window.calls = [];
    const finished = await window.session.finishReboot(target);
    return { finished, serial: window.session.serial,
      disconnected: window.calls.some((c) => c.command === "wireless_disconnect") };
  });
  assert.deepEqual(result, { finished: false, serial: "B:5555", disconnected: false });
});

test("cold single saved TV waits for its profile, then opens a clean dashboard stack", async (t) => {
  const page = await createPage(t, { savedDevices: [savedA], profileMode: "deferred" });
  await page.waitForFunction(() => window.pendingProfiles.length === 1);
  await page.evaluate(() => {
    const reset = window.router.reset.bind(window.router);
    window.dashboardResets = 0;
    window.router.reset = (screen) => {
      if (screen === "dashboard") window.dashboardResets += 1;
      reset(screen);
    };
  });
  assert.deepEqual(await page.evaluate(() => ({
    stack: [...window.router.stack],
    serial: window.session.serial,
    host: window.session.host,
    connected: window.session.isConnected,
    connects: window.calls.filter((c) => c.command === "wireless_connect").length,
    profiles: window.calls.filter((c) => c.command === "list_devices").length,
  })), {
    stack: ["onboarding"], serial: "", host: "", connected: false, connects: 1, profiles: 1,
  });

  await page.evaluate(() => window.pendingProfiles[0].resolve([window.device("A")]));
  await page.waitForFunction(() => window.router.current === "dashboard");
  assert.deepEqual(await page.evaluate(() => ({
    stack: [...window.router.stack],
    serial: window.session.serial,
    host: window.session.host,
    resets: window.dashboardResets,
    canceled: window.calls.filter((c) => c.command === "wireless_cancel_connect").length,
  })), { stack: ["dashboard"], serial: "A:5555", host: "A", resets: 1, canceled: 0 });
});

test("cold multi-TV launch waits for a choice and opens the chosen TV", async (t) => {
  const page = await createPage(t, { savedDevices: [savedA, savedB] });
  await page.getByRole("heading", { name: "Which TV?" }).waitFor();
  await page.evaluate(() => new Promise((resolve) => setTimeout(resolve, 30)));
  assert.equal(
    await page.evaluate(() => window.calls.filter((c) => c.command === "wireless_connect").length),
    0,
  );

  await page.getByRole("button", { name: /Bedroom/ }).click();
  await page.waitForFunction(() => window.router.current === "dashboard");
  assert.deepEqual(await page.evaluate(() => ({
    stack: [...window.router.stack],
    serial: window.session.serial,
    host: window.session.host,
    targets: window.calls
      .filter((c) => c.command === "wireless_connect")
      .map((c) => c.args.host),
    canceled: window.calls.filter((c) => c.command === "wireless_cancel_connect").length,
  })), { stack: ["dashboard"], serial: "B:5555", host: "B", targets: ["B"], canceled: 0 });
});

for (const [name, options] of [
  ["missing profile", { profileMode: "missing" }],
  ["wrong profile", { profileMode: "wrong" }],
  ["rejected request", { connectMode: "reject" }],
]) {
  test(`cold saved TV ${name} stays on onboarding`, async (t) => {
    const page = await createPage(t, { savedDevices: [savedA], ...options });
    await page.getByRole("heading", { name: "Couldn't reconnect" }).waitFor();
    assert.deepEqual(await page.evaluate(() => ({
      stack: [...window.router.stack],
      connected: window.session.isConnected,
      connects: window.calls.filter((c) => c.command === "wireless_connect").length,
      canceled: window.calls.filter((c) => c.command === "wireless_cancel_connect").length,
    })), { stack: ["onboarding"], connected: false, connects: 1, canceled: 0 });
  });
}

test("authorization failure stays honest and a deliberate retry can open Dashboard", async (t) => {
  const tv = { ...savedA, hardwareId: "HW-A", mac: "00:04:4b:8c:21:5e" };
  const page = await createPage(t, { savedDevices: [tv], initialHardwareId: "HW-A", connectMode: "false" });
  await page.getByRole("heading", { name: "Couldn't reconnect" }).waitFor();
  await page.getByText(/Tap the saved TV to request access/).waitFor();
  assert.equal(await page.getByText(/Always allow|isn't reachable right now/).count(), 0);
  assert.equal(await page.locator(".error-notice").getAttribute("data-code"), "device_unauthorized");
  assert.equal(await page.evaluate(() => window.calls.find(c => c.command === "wireless_connect").args.recovery), true);

  // A tap can show the prompt, but a rejected request must never start another
  // one through discovery or Wake-on-LAN, even for a TV with a saved MAC.
  await page.evaluate(() => { window.calls = []; });
  await page.getByRole("button", { name: /Living Room/ }).click();
  await page.getByText(/Always allow/).waitFor();
  assert.equal(await page.getByText(/Always allow/).count(), 1);
  assert.equal(await page.getByText(/isn't reachable right now/).count(), 0);
  assert.deepEqual(await page.evaluate(() => [...window.router.stack]), ["onboarding"]);
  assert.deepEqual(await page.evaluate(() => window.calls
    .filter(c => ["wireless_connect", "wireless_discover", "wake_device"].includes(c.command))
    .map(c => [c.command, c.args?.recovery ?? false, c.args?.expectedHardwareId])),
    [["wireless_connect", false, "HW-A"]]);

  await page.evaluate(() => { window.connectMode = "success"; });
  await page.getByRole("button", { name: /Living Room/ }).click();
  await page.waitForFunction(() => window.router.current === "dashboard");
  assert.deepEqual(await page.evaluate(() => ({
    stack: [...window.router.stack],
    connects: window.calls.filter((c) => c.command === "wireless_connect").length,
  })), { stack: ["dashboard"], connects: 2 });
});

test("an automatic recovery needing approval offers a manual Retry", async (t) => {
  const videoDir = process.env.RELEASE_PHONE_EVIDENCE === "1" ? "evidence/release-phone" : undefined;
  const page = await createPage(t, {
    videoDir, initialHardwareId: "HW-A",
    savedDevices: [{ ...savedA, host: "192.0.2.10", hardwareId: "HW-A" }],
  });
  await page.waitForFunction(() => window.session.isConnected && window.router.current === "dashboard");
  if (videoDir) await page.waitForTimeout(900);
  await page.evaluate(async () => {
    window.calls = [];
    window.activeHost = "";
    window.handlers.wireless_connect = () => ({
      ok: false, approval: "required", message: "Unauthorized ADB connection.",
    });
    await session.recoverOrMarkLost();
    delete window.handlers.wireless_connect;
  });
  const banner = page.locator(".conn-banner.lost");
  await banner.getByText(/Tap Retry to request access/).waitFor();
  if (videoDir) {
    await page.waitForTimeout(1200);
    await page.screenshot({ path: `${videoDir}/adb-recovery-simulated.png` });
    await page.waitForTimeout(800);
  }
  await banner.getByRole("button", { name: "Retry" }).click();
  await page.waitForFunction(() => window.session.isConnected);
  assert.deepEqual(await page.evaluate(() => window.calls
    .filter(c => c.command === "wireless_connect")
    .map(c => [c.args.recovery ?? false, c.args.expectedHardwareId])),
    [[true, "HW-A"], [false, "HW-A"]]);
  if (videoDir) {
    await page.waitForTimeout(1300);
    const video = page.video();
    await page.close();
    await video.saveAs(`${videoDir}/adb-recovery-simulated.webm`);
    await video.delete();
  }
});

test("a connect that never reached the TV doesn't send the user to look for an approval prompt", async (t) => {
  const page = await createPage(t);
  await page.evaluate(() => {
    window.handlers.wireless_connect = () => ({
      ok: false,
      message: "Connection refused: nothing at that address accepts ADB connections on this port. Check the port, and that Network debugging is enabled on the TV.",
    });
  });
  await page.getByRole("button", { name: "Enter IP address manually" }).click();
  await page.getByRole("textbox", { name: "TV IP address" }).fill("A");
  await page.getByRole("button", { name: "Connect (no code)" }).click();
  await page.getByRole("heading", { name: "Couldn't connect" }).waitFor();
  assert.equal(await page.locator(".error-notice").getAttribute("data-code"), "connection_refused");
  assert.equal(await page.getByText(/Allow debugging/).count(), 0);

  for (const message of [
    "Connection timed out: nothing answered at that address. Check the TV's IP address.",
    "Network is unreachable: this phone has no route to that address.",
  ]) {
    await page.evaluate((message) => { window.handlers.wireless_connect = () => ({ ok: false, message }); }, message);
    await page.getByRole("button", { name: "Try again" }).click();
    await page.locator(".error-notice", { hasText: /took too long|Couldn't reach/ }).waitFor();
    assert.equal(await page.getByText(/Allow debugging/).count(), 0, message);
  }

  // A TV that was reached but never approved still gets the prompt guidance.
  await page.evaluate(() => {
    window.handlers.wireless_connect = () => ({
      ok: false,
      message: "The TV didn't approve debugging in time. Try again, then choose Allow on the TV within 30 seconds (and select Always allow when offered).",
    });
  });
  await page.getByRole("button", { name: "Try again" }).click();
  await page.getByText(/look at the TV for/).waitFor();

  await page.evaluate(() => {
    window.handlers.wireless_connect = () => ({
      ok: false,
      message: "The TV connection timed out during setup. If the TV shows an Allow debugging prompt, approve it, then retry. If no prompt appears, restart the TV before trying again.",
    });
  });
  await page.getByRole("button", { name: "Try again" }).click();
  await page.locator(".en-msg", { hasText: "If no prompt appears" }).waitFor();
  assert.equal(await page.locator(".error-notice").getAttribute("data-code"), "timeout");
  assert.equal(await page.locator(".callout").count(), 0);
});

test("explicit disconnect suppresses automatic saved-TV redial", async (t) => {
  const page = await open(t);
  await page.evaluate(async () => {
    await window.session.disconnect();
    window.calls = [];
    window.router.reset("onboarding");
  });
  await page.getByRole("heading", { name: "Which TV?" }).waitFor();
  await page.evaluate(() => new Promise((resolve) => setTimeout(resolve, 30)));
  assert.deepEqual(await page.evaluate(() => ({
    stack: [...window.router.stack],
    connects: window.calls.filter((c) => c.command === "wireless_connect").length,
  })), { stack: ["onboarding"], connects: 0 });
});

test("first-time connection keeps the connected interstitial", async (t) => {
  const page = await createPage(t);
  await connectManually(page, "C");
  assert.deepEqual(await page.evaluate(() => ({
    stack: [...window.router.stack],
    serial: window.session.serial,
  })), { stack: ["onboarding"], serial: "C:5555" });
});

test("add-TV connection keeps the connected interstitial", async (t) => {
  const page = await createPage(t);
  await page.evaluate(() => window.router.reset("addtv"));
  await connectManually(page, "B");
  assert.deepEqual(await page.evaluate(() => ({
    stack: [...window.router.stack],
    serial: window.session.serial,
  })), { stack: ["addtv"], serial: "B:5555" });
});

test("saved TV success opens its dashboard once without canceling the connection", async (t) => {
  const page = await open(t);
  await page.evaluate(() => {
    window.calls = [];
    window.handlers.wireless_connect = () => new Promise((resolve) => { window.releaseConnect = resolve; });
    const reset = window.router.reset.bind(window.router);
    window.dashboardResets = 0;
    window.router.reset = (screen) => {
      if (screen === "dashboard") window.dashboardResets += 1;
      reset(screen);
    };
    window.router.reset("onboarding");
  });
  await page.waitForFunction(() => !!window.releaseConnect);
  await page.evaluate(() => window.releaseConnect({ ok: true }));
  await page.waitForFunction(() => window.router.current === "dashboard");
  assert.deepEqual(await page.evaluate(() => ({
    resets: window.dashboardResets,
    serial: window.session.serial,
    host: window.session.host,
    canceled: window.calls.filter((c) => c.command === "wireless_cancel_connect").length,
  })), { resets: 1, serial: "A:5555", host: "A", canceled: 0 });
});

test("leaving onboarding cancels a saved TV connection that is still pending", async (t) => {
  const page = await open(t);
  await page.evaluate(() => {
    window.calls = [];
    window.handlers.wireless_connect = () => new Promise((resolve) => { window.releaseConnect = resolve; });
    window.router.reset("onboarding");
  });
  await page.waitForFunction(() => !!window.releaseConnect);
  await page.evaluate(() => window.router.reset("dashboard"));
  await page.waitForFunction(() => window.calls.some((c) => c.command === "wireless_cancel_connect"));
  await page.evaluate(() => window.releaseConnect({ ok: true }));
  await page.evaluate(() => new Promise((resolve) => setTimeout(resolve, 30)));
  assert.equal(await page.evaluate(() => window.router.current), "dashboard");
  assert.equal(
    await page.evaluate(() => window.calls.filter((c) => c.command === "wireless_cancel_connect").length),
    1,
  );
});

test("cancel and retry of the same saved TV ignores the first completion", async (t) => {
  const page = await open(t);
  await page.evaluate(() => {
    window.pendingConnects = [];
    window.handlers.wireless_connect = () => new Promise((resolve) => window.pendingConnects.push(resolve));
    window.router.reset("onboarding");
  });
  await page.waitForFunction(() => window.pendingConnects.length === 1);
  await page.getByRole("button", { name: "Cancel", exact: true }).click();
  await page.locator("button.device").first().click();
  await page.waitForFunction(() => window.pendingConnects.length === 2);
  await page.evaluate(() => window.pendingConnects[0]({ ok: true }));
  await page.evaluate(() => new Promise((resolve) => setTimeout(resolve, 30)));
  assert.equal(await page.evaluate(() => window.router.current), "onboarding");
  assert.equal(await page.getByRole("button", { name: "Cancel", exact: true }).count(), 1);
  await page.evaluate(() => window.pendingConnects[1]({ ok: true }));
  await page.waitForFunction(() => window.router.current === "dashboard");
  assert.deepEqual(await page.evaluate(() => ({
    serial: window.session.serial,
    host: window.session.host,
    canceled: window.calls.filter((c) => c.command === "wireless_cancel_connect").length,
  })), { serial: "A:5555", host: "A", canceled: 1 });
});

test("a late transport error from A cannot start recovery on B", async (t) => {
  const page = await open(t);
  await page.evaluate(() => {
    window.handlers.send_key = () => new Promise((_, reject) => { window.rejectPress = reject; });
  });
  await page.getByRole("button", { name: "Volume up", exact: true }).click();
  await page.evaluate(async () => {
    await window.session.connect("B", 5555);
    window.calls = [];
    window.rejectPress(new Error("Connection to the TV was lost"));
  });
  await page.evaluate(() => new Promise((resolve) => setTimeout(resolve, 30)));
  assert.deepEqual(await page.evaluate(() => ({
    serial: window.session.serial,
    live: window.session.isConnected,
    redials: window.calls.filter((c) => c.command === "wireless_connect").length,
  })), { serial: "B:5555", live: true, redials: 0 });
});

test("a health load that lands after its profile vanished cannot wedge later loads (#118)", async (t) => {
  const page = await open(t);
  const result = await page.evaluate(async () => {
    window.handlers.health_report = () => new Promise((resolve) => { window.releaseHealth = resolve; });
    const first = window.session.loadHealth(true);
    window.profileMode = "missing";
    await window.session.refreshDevices();
    window.releaseHealth({ ram: { free_mb: 1 }, storage: {}, display: {}, top_memory: [] });
    await first;
    window.profileMode = "matching";
    await window.session.refreshDevices();
    delete window.handlers.health_report;
    window.calls = [];
    await window.session.loadHealth(true);
    return {
      requests: window.calls.filter((c) => c.command === "health_report").length,
      loading: window.session.healthLoading,
      loaded: window.session.healthLoaded,
      free: window.session.health?.ram?.free_mb,
    };
  });
  assert.deepEqual(result, { requests: 1, loading: false, loaded: true, free: 512 });
});

test("cancelling a saved-TV reconnect never reports a connection failure (#118)", async (t) => {
  const page = await open(t);
  await page.evaluate(() => {
    window.pendingConnects = [];
    window.handlers.wireless_connect = () => new Promise((resolve) => window.pendingConnects.push(resolve));
    window.handlers.wireless_cancel_connect = () => { throw new Error("cancel transport hiccup"); };
    window.router.reset("onboarding");
  });
  await page.waitForFunction(() => window.pendingConnects.length === 1);
  await page.getByRole("button", { name: "Cancel", exact: true }).click();
  await page.evaluate(() => new Promise((resolve) => setTimeout(resolve, 50)));
  assert.equal(await page.getByText("Couldn't reconnect").count(), 0);
  assert.equal(await page.getByText("cancel transport hiccup").count(), 0);
  assert.equal(await page.getByRole("heading", { name: "Which TV?" }).count(), 1);
});

test("Diagnostics keeps its safety badges when two top apps swap rank (#118)", async (t) => {
  const page = await createPage(t, { activeHost: "A" });
  await page.evaluate(async () => {
    const entry = (process, mb) => ({ process, pid: null, package: process, mb });
    window.topMemory = [entry("com.example.big", 300), entry("com.example.small", 200)];
    // Diagnostics asks `safety_info` only for packages the TV confirms are
    // installed; anything else goes to the catalog-free process check.
    window.handlers.list_installed_packages = () => [
      { package: "com.example.big", name: "Big", system: false, enabled: true },
      { package: "com.example.small", name: "Small", system: false, enabled: true },
    ];
    window.handlers.health_report = () => ({
      ram: { free_mb: 512 }, storage: {}, display: {}, top_memory: window.topMemory,
    });
    await window.session.connect("A", 5555);
    window.router.reset("dashboard");
    window.router.navigate("diagnostics");
  });
  await page.waitForFunction(() => window.calls.filter((c) => c.command === "safety_info").length === 2);
  await page.evaluate(async () => {
    window.topMemory = [...window.topMemory].reverse();
    await window.session.loadHealth(true);
  });
  await page.evaluate(() => new Promise((resolve) => setTimeout(resolve, 50)));
  assert.equal(
    await page.evaluate(() => window.calls.filter((c) => c.command === "safety_info").length),
    2,
  );
  assert.equal(await page.evaluate(() => window.session.health.top_memory[0].process), "com.example.small");
});

test("saved TV connect and silent recovery automatically rediscover a rotated port via mDNS", async (t) => {
  const savedRot = {
    host: "192.168.1.40",
    connectPort: 39001,
    name: "Living Room",
    deviceType: "google_tv",
    hardwareId: "HW-ROT-1",
    lastUsed: "2026-09-05T12:00:00.000Z",
  };
  const page = await createPage(t, { savedDevices: [savedRot], autoConnect: false });
  const res = await page.evaluate(async (savedRot) => {
    window.calls = [];
    window.device = (host) => ({
      id: 1,
      serial: `${host}:41823`,
      name: host,
      model: "Chromecast",
      status: "device",
      connection: "network",
      device_type: "google_tv",
      properties: { serial_number: "HW-ROT-1" },
    });
    window.handlers.list_devices = () => window.activePort === 41823 ? [window.device("192.168.1.40")] : [];
    window.handlers.wireless_discover = () => ({
      devices: [
        { name: "adb-HW-ROT-1-x7Kq2b", host: "192.168.1.40", port: 41823, service: "_adb-tls-connect._tcp." },
      ],
      message: "Found 1",
    });
    window.handlers.wireless_connect = (args) => {
      if (args.port === 39001) return { ok: false, message: "Connection refused" };
      window.activeHost = args.host;
      window.activePort = args.port;
      return { ok: true, message: "Connected.", host: args.host };
    };
    const r = await window.session.connectSaved(savedRot, undefined, { allowWake: false });
    const stored = window.savedDevices.listSavedDevices()[0];
    return {
      ok: r.ok,
      serial: window.session.serial,
      storedPort: stored.connectPort,
      wakes: window.calls.filter((c) => c.command === "wake_device").length,
      discovers: window.calls.filter((c) => c.command === "wireless_discover").length,
    };
  }, savedRot);
  assert.deepEqual(res, { ok: true, serial: "192.168.1.40:41823", storedPort: 41823, wakes: 0, discovers: 1 });

  // Now simulate port rotating again mid-session and silent recovery finding it.
  const silentRes = await page.evaluate(async () => {
    window.calls = [];
    window.handlers.list_devices = () => window.activePort === 42999 ? [
      { id: 1, serial: "192.168.1.40:42999", name: "Living Room", model: "Chromecast", status: "device", connection: "network", device_type: "google_tv", properties: { serial_number: "HW-ROT-1" } },
    ] : [];
    window.handlers.wireless_discover = () => ({
      devices: [
        { name: "adb-HW-ROT-1-z9Ab1c", host: "192.168.1.40", port: 42999, service: "_adb-tls-connect._tcp." },
      ],
      message: "Found 1",
    });
    window.handlers.wireless_connect = (args) => {
      if (args.port !== 42999) return { ok: false, message: "Connection refused" };
      window.activePort = args.port;
      return { ok: true, message: "Connected.", host: args.host };
    };
    const ok = await window.session.recoverOrMarkLost();
    return {
      ok,
      serial: window.session.serial,
      wakes: window.calls.filter((c) => c.command === "wake_device").length,
      storedPort: window.savedDevices.listSavedDevices()[0].connectPort,
    };
  });
  assert.deepEqual(silentRes, { ok: true, serial: "192.168.1.40:42999", wakes: 0, storedPort: 42999 });
});

test("Wake-on-LAN fires only on explicit user connect and never on launch auto-dial or identity mismatch", async (t) => {
  const savedWol = {
    host: "192.168.1.50",
    connectPort: 5555,
    name: "Shield",
    deviceType: "shield",
    hardwareId: "HW-WOL-1",
    mac: "00:04:4b:8c:21:5e",
    lastUsed: "2026-09-05T12:00:00.000Z",
  };
  // Launch auto-dial fails without sending WoL.
  const page = await createPage(t, {
    savedDevices: [savedWol],
    connectMode: "false",
    initialHardwareId: "HW-WOL-1",
  });
  await page.getByRole("heading", { name: "Couldn't reconnect" }).waitFor();
  assert.equal(await page.evaluate(() => window.calls.filter((c) => c.command === "wake_device").length), 0);

  // Explicit user tap with an identity mismatch also never sends WoL or mDNS fallback.
  await page.evaluate(async (savedWol) => {
    window.calls = [];
    window.handlers.wireless_connect = () => ({ ok: false, identity_mismatch: "changed", message: "A different TV answered." });
    await window.session.connectSaved(savedWol, undefined, { allowWake: true });
  }, savedWol);
  assert.equal(await page.evaluate(() => window.calls.filter((c) => c.command === "wake_device" || c.command === "wireless_discover").length), 0);

  // Explicit user tap when unreachable sends WoL and succeeds on retry.
  await page.evaluate(() => {
    window.calls = [];
    let woken = false;
    window.handlers.wake_device = () => { woken = true; return { sent: 2 }; };
    window.handlers.wireless_connect = (args) => {
      if (!woken) return { ok: false, message: "Connection timed out" };
      window.activeHost = args.host;
      return { ok: true, message: "Connected." };
    };
  });
  await page.getByRole("button", { name: /Shield/ }).click();
  await page.waitForFunction(() => window.router.current === "dashboard");
  assert.equal(await page.evaluate(() => window.calls.filter((c) => c.command === "wake_device").length), 1);
});
