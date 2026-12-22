import assert from "node:assert/strict";
import { mkdir } from "node:fs/promises";
import { after, before, test } from "node:test";
import { chromium } from "playwright";
import { startViteServer } from "./helpers/vite-harness.mjs";

let server;
let browser;
let origin;
let view;

before(async () => {
  ({ server, origin } = await startViteServer());
  view = await server.ssrLoadModule("/src/lib/launcherView.ts");
  browser = await chromium.launch({ headless: true });
});

after(async () => {
  await browser?.close();
  await server?.close();
});

const STOCK = "com.google.android.apps.tv.launcherx";
const WRAITH = "com.google.android.tungsten.setupwraith";
const PROJECTIVY = "com.spocky.projengmenu";
const FLAUNCHER = "me.efesser.flauncher";

const row = (pkg, over = {}) => ({
  installed: true,
  enabled: true,
  stock: false,
  other: false,
  setup_helper: false,
  ...over,
  entry: { name: pkg, package: pkg, source_url: null, ...(over.entry ?? {}) },
});

const stock = (enabled) =>
  row(STOCK, { stock: true, enabled, entry: { name: "Google TV Home", disable_with: [WRAITH] } });
const wraith = (enabled) => row(WRAITH, { setup_helper: true, other: true, enabled, entry: { name: "Setup Wraith" } });

test("Setup Wraith reads off / on / risk from the launcher rows", () => {
  assert.equal(view.setupHelperView([stock(true)]), null);
  assert.equal(view.setupHelperView([stock(true), { ...wraith(true), installed: false }]), null);
  assert.equal(view.setupHelperView([stock(true), wraith(false)]).state, "off");
  assert.equal(view.setupHelperView([stock(true), wraith(true)]).state, "on");
  // Stock off with the helper on is the state that takes the Home button.
  assert.equal(view.setupHelperView([stock(false), wraith(true)]).state, "risk");
  assert.equal(view.setupHelperView([wraith(true)]).state, "risk");
});

test("a takeover turns Setup Wraith off only when an enabled stock names it", () => {
  assert.equal(view.takeoverTurnsOffSetupHelper([stock(true), wraith(true)]), true);
  assert.equal(view.takeoverTurnsOffSetupHelper([stock(false), wraith(true)]), false);
  assert.equal(view.takeoverTurnsOffSetupHelper([stock(true), wraith(false)]), false);
  const shieldStock = row("com.google.android.tvlauncher", { stock: true });
  assert.equal(view.takeoverTurnsOffSetupHelper([shieldStock, wraith(true)]), false);
});

test("Disable stock launcher stays off until the picked app is Home or stock is in the way", () => {
  const launchers = [stock(true), wraith(true), row(PROJECTIVY)];
  const gate = (over) =>
    view.stockDisableGate({ launchers, choice: PROJECTIVY, currentPkg: STOCK, stockHoldsHomeFor: null, ...over });

  assert.equal(gate({ choice: "" }).allowed, false);
  assert.match(gate({}).reason, /Set the app as Home first/);
  assert.equal(gate({ currentPkg: PROJECTIVY }).allowed, true);
  assert.equal(gate({ stockHoldsHomeFor: PROJECTIVY }).allowed, true);
  // A stock_holds_home answer for a different app does not carry over.
  assert.equal(gate({ stockHoldsHomeFor: "com.other" }).allowed, false);
  assert.match(gate({ choice: STOCK, currentPkg: STOCK }).reason, /not the stock launcher/);
  assert.match(gate({ choice: WRAITH, currentPkg: WRAITH }).reason, /setup helper/);
  assert.match(
    view.stockDisableGate({ launchers: [stock(false), row(PROJECTIVY)], choice: PROJECTIVY, currentPkg: PROJECTIVY, stockHoldsHomeFor: null }).reason,
    /No enabled stock launcher/,
  );
});

test("the stock-disable message never claims what wasn't verified or re-read", () => {
  const ok = { ok: true, last_error: null };
  assert.match(view.stockDisableMessage(ok, PROJECTIVY, true, "off"), /Setup Wraith\) was disabled too/);
  // Predicted off, but the re-read failed: say nothing about it.
  assert.doesNotMatch(view.stockDisableMessage(ok, PROJECTIVY, true, null), /Wraith/);
  // Predicted off, re-read says it is still on.
  assert.match(view.stockDisableMessage(ok, PROJECTIVY, true, "risk"), /still reads as enabled/);
  // The takeover left the helper on (protected or holding a role): its note
  // replaces the predicted "disabled too".
  const held = { ok: true, last_error: "Google TV's setup helper (Setup Wraith, w) was left on." };
  const heldText = view.stockDisableMessage(held, PROJECTIVY, true, "off");
  assert.match(heldText, /was left on/);
  assert.doesNotMatch(heldText, /disabled too/);
  assert.equal(
    view.stockDisableMessage({ ok: false, last_error: "Refusing to disable x." }, PROJECTIVY, true, "off"),
    "Refusing to disable x.",
  );
  assert.equal(view.stockDisableMessage({ ok: false, last_error: null }, PROJECTIVY, false, null), "The stock launcher wasn't changed.");
});

test("picker rows hide system apps, search name and package, dedupe and sort", () => {
  const rows = [
    { package: "b.user", name: "Zeta", system: false, enabled: true },
    { package: "a.user", name: null, system: false, enabled: true },
    { package: "b.user", name: "Zeta dup", system: false, enabled: true },
    { package: "c.sys", name: "Alpha Settings", system: true, enabled: false },
  ];
  assert.deepEqual(view.filterHomeCandidates(rows, "", false).map((p) => p.package), ["a.user", "b.user"]);
  assert.deepEqual(view.filterHomeCandidates(rows, "", true).map((p) => p.package), ["a.user", "c.sys", "b.user"]);
  assert.deepEqual(view.filterHomeCandidates(rows, "ZETA", false).map((p) => p.package), ["b.user"]);
  assert.deepEqual(view.filterHomeCandidates(rows, "c.sy", false), []);
});

test("source site links are offered only for http(s) URLs", () => {
  assert.equal(view.sourceSiteHost("https://www.projectivy.app/download"), "projectivy.app");
  assert.equal(view.sourceSiteHost("http://example.org"), "example.org");
  assert.equal(view.sourceSiteHost("javascript:alert(1)"), null);
  assert.equal(view.sourceSiteHost("not a url"), null);
  assert.equal(view.sourceSiteHost(null), null);
});

test("a launcher's other official pages follow its main one, without repeats or non-web links", () => {
  assert.deepEqual(view.sourceSites({
    source_url: "https://play.google.com/store/apps/details?id=com.spocky.projengmenu",
    other_sources: ["https://github.com/spocky/miproja1/releases", "javascript:alert(1)", "https://play.google.com/store/apps/details?id=com.spocky.projengmenu"],
  }), [
    { url: "https://play.google.com/store/apps/details?id=com.spocky.projengmenu", host: "play.google.com" },
    { url: "https://github.com/spocky/miproja1/releases", host: "github.com" },
  ]);
  assert.deepEqual(view.sourceSites({ source_url: null }), []);
});

async function open(t, setup = {}) {
  const page = await browser.newPage({ viewport: { width: 384, height: 812 }, ...(setup.modalEvidence ? { recordVideo: { dir: "evidence/modal-handoffs-2026-10-17/raw", size: { width: 384, height: 420 } } } : process.env.RECONNECT_VIDEO_DIR ? { recordVideo: { dir: `${process.env.RECONNECT_VIDEO_DIR}/${t.name.replace(/[^a-z0-9]+/gi, "-")}`, size: { width: 384, height: 812 } } } : {}) });
  t.after(() => page.close());
  if (setup.clock) await page.clock.install();
  await page.addInitScript((init) => {
    window.calls = [];
    window.handlers = {};
    window.copied = [];
    Object.defineProperty(navigator, "clipboard", {
      configurable: true,
      value: { writeText: async (text) => { window.copied.push(text); } },
    });
    window.launchers = init.launchers;
    window.current = init.current;
    window.fireOs = init.fireOs ?? null;
    window.packageRows = [
      { package: "com.spocky.projengmenu", name: "Projectivy", system: false, enabled: true },
      { package: "com.example.player", name: "Some Player", system: false, enabled: true },
      { package: "com.android.settings", name: "Settings", system: true, enabled: true },
    ];
    let callbackId = 0;
    window.__TAURI_INTERNALS__ = {
      // set_default_launcher passes a progress Channel.
      transformCallback: () => ++callbackId,
      invoke: async (command, args) => {
        window.calls.push({ command, args });
        if (window.handlers[command]) return window.handlers[command](args);
        switch (command) {
          case "get_entitlement": return "pro";
          case "list_devices": return [{
            id: 1, serial: "A:5555", name: "A", model: "Chromecast", status: "device",
            connection: "network", device_type: "google_tv", properties: null,
          }];
          case "wireless_status": return { connected: true };
          case "wireless_connect": return { ok: true, message: "connected" };
          case "list_launchers": return structuredClone(window.launchers);
          case "current_launcher": return { package: window.current, activity: null };
          case "channel_provider_disabled": return false;
          case "fire_os_launcher_status":
            return structuredClone(window.fireOs ?? {
              fire_os: "not_fire_os",
              active_launcher: null,
              registered_launchers: [],
              restore_pending_launchers: [],
              accessibility_enabled: null,
              enabled_services: [],
              settings_readable: false,
              services_readable: false,
              enabled_readable: false,
            });
          case "list_installed_packages": return window.packageRows;
          default: return { ok: true, message: "done" };
        }
      },
    };
  }, setup);
  await page.goto(origin);
  await page.evaluate(async () => {
    const { session } = await import("/src/lib/session.svelte.ts");
    const { router } = await import("/src/lib/router.svelte.ts");
    window.session = session;
    session.entitlement = "pro";
    await session.connect("A", 5555);
    router.reset("dashboard");
    router.navigate("launcher");
  });
  await page.getByRole("heading", { name: "Launcher" }).waitFor();
  await page.getByText("Available launchers").waitFor();
  return page;
}

const count = (page, command) =>
  page.evaluate((c) => window.calls.filter((call) => call.command === c).length, command);

test("Setup Wraith on with stock off warns and turns it off, then re-reads the TV", async (t) => {
  const page = await open(t, {
    launchers: [stock(false), wraith(true), row(PROJECTIVY, { entry: { name: "Projectivy" } })],
    current: PROJECTIVY,
  });
  const card = page.locator('[data-setup-helper="risk"]');
  await card.getByText("on while the stock launcher is disabled. It will likely reclaim the Home button").waitFor();
  const before = await count(page, "list_launchers");

  await page.evaluate((w) => {
    window.handlers.disable_setup_helper = () => {
      window.launchers = window.launchers.map((l) => (l.entry.package === w ? { ...l, enabled: false } : l));
      return { ok: true, message: "Setup Wraith is disabled." };
    };
  }, WRAITH);
  await card.getByRole("button", { name: "Disable Setup Wraith" }).click();
  await page.locator('[data-setup-helper="off"]').getByRole("button", { name: "Re-enable Setup Wraith" }).waitFor();

  const call = await page.evaluate(() => window.calls.find((c) => c.command === "disable_setup_helper"));
  assert.deepEqual(call.args, { serial: "A:5555", package: WRAITH });
  assert.ok((await count(page, "list_launchers")) > before);
});

test("Setup Wraith off offers Re-enable through enable_package", async (t) => {
  const page = await open(t, {
    launchers: [stock(false), wraith(false), row(PROJECTIVY, { entry: { name: "Projectivy" } })],
    current: PROJECTIVY,
  });
  await page.getByText(/Setup Wraith is disabled\. Re-enable it briefly if Google asks you to sign in again/).waitFor();
  await page.getByRole("button", { name: "Re-enable Setup Wraith" }).click();
  await page.getByText("Setup Wraith is re-enabled.").waitFor();
  const call = await page.evaluate(() => window.calls.find((c) => c.command === "enable_package"));
  assert.deepEqual(call.args, { serial: "A:5555", package: WRAITH });
});

test("a not-ok default switch re-reads the TV and offers its diagnostics", async (t) => {
  const page = await open(t, {
    launchers: [stock(true), wraith(true), row(PROJECTIVY, { entry: { name: "Projectivy" } })],
    current: STOCK,
  });
  await page.evaluate(() => {
    window.handlers.set_default_launcher = () => ({
      ok: false,
      strategy: null,
      current_launcher: null,
      last_error: "The TV kept Google TV Home as Home.",
      stock_takeover_available: false,
      diagnostics: ["cmd role add-role-holder -> ok", "verify -> still stock"],
    });
  });
  const before = await count(page, "list_launchers");
  await page.locator(".launcher-row", { hasText: "Projectivy" }).getByRole("button", { name: /Set default/ }).click();
  await page.locator(".action-note").getByText("The TV kept Google TV Home as Home.").waitFor();
  assert.ok((await count(page, "list_launchers")) > before, "launcher state is re-read after a not-ok result");

  await page.getByRole("button", { name: "Copy diagnostic details" }).first().click();
  await page.getByRole("button", { name: "Copied" }).waitFor();
  assert.deepEqual(await page.evaluate(() => window.copied), [
    "cmd role add-role-holder -> ok\nverify -> still stock",
  ]);
});

test("set any app as Home reports Android's answer, then unlocks the separate stock step", async (t) => {
  const page = await open(t, {
    launchers: [stock(true), wraith(true)],
    current: STOCK,
  });
  await page.getByRole("button", { name: /Advanced: set another app as Home/ }).click();
  const disableStock = page.getByRole("button", { name: /Disable stock launcher/ });
  assert.equal(await disableStock.isDisabled(), true);

  await page.getByRole("button", { name: "Choose an app" }).click();
  await page.getByRole("button", { name: /Choose Projectivy/ }).click();
  await page.getByText(/Set the app as Home first/).waitFor();
  assert.equal(await disableStock.isDisabled(), true);

  const message =
    'Android took the request, but the stock launcher still holds Home. On this TV only disabling the stock launcher hands Home over; that is the separate "Disable stock launcher" step. Nothing was disabled. Home is still ' +
    STOCK + ".";
  await page.evaluate((m) => {
    window.handlers.set_home_any = () => ({
      ok: false,
      current_launcher: "com.google.android.apps.tv.launcherx",
      declares_home: true,
      stock_holds_home: true,
      message: m,
      diagnostics: ["pm enable -> ok"],
    });
  }, message);
  await page.getByRole("button", { name: /Set as Home/ }).click();
  const result = page.locator(".adv-result");
  await result.getByText(/stock launcher still holds Home/).waitFor();
  assert.equal(await result.evaluate((el) => el.classList.contains("ok")), false, "not-ok is never styled as success");
  const setCall = await page.evaluate(() => window.calls.find((c) => c.command === "set_home_any"));
  assert.deepEqual(setCall.args, { serial: "A:5555", package: PROJECTIVY, activity: null });
  // set_home_any must never disable anything on its own.
  assert.equal(await count(page, "disable_stock_launcher"), 0);
  assert.equal(await disableStock.isDisabled(), false);

  await page.evaluate(() => {
    window.handlers.disable_stock_launcher = () => ({
      ok: false,
      strategy: null,
      current_launcher: null,
      last_error: "Refusing to disable it: it's the only enabled launcher left on this device. Nothing was disabled.",
      stock_takeover_available: false,
      diagnostics: ["query-activities HOME -> x"],
    });
  });
  const before = await count(page, "list_launchers");
  await disableStock.click();
  const dialog = page.getByRole("alertdialog", { name: "Confirm disabling the stock launcher" });
  await dialog.getByText(/Also disables Google TV's setup helper/).waitFor();
  await dialog.getByRole("button", { name: "Disable stock launcher" }).click();
  await result.getByText(/only enabled launcher left/).waitFor();
  const stockCall = await page.evaluate(() => window.calls.find((c) => c.command === "disable_stock_launcher"));
  assert.deepEqual(stockCall.args, { serial: "A:5555", target: PROJECTIVY });
  assert.ok((await count(page, "list_launchers")) > before);
  await page.locator(".adv").getByRole("button", { name: "Copy diagnostic details" }).waitFor();
});

test("Save snapshot first leaves stock alone when the snapshot fails", async (t) => {
  const page = await open(t, { launchers: [stock(true)], current: PROJECTIVY });
  await page.getByRole("button", { name: /Advanced: set another app as Home/ }).click();
  await page.getByRole("button", { name: "Choose an app" }).click();
  await page.getByRole("button", { name: /Choose Projectivy/ }).click();
  await page.evaluate(() => {
    window.handlers.save_snapshot = () => { throw "disk full"; };
  });
  await page.getByRole("button", { name: /Disable stock launcher/ }).click();
  await page.getByRole("button", { name: "Save snapshot first" }).click();
  await page.getByText(/The snapshot wasn't saved, so the stock launcher wasn't changed/).waitFor();
  assert.equal(await count(page, "disable_stock_launcher"), 0);
});

test("a locked Set as Home opens the paywall and calls nothing else", async (t) => {
  const page = await open(t, { launchers: [stock(true)], current: STOCK });
  await page.getByRole("button", { name: /Advanced: set another app as Home/ }).click();
  await page.getByRole("button", { name: "Choose an app" }).click();
  await page.getByRole("button", { name: /Choose Projectivy/ }).click();
  await page.evaluate(() => {
    window.handlers.set_home_any = () => { throw "LOCKED:launcher_takeover"; };
  });
  await page.getByRole("button", { name: /Set as Home/ }).click();
  await page.getByRole("heading", { name: "Unlock ATV Optimizer Pro" }).waitFor();
  assert.equal(await page.locator(".adv-result").count(), 0);
});

const flauncherOffStore = {
  launchers: [
    stock(true),
    row(FLAUNCHER, { installed: false, enabled: false, entry: { name: "FLauncher", source_url: "https://gitlab.com/flauncher/flauncher" } }),
  ],
  current: STOCK,
};

test("source site hands the launcher's page to the phone's browser, not the app", async (t) => {
  const page = await open(t, flauncherOffStore);
  await page.getByRole("button", { name: /Source site for FLauncher \(gitlab\.com\)/ }).click();
  await page.waitForFunction(() => window.calls.some((c) => c.command === "plugin:opener|open_url"));
  const call = await page.evaluate(() => window.calls.find((c) => c.command === "plugin:opener|open_url"));
  assert.deepEqual(call.args, { url: "https://gitlab.com/flauncher/flauncher" });
  assert.deepEqual(await page.evaluate(() => window.copied), []);
  assert.equal(new URL(page.url()).origin, origin);
});

test("source site copies the link when the browser can't be opened", async (t) => {
  const page = await open(t, flauncherOffStore);
  await page.evaluate(() => {
    window.handlers["plugin:opener|open_url"] = () => { throw "no browser"; };
  });
  await page.getByRole("button", { name: /Source site for FLauncher \(gitlab\.com\)/ }).click();
  await page.getByText(/Copied the gitlab\.com link for FLauncher/).waitFor();
  assert.deepEqual(await page.evaluate(() => window.copied), ["https://gitlab.com/flauncher/flauncher"]);
  assert.equal(new URL(page.url()).origin, origin);
});

test("after opening the Play Store the list re-reads until the launcher is installed", async (t) => {
  const page = await open(t, {
    clock: true,
    launchers: [
      stock(true),
      row(FLAUNCHER, { installed: false, enabled: false, entry: { name: "FLauncher" } }),
    ],
    current: STOCK,
  });
  await page.locator(".launcher-row", { hasText: "FLauncher" }).getByRole("button", { name: "Install" }).click();
  await page.getByText(/Checking for FLauncher every few seconds/).waitFor();
  const call = await page.evaluate(() => window.calls.find((c) => c.command === "open_play_store"));
  assert.deepEqual(call.args, { serial: "A:5555", package: FLAUNCHER });

  await page.evaluate((pkg) => {
    window.launchers = window.launchers.map((l) => (l.entry.package === pkg ? { ...l, installed: true, enabled: true } : l));
  }, FLAUNCHER);
  await page.clock.runFor(5_100);
  await page.getByText("FLauncher is installed.").waitFor();
  assert.equal(await page.getByText(/Checking for FLauncher/).count(), 0);
});

test("same-endpoint reconnect cancels confirmations and late launcher results", async (t) => {
  const page = await open(t, { launchers: [stock(true), row(PROJECTIVY, { entry: { name: "Projectivy" } })], current: STOCK });
  await page.evaluate(() => { window.handlers.set_default_launcher = () => new Promise(resolve => { window.finishOld = resolve; }); });
  await page.getByRole("button", { name: "Set default", exact: true }).first().click();
  await page.waitForFunction(() => !!window.finishOld);
  await page.evaluate(async () => { await window.session.connect("A", 5555); window.finishOld({ ok: false, stock_takeover_available: true }); });
  await page.waitForTimeout(150);
  assert.equal(await page.getByRole("button", { name: "Disable stock & switch" }).count(), 0);
  await page.evaluate(() => { window.handlers.set_default_launcher = () => ({ ok: false, stock_takeover_available: true }); });
  await page.getByRole("button", { name: "Set default", exact: true }).first().click();
  await page.getByRole("button", { name: "Disable stock & switch" }).waitFor();
  await page.evaluate(async () => { await window.session.connect("A", 5555); });
  await page.waitForTimeout(100);
  assert.equal(await page.getByRole("button", { name: "Disable stock & switch" }).count(), 0);
  assert.equal(await count(page, "set_default_launcher"), 2);
});

test("lost connection removes actionable rows and reconnect discards an old list reply", async (t) => {
  const page = await open(t, { launchers: [stock(true), row(PROJECTIVY, { entry: { name: "Projectivy" } })], current: STOCK });
  await page.evaluate(() => { window.handlers.list_launchers = () => new Promise(resolve => { window.finishList = resolve; }); });
  await page.getByRole("button", { name: "Refresh", exact: true }).click();
  await page.waitForFunction(() => !!window.finishList);
  await page.evaluate(() => { window.session.liveness = "lost"; });
  await page.getByText("No TV connected.").waitFor();
  assert.equal(await page.getByRole("button", { name: "Set default", exact: true }).count(), 0);
  await page.evaluate(async () => { delete window.handlers.list_launchers; window.launchers = []; await window.session.connect("A", 5555); window.finishList([{ installed: true, enabled: true, entry: { package: "stale.pkg", name: "STALE TV" } }]); });
  await page.waitForTimeout(100);
  assert.equal(await page.getByText("STALE TV", { exact: true }).count(), 0);
});

test("old snapshot completion cannot unlock a newer Home action after reconnect", async (t) => {
  const page = await open(t, { launchers: [stock(true), row(PROJECTIVY)], current: PROJECTIVY });
  await page.getByRole("button", { name: /Advanced: set another app as Home/ }).click();
  const choose = async () => {
    await page.getByRole("button", { name: "Choose an app", exact: true }).click();
    await page.getByRole("button", { name: /Choose Projectivy/ }).click();
  };
  await choose();
  await page.evaluate(() => {
    window.handlers.save_snapshot = () => new Promise(resolve => { window.completeOldSnapshot = resolve; });
    window.handlers.set_home_any = () => new Promise(resolve => { window.completeNewHome = resolve; });
  });
  await page.getByRole("button", { name: /Disable stock launcher/ }).click();
  await page.getByRole("button", { name: /Save snapshot first/ }).click();
  await page.waitForFunction(() => !!window.completeOldSnapshot);
  await page.evaluate(async () => { await window.session.connect("A", 5555); });
  await choose();
  const setHome = page.locator("button.primary.adv-action");
  await setHome.click();
  await page.waitForFunction(() => !!window.completeNewHome);
  assert.equal(await setHome.isDisabled(), true);
  await page.evaluate(() => { window.completeOldSnapshot({ ok: true }); });
  await page.waitForTimeout(100);
  assert.equal(await setHome.isDisabled(), true, "old snapshot must not release the current action lock");
  assert.equal(await count(page, "disable_stock_launcher"), 0);
  assert.equal(await count(page, "set_home_any"), 1);
  await page.evaluate(() => { window.completeNewHome({ ok: true, message: "New action finished" }); });
  await page.waitForFunction(() => document.querySelector('.adv-result')?.textContent.includes("New action finished"));
  assert.equal(await setHome.isDisabled(), false);
});

test("stock takeover dialog locks scrolling, traps focus and Escape cancels without a mutation", async (t) => {
  const evidence = process.env.MODAL_HANDOFF_EVIDENCE === "1";
  const dir = "evidence/modal-handoffs-2026-10-17";
  if (evidence) await mkdir(dir, { recursive: true });
  const page = await open(t, { launchers: [stock(true), wraith(true)], current: PROJECTIVY, modalEvidence: evidence });
  await page.getByRole("button", { name: /Advanced: set another app as Home/ }).click();
  await page.getByRole("button", { name: "Choose an app" }).click();
  await page.getByRole("button", { name: /Choose Projectivy/ }).click();
  await page.setViewportSize({ width: 384, height: 420 });
  const trigger = page.getByRole("button", { name: /Disable stock launcher/ });
  await trigger.evaluate(el => el.scrollIntoView({ block: "center", behavior: "instant" }));
  await trigger.focus();
  const before = await page.evaluate(() => scrollY);
  assert.ok(before > 0, "fixture starts on a scrolled launcher page");
  if (evidence) await page.screenshot({ path: `${dir}/launcher-before-simulated.png`, animations: "disabled" });
  await trigger.click();
  const dialog = page.getByRole("alertdialog", { name: "Confirm disabling the stock launcher" });
  await dialog.waitFor();
  assert.equal(await page.evaluate(() => document.body.style.position), "fixed");
  await page.waitForFunction(() => document.activeElement?.textContent?.includes("Save snapshot first"));
  if (evidence) {
    await dialog.evaluate(el => { el.scrollTop = 0; });
    await page.screenshot({ path: `${dir}/stock-takeover-heading-simulated.png`, animations: "disabled" });
    await page.waitForTimeout(700);
  }
  await page.keyboard.press("Shift+Tab");
  // With the actions pinned, overflowing text is its own Tab stop just before them.
  if (await page.evaluate(() => document.activeElement?.hasAttribute("data-modal-scroll-stop"))) {
    assert.equal(await dialog.locator(".dialog-body").evaluate(el => document.activeElement === el), true);
    await page.keyboard.press("Shift+Tab");
  }
  assert.equal(await dialog.getByRole("button", { name: "Cancel", exact: true }).evaluate(el => document.activeElement === el), true);
  assert.equal(await dialog.getAttribute("aria-modal"), "true");
  const visible = await dialog.getByRole("button", { name: "Cancel", exact: true }).evaluate(el => {
    const rect = el.getBoundingClientRect(); return rect.top >= 0 && rect.bottom <= innerHeight;
  });
  assert.equal(visible, true);
  await page.mouse.move(6, 6); await page.mouse.wheel(0, 500);
  assert.equal(await page.evaluate(() => document.body.style.top), `${-before}px`);
  if (evidence) {
    await page.screenshot({ path: `${dir}/stock-takeover-keyboard-simulated.png`, animations: "disabled" });
    await page.waitForTimeout(700);
  }
  await page.keyboard.press("Escape");
  await dialog.waitFor({ state: "detached" });
  assert.equal(await trigger.evaluate(el => document.activeElement === el), true);
  assert.equal(await page.evaluate(() => scrollY), before);
  assert.notEqual(await page.evaluate(() => document.body.style.position), "fixed");
  for (const dismiss of ["cancel", "backdrop"]) {
    await trigger.click();
    await dialog.waitFor();
    if (dismiss === "cancel") await dialog.getByRole("button", { name: "Cancel", exact: true }).click();
    else await page.mouse.click(6, 6);
    await dialog.waitFor({ state: "detached" });
    assert.equal(await trigger.evaluate(el => document.activeElement === el), true);
    assert.equal(await page.evaluate(() => scrollY), before);
    assert.notEqual(await page.evaluate(() => document.body.style.position), "fixed");
  }
  assert.equal(await count(page, "disable_stock_launcher"), 0);
  assert.equal(await count(page, "save_snapshot"), 0);
  if (evidence) {
    await page.screenshot({ path: `${dir}/launcher-restored-simulated.png`, animations: "disabled" });
    await page.waitForTimeout(700);
    const video = page.video(); await page.close();
    await video.saveAs(`${dir}/takeover-cancel-simulated.webm`);
  }
});

async function confirmHelperRow(page) {
  await page.locator('.launcher-row', { hasText: 'Setup Wraith' }).getByRole('button', { name: 'Disable', exact: true }).click();
  await page.getByRole('dialog', { name: 'Disable Setup Wraith?', exact: true }).getByRole('button', { name: 'Disable', exact: true }).click();
}

test('Setup Wraith row uses the guarded helper command and refreshes confirmed success', async t => {
  const page = await open(t, { launchers: [stock(false), wraith(true), row(PROJECTIVY)], current: PROJECTIVY });
  const before = await count(page, 'list_launchers');
  await page.evaluate(pkg => { handlers.disable_setup_helper = () => {
    launchers = launchers.map(row => row.entry.package === pkg ? { ...row, enabled: false } : row);
    return { ok: true, message: 'Setup Wraith is disabled.' };
  }; }, WRAITH);
  await confirmHelperRow(page);
  await page.waitForFunction(() => calls.some(call => ['disable_setup_helper', 'disable_launcher'].includes(call.command)));
  assert.equal(await count(page, 'disable_setup_helper'), 1);
  assert.equal(await count(page, 'disable_launcher'), 0);
  assert.deepEqual(await page.evaluate(() => calls.find(call => call.command === 'disable_setup_helper').args), { serial: 'A:5555', package: WRAITH });
  await page.locator('[data-setup-helper="off"]').waitFor();
  assert.ok(await count(page, 'list_launchers') > before);
});


for (const [message, enabled] of [
  ["Home didn't stay on a launcher after the helper was disabled, so it was re-enabled.", true],
  ["Couldn't confirm the helper is re-enabled. Setup Wraith may still be disabled. Use Re-enable Setup Wraith or Emergency recovery.", false],
]) test(`helper row preserves guarded failure: ${enabled ? 'rolled back' : 'rollback unconfirmed'}`, async t => {
  const page = await open(t, { launchers: [stock(false), wraith(true), row(PROJECTIVY)], current: PROJECTIVY });
  const before = await count(page, 'list_launchers');
  await page.evaluate(({ pkg, message, enabled }) => { handlers.disable_setup_helper = () => {
    launchers = launchers.map(row => row.entry.package === pkg ? { ...row, enabled } : row);
    return { ok: false, message };
  }; }, { pkg: WRAITH, message, enabled });
  await confirmHelperRow(page);
  await page.locator('.action-note').getByText(`Couldn't fully disable Setup Wraith: ${message}`, { exact: true }).waitFor();
  await page.waitForFunction(before => calls.filter(c => c.command === 'list_launchers').length > before, before);
  await page.locator('.launcher-row', { hasText: 'Setup Wraith' }).locator('.l-progress').waitFor({ state: 'detached' });
  assert.equal(await count(page, 'disable_launcher'), 0);
  assert.equal(await count(page, 'enable_package'), 0);
  if (process.env.HELPER_ROUTE_EVIDENCE === '1') {
    const dir = 'evidence/setup-helper-disable-2026-10-17'; await mkdir(dir, { recursive: true });
    await page.waitForTimeout(4200);
    await page.locator('.action-note').screenshot({ path: `${dir}/${enabled ? 'rollback-confirmed' : 'rollback-unconfirmed'}-simulated.png` });
  }
});

for (const host of ['A', 'B']) test(`late helper-row result cannot overwrite a fresh ${host === 'A' ? 'same-endpoint reconnect' : 'TV switch'}`, async t => {
  const page = await open(t, { launchers: [stock(false), wraith(true), row(PROJECTIVY)], current: PROJECTIVY });
  await page.evaluate(() => { handlers.disable_setup_helper = () => new Promise(resolve => { window.finishOldHelper = resolve; }); });
  await confirmHelperRow(page); await page.waitForFunction(() => !!window.finishOldHelper);
  await page.evaluate(async host => {
    handlers.list_devices = () => [{ id: 1, serial: `${host}:5555`, status: 'device', connection: 'network', device_type: 'google_tv', properties: null }];
    await session.connect(host, 5555);
    handlers.disable_setup_helper = () => new Promise(resolve => { window.finishNewHelper = resolve; });
  }, host);
  await page.locator('.launcher-row', { hasText: 'Setup Wraith' }).getByRole('button', { name: 'Disable', exact: true }).waitFor();
  await confirmHelperRow(page); await page.waitForFunction(() => !!window.finishNewHelper);
  const before = await count(page, 'list_launchers');
  await page.evaluate(() => finishOldHelper({ ok: false, message: 'STALE rollback failure' })); await page.waitForTimeout(50);
  assert.equal(await page.getByText(/STALE rollback/).count(), 0);
  assert.equal(await count(page, 'list_launchers'), before);
  await page.locator('.launcher-row', { hasText: 'Setup Wraith' }).locator('.l-progress').waitFor();
  assert.deepEqual(await page.evaluate(() => calls.filter(c => c.command === 'disable_setup_helper').map(c => c.args.serial)), ['A:5555', `${host}:5555`]);
  await page.evaluate(() => finishNewHelper({ ok: false, message: 'Current connection guarded refusal' }));
  await page.locator('.action-note').getByText(/Current connection guarded refusal/).waitFor();
  assert.equal(await count(page, 'disable_launcher'), 0);
});

test('ordinary stock row keeps its launcher disable command', async t => {
  const page = await open(t, { launchers: [stock(true), row(PROJECTIVY)], current: PROJECTIVY });
  await page.locator('.launcher-row', { hasText: 'Google TV Home' }).getByRole('button', { name: 'Disable', exact: true }).click();
  await page.getByRole('dialog', { name: 'Disable Google TV Home?', exact: true }).getByRole('button', { name: 'Disable', exact: true }).click();
  await page.waitForFunction(() => calls.some(c => c.command === 'disable_launcher'));
  assert.equal(await count(page, 'disable_setup_helper'), 0);
});

test("a stock takeover offered by a not-ok switch opens after the re-read, and its confirm switches", async (t) => {
  const page = await open(t, { launchers: [stock(true), row(PROJECTIVY, { entry: { name: "Projectivy" } })], current: STOCK });
  await page.evaluate(() => {
    window.handlers.set_default_launcher = ({ allowStockDisable }) => allowStockDisable
      ? { ok: true, strategy: "disable_stock_takeover", current_launcher: "com.spocky.projengmenu", last_error: null, stock_takeover_available: false }
      : { ok: false, strategy: null, current_launcher: null, last_error: null, stock_takeover_available: true };
    // Hold the follow-up re-read so a confirm could race it.
    window.handlers.list_launchers = () => new Promise((resolve) => { window.finishReread = () => resolve(structuredClone(window.launchers)); });
  });
  await page.locator(".launcher-row", { hasText: "Projectivy" }).getByRole("button", { name: /Set default/ }).click();
  await page.waitForFunction(() => !!window.finishReread);
  const confirm = page.getByRole("button", { name: "Disable stock & switch" });
  assert.equal(await confirm.count(), 0, "the dialog waits for the re-read");
  await page.evaluate(() => { delete window.handlers.list_launchers; window.finishReread(); });
  await confirm.click();
  await page.waitForFunction(() => window.calls.filter((c) => c.command === "set_default_launcher").length === 2);
  const args = await page.evaluate(() => window.calls.filter((c) => c.command === "set_default_launcher").map((c) => c.args.allowStockDisable));
  assert.deepEqual(args, [false, true]);
  await page.getByText(/Projectivy is now your Home app/).waitFor();
});

test("stock Disable is off with a reason while the current Home app can't be read", async (t) => {
  const page = await open(t, { launchers: [stock(true), row(PROJECTIVY, { entry: { name: "Projectivy" } })], current: STOCK });
  await page.evaluate(() => { window.handlers.current_launcher = () => { throw "resolver timed out"; }; });
  await page.getByRole("button", { name: "Refresh", exact: true }).click();
  await page.getByText("Couldn't read the current launcher").waitFor();
  const stockRow = page.locator(".launcher-row", { hasText: "Google TV Home" });
  const disable = stockRow.getByRole("button", { name: "Disable", exact: true });
  assert.equal(await disable.isDisabled(), true);
  await stockRow.getByText(/Disable is off until the TV reports its current Home app/).waitFor();
  assert.match(await disable.evaluate((b) => document.getElementById(b.getAttribute("aria-describedby"))?.textContent ?? ""), /current Home app/);
  assert.equal(await count(page, "disable_launcher"), 0);

  await page.evaluate(() => { delete window.handlers.current_launcher; window.current = "com.spocky.projengmenu"; });
  await page.locator(".active-card").getByRole("button", { name: "Retry" }).click();
  await page.locator(".launcher-row.active", { hasText: "Projectivy" }).waitFor();
  assert.equal(await disable.isDisabled(), false);
  assert.equal(await stockRow.getByText(/Disable is off/).count(), 0);
});

test("every launcher with a source_url offers its source page, left-aligned when it wraps", async (t) => {
  const page = await open(t, {
    launchers: [
      row(STOCK, { stock: true, entry: { name: "Google TV Home", source_url: "https://play.google.com/store/apps/details?id=com.google.android.apps.tv.launcherx" } }),
      row(PROJECTIVY, { entry: { name: "Projectivy", source_url: "https://www.projectivy.app/download" } }),
      row(FLAUNCHER, { installed: false, enabled: false, entry: { name: "FLauncher", source_url: "https://gitlab.com/flauncher/flauncher" } }),
    ],
    current: STOCK,
  });
  await page.getByRole("button", { name: "Source site for Google TV Home (play.google.com)" }).waitFor();
  await page.getByRole("button", { name: "Source site for FLauncher (gitlab.com)" }).waitFor();
  await page.getByRole("button", { name: "Source site for Projectivy (projectivy.app)" }).click();
  await page.waitForFunction(() => window.calls.some((c) => c.command === "plugin:opener|open_url"));
  assert.deepEqual(await page.evaluate(() => window.calls.find((c) => c.command === "plugin:opener|open_url").args), { url: "https://www.projectivy.app/download" });

  await page.setViewportSize({ width: 320, height: 812 });
  const link = page.getByRole("button", { name: "Source site for Google TV Home (play.google.com)" });
  const geometry = await link.evaluate((button) => {
    const icon = button.querySelector(".msr").getBoundingClientRect();
    const text = button.querySelector(".src-text").getBoundingClientRect();
    const body = button.closest(".l-body").getBoundingClientRect();
    return { align: getComputedStyle(button).textAlign, iconLeft: icon.left, bodyLeft: body.left, iconTop: icon.top, textTop: text.top, textLeft: text.left };
  });
  assert.equal(geometry.align, "left");
  assert.ok(Math.abs(geometry.iconLeft - geometry.bodyLeft) < 1, "icon starts at the row's text edge");
  assert.ok(Math.abs(geometry.iconTop - geometry.textTop) < 4, "icon sits on the first line");
  assert.ok(geometry.textLeft > geometry.iconLeft);
});

test("Projectivy offers its Play listing first and its GitHub releases second", async (t) => {
  const page = await open(t, {
    launchers: [
      stock(true),
      row(PROJECTIVY, { entry: {
        name: "Projectivy Launcher",
        source_url: "https://play.google.com/store/apps/details?id=com.spocky.projengmenu",
        other_sources: ["https://github.com/spocky/miproja1/releases"],
      } }),
    ],
    current: STOCK,
  });
  const links = page.locator(".launcher-row", { hasText: "Projectivy Launcher" }).locator(".src-link");
  await links.first().waitFor();
  assert.deepEqual(await links.allTextContents().then((texts) => texts.map((text) => text.replace(/open_in_new/, "").trim())), [
    "Source site · play.google.com",
    "Source site · github.com",
  ]);
  await page.getByRole("button", { name: "Source site for Projectivy Launcher (github.com)" }).click();
  await page.waitForFunction(() => window.calls.some((c) => c.command === "plugin:opener|open_url"));
  assert.deepEqual(await page.evaluate(() => window.calls.find((c) => c.command === "plugin:opener|open_url").args), { url: "https://github.com/spocky/miproja1/releases" });
});

test("the no-Home-screen warning stays visible; routine launcher notes are in help", async (t) => {
  const page = await open(t, { launchers: [stock(true)], current: STOCK });
  const warning = page.getByText(/leaves the TV with no\s+home screen/);
  await warning.waitFor();
  assert.equal(await warning.evaluate((el) => !!el.closest("details")), false);
  const routine = page.getByText(/Changing the launcher is reversible/);
  assert.equal(await routine.isVisible(), false);
  const summary = page.getByRole("button", { name: "About changing launchers", exact: true });
  await summary.focus();
  await page.keyboard.press("Enter");
  await routine.waitFor();
  assert.match(await routine.innerText(), /never re-enables or reinstalls anything/);
});

test("stock takeover dialog keeps its three choices on screen while its text scrolls", async (t) => {
  const page = await open(t, { launchers: [stock(true), wraith(true)], current: PROJECTIVY });
  await page.getByRole("button", { name: /Advanced: set another app as Home/ }).click();
  await page.getByRole("button", { name: "Choose an app" }).click();
  await page.getByRole("button", { name: /Choose Projectivy/ }).click();
  await page.setViewportSize({ width: 275, height: 380 });
  await page.getByRole("button", { name: /Disable stock launcher/ }).click();
  const dialog = page.getByRole("alertdialog", { name: "Confirm disabling the stock launcher" });
  await dialog.waitFor();
  for (const name of ["Save snapshot first", "Disable stock launcher", "Cancel"]) {
    const visible = await dialog.getByRole("button", { name, exact: true }).evaluate((el) => {
      const r = el.getBoundingClientRect();
      return r.top >= 0 && r.bottom <= innerHeight;
    });
    assert.equal(visible, true, name);
  }
  assert.equal(await dialog.locator(".dialog-body").evaluate((el) => el.scrollHeight > el.clientHeight), true);
  assert.equal(await count(page, "disable_stock_launcher"), 0);
});

test("the Setup Wraith confirm keeps setup and factory-reset consequences in short sentences", async t => {
  const page = await open(t, { launchers: [stock(false), wraith(true), row(PROJECTIVY)], current: PROJECTIVY });
  await page.locator('.launcher-row', { hasText: 'Setup Wraith' }).getByRole('button', { name: 'Disable', exact: true }).click();
  const dialog = page.getByRole('dialog', { name: 'Disable Setup Wraith?', exact: true });
  assert.equal((await dialog.locator('.dialog-message').innerText()).trim(), 'Only needed if Home keeps landing on a setup screen. Android TV needs it for first-time setup, so re-enable it here before a factory reset.');
  await dialog.getByRole('button', { name: 'Cancel', exact: true }).click();
  await page.getByRole('button', { name: 'About changing launchers' }).click();
  const help = page.getByRole('dialog', { name: 'About changing launchers' });
  await help.getByText(/Setup Wraith is Google TV's setup wizard, not a launcher/).waitFor();
  await help.getByText(/Disable it only if the Home\s+button keeps opening a setup screen/).waitFor();
  assert.equal(await count(page, 'disable_setup_helper'), 0);
});

test("Fire OS hides stock disable and Play Store, verifies APK install, asks accessibility consent, and supports undo", async (t) => {
  const AMAZON_STOCK = "com.amazon.tv.launcher";
  const PROJECTIVY_FIRE = {
    accessibility_service:
      "com.spocky.projengmenu/com.spocky.projengmenu.services.ProjectivyAccessibilityService",
    apk_signer_sha256: ["f6697bf4082ee97511e4de07863193884a015b7ab5860430321bda1042b0aadd"],
    release_url: "https://github.com/spocky/miproja1/releases",
  };
  const page = await open(t, {
    launchers: [
      row(AMAZON_STOCK, { stock: true, enabled: true, entry: { name: "Amazon TV Launcher (Stock)" } }),
      row(PROJECTIVY, {
        installed: false,
        enabled: false,
        entry: { name: "Projectivy Launcher", fire_os: PROJECTIVY_FIRE },
      }),
      row(FLAUNCHER, { installed: false, enabled: false, entry: { name: "FLauncher" } }),
    ],
    current: AMAZON_STOCK,
    fireOs: {
      fire_os: "fire_os",
      active_launcher: null,
      registered_launchers: [],
      restore_pending_launchers: [],
      accessibility_enabled: false,
      enabled_services: [],
      settings_readable: true,
      services_readable: true,
      enabled_readable: true,
    },
  });

  // Never offers Play Store Install, Disable stock launcher, or Advanced home picker on Fire OS.
  await page.getByText(/Fire OS keeps Amazon's launcher enabled/).waitFor();
  assert.equal(await page.getByRole("button", { name: /^Disable/ }).count(), 0);
  assert.equal(await page.getByRole("button", { name: /Advanced: set another app as Home/ }).count(), 0);
  assert.equal(await page.getByRole("button", { name: /^Install$/ }).count(), 0);

  // Get APK opens the developer release page in the browser (no in-app APK download).
  await page.getByRole("button", { name: /Get APK from developer release page/ }).click();
  await page.waitForFunction(() => window.calls.some((c) => c.command === "plugin:opener|open_url"));
  assert.deepEqual(
    await page.evaluate(() => window.calls.find((c) => c.command === "plugin:opener|open_url").args),
    { url: PROJECTIVY_FIRE.release_url },
  );

  // Install APK picks a file and invokes install_verified_launcher_apk.
  await page.evaluate(() => {
    window.handlers.import_pick = () => ({
      status: "picked",
      batch: "batch-1",
      files: [{ name: "Projectivy.apk", size_bytes: 12_000_000 }],
    });
    window.handlers.install_verified_launcher_apk = () => {
      window.launchers[1].installed = true;
      window.launchers[1].enabled = true;
      return { ok: true, message: "Success", hint: null };
    };
    window.handlers.enable_fire_os_launcher = () => {
      window.fireOs = {
        fire_os: "fire_os",
        active_launcher: "com.spocky.projengmenu",
        registered_launchers: ["com.spocky.projengmenu"],
        restore_pending_launchers: [],
        accessibility_enabled: true,
        enabled_services: [
          "com.spocky.projengmenu/com.spocky.projengmenu.services.ProjectivyAccessibilityService",
        ],
        settings_readable: true,
        services_readable: true,
        enabled_readable: true,
      };
      return { ok: true, message: "Enabled.", active_launcher: "com.spocky.projengmenu", accessibility_enabled: true, enabled_services: window.fireOs.enabled_services, diagnostics: [] };
    };
    window.handlers.disable_fire_os_launcher = () => {
      window.fireOs = {
        fire_os: "fire_os",
        active_launcher: null,
        registered_launchers: [],
        restore_pending_launchers: [],
        accessibility_enabled: false,
        enabled_services: [],
        settings_readable: true,
        services_readable: true,
        enabled_readable: true,
      };
      return { ok: true, message: "Turned off.", active_launcher: null, accessibility_enabled: false, enabled_services: [], diagnostics: [] };
    };
  });

  const projectivyRow = page.locator(".launcher-row", { hasText: "Projectivy Launcher" });
  const turnOn = projectivyRow.getByRole("button", { name: /^Turn on/ });
  await page.getByRole("button", { name: /Install APK/ }).click();
  await turnOn.waitFor();
  assert.deepEqual(
    await page.evaluate(() => window.calls.find((c) => c.command === "import_pick").args),
    { purpose: "launcher_apk" },
  );
  assert.equal(await count(page, "install_verified_launcher_apk"), 1);

  // Turn on opens explicit accessibility consent confirmation before enabling.
  await turnOn.click();
  const dialog = page.getByRole("dialog", { name: "Turn on Projectivy Launcher?" });
  await dialog.waitFor();
  assert.match(
    await dialog.locator(".dialog-message").innerText(),
    /accessibility service can see what's on the TV screen.*Amazon's home screen appears/s,
  );
  assert.equal(await count(page, "enable_fire_os_launcher"), 0);

  await dialog.getByRole("button", { name: "Turn on", exact: true }).click();
  await page.getByRole("button", { name: "Turn off", exact: true }).waitFor();
  assert.equal(await count(page, "enable_fire_os_launcher"), 1);

  // Turn off invokes disable_fire_os_launcher (undo) and never touches Amazon's stock launcher.
  await page.getByRole("button", { name: "Turn off", exact: true }).click();
  await turnOn.waitFor();
  assert.equal(await count(page, "disable_fire_os_launcher"), 1);
  assert.equal(await count(page, "disable_stock_launcher"), 0);
  assert.equal(await count(page, "disable_launcher"), 0);
});

test("Fire OS with unreadable accessibility settings marks nothing active and keeps the free Turn off", async (t) => {
  const AMAZON_STOCK = "com.amazon.tv.launcher";
  const PROJECTIVY_FIRE = {
    accessibility_service:
      "com.spocky.projengmenu/com.spocky.projengmenu.services.ProjectivyAccessibilityService",
    apk_signer_sha256: ["f6697bf4082ee97511e4de07863193884a015b7ab5860430321bda1042b0aadd"],
    release_url: "https://github.com/spocky/miproja1/releases",
  };
  const page = await open(t, {
    launchers: [
      row(AMAZON_STOCK, { stock: true, enabled: true, entry: { name: "Amazon TV Launcher (Stock)" } }),
      row(PROJECTIVY, { entry: { name: "Projectivy Launcher", fire_os: PROJECTIVY_FIRE } }),
    ],
    current: AMAZON_STOCK,
    fireOs: {
      fire_os: "fire_os",
      active_launcher: null,
      registered_launchers: [],
      restore_pending_launchers: [],
      accessibility_enabled: null,
      enabled_services: [],
      settings_readable: false,
      services_readable: false,
      enabled_readable: false,
    },
  });
  await page.evaluate(() => { window.session.entitlement = "free"; });

  await page.getByText("Couldn't read the accessibility settings").waitFor();
  assert.equal(await page.locator(".launcher-row.active").count(), 0, "no launcher is marked active");
  assert.equal(await page.locator(".l-active-tag", { hasText: "Active" }).count(), 0);
  const projectivyRow = page.locator(".launcher-row", { hasText: "Projectivy Launcher" });
  assert.equal(await projectivyRow.getByRole("button", { name: "Turn off", exact: true }).count(), 1);
  assert.equal(await projectivyRow.getByRole("button", { name: /^Turn on/ }).count(), 0);
  assert.equal(await page.locator(".pro-badge").count(), 0, "no Pro offer in place of the free undo");

  // Turn off still works from the unknown state.
  await page.evaluate(() => {
    window.handlers.disable_fire_os_launcher = () => ({
      ok: true,
      message: "Turned off.",
      active_launcher: null,
      accessibility_enabled: false,
      enabled_services: [],
      diagnostics: [],
    });
  });
  await projectivyRow.getByRole("button", { name: "Turn off", exact: true }).click();
  await page.waitForFunction(() => window.calls.some((c) => c.command === "disable_fire_os_launcher"));

  // Retry reads again and shows the real state.
  await page.evaluate(() => {
    window.fireOs = {
      fire_os: "fire_os",
      active_launcher: null,
      registered_launchers: [],
      restore_pending_launchers: [],
      accessibility_enabled: false,
      enabled_services: [],
      settings_readable: true,
      services_readable: true,
      enabled_readable: true,
    };
  });
  await page.getByRole("button", { name: "Retry", exact: true }).click();
  await projectivyRow.getByRole("button", { name: /^Turn on/ }).waitFor();
  assert.equal(await page.locator(".launcher-row.active", { hasText: "Amazon TV Launcher" }).count(), 1);
});

test("Fire OS keeps free Turn off for registered-but-inactive, Finish undo for restore-pending, paywalls Free users before consent, and pauses switching on unknown verdict", async (t) => {
  const AMAZON_STOCK = "com.amazon.tv.launcher";
  const PROJECTIVY_FIRE = {
    accessibility_service:
      "com.spocky.projengmenu/com.spocky.projengmenu.services.ProjectivyAccessibilityService",
    apk_signer_sha256: ["f6697bf4082ee97511e4de07863193884a015b7ab5860430321bda1042b0aadd"],
    release_url: "https://github.com/spocky/miproja1/releases",
  };

  // 1. Registered but inactive: Free user gets free Turn off AND hitting Turn on opens paywall before consent.
  {
    const page = await open(t, {
      launchers: [
        row(AMAZON_STOCK, { stock: true, enabled: true, entry: { name: "Amazon TV Launcher (Stock)" } }),
        row(PROJECTIVY, { entry: { name: "Projectivy Launcher", fire_os: PROJECTIVY_FIRE } }),
      ],
      current: AMAZON_STOCK,
      fireOs: {
        fire_os: "fire_os",
        active_launcher: null,
        registered_launchers: [PROJECTIVY],
        restore_pending_launchers: [],
        accessibility_enabled: false,
        enabled_services: [PROJECTIVY_FIRE.accessibility_service],
        settings_readable: true,
        services_readable: true,
        enabled_readable: true,
      },
    });
    await page.evaluate(() => { window.session.entitlement = "free"; });
    const projectivyRow = page.locator(".launcher-row", { hasText: "Projectivy Launcher" });
    await projectivyRow.getByText("Service registered · not active").waitFor();
    assert.equal(await projectivyRow.getByRole("button", { name: "Turn off", exact: true }).count(), 1);
    await projectivyRow.getByRole("button", { name: /^Turn on/ }).click();
    await page.getByRole("heading", { name: "Unlock ATV Optimizer Pro" }).waitFor();
    assert.equal(await page.getByRole("dialog", { name: "Turn on Projectivy Launcher?" }).count(), 0);
  }

  // 2. Restore pending: Finish undo invokes free disable_fire_os_launcher.
  {
    const page = await open(t, {
      launchers: [
        row(AMAZON_STOCK, { stock: true, enabled: true, entry: { name: "Amazon TV Launcher (Stock)" } }),
        row(PROJECTIVY, { entry: { name: "Projectivy Launcher", fire_os: PROJECTIVY_FIRE } }),
      ],
      current: AMAZON_STOCK,
      fireOs: {
        fire_os: "fire_os",
        active_launcher: null,
        registered_launchers: [],
        restore_pending_launchers: [PROJECTIVY],
        accessibility_enabled: true,
        enabled_services: [],
        settings_readable: true,
        services_readable: true,
        enabled_readable: true,
      },
    });
    await page.evaluate(() => {
      window.session.entitlement = "free";
      window.handlers.disable_fire_os_launcher = () => ({
        ok: true,
        message: "Restored accessibility_enabled to off.",
        active_launcher: null,
        accessibility_enabled: false,
        enabled_services: [],
        diagnostics: [],
      });
    });
    await page.getByRole("button", { name: "Finish undo", exact: true }).click();
    await page.waitForFunction(() => window.calls.some((c) => c.command === "disable_fire_os_launcher"));
  }

  // 3. Unknown Fire OS verdict: Retry banner shown, Play Store / Set default / Disable / Advanced hidden.
  {
    const page = await open(t, {
      launchers: [
        row(AMAZON_STOCK, { stock: true, enabled: true, entry: { name: "Amazon TV Launcher (Stock)" } }),
        row(FLAUNCHER, { installed: false, enabled: false, entry: { name: "FLauncher" } }),
      ],
      current: AMAZON_STOCK,
      fireOs: {
        fire_os: "unknown",
        active_launcher: null,
        registered_launchers: [],
        restore_pending_launchers: [],
        accessibility_enabled: null,
        enabled_services: [],
        settings_readable: false,
        services_readable: false,
        enabled_readable: false,
      },
    });
    await page.getByText("Couldn't check for Fire OS").waitFor();
    assert.equal(await page.getByRole("button", { name: /^Install$/ }).count(), 0);
    assert.equal(await page.getByRole("button", { name: /^Disable$/ }).count(), 0);
    assert.equal(await page.getByRole("button", { name: /Advanced: set another app as Home/ }).count(), 0);
  }
});

test("opening the Play Store shows a modal popover with Check now and Done", async (t) => {
  const page = await open(t, {
    launchers: [stock(true), row(FLAUNCHER, { installed: false, enabled: false, entry: { name: "FLauncher" } })],
    current: STOCK,
  });
  await page.evaluate(() => {
    window.handlers.open_play_store = () => ({ ok: true, message: "Opened." });
  });
  await page.locator(".launcher-row", { hasText: "FLauncher" }).getByRole("button", { name: /Install/ }).click();
  const dialog = page.getByRole("dialog", { name: "Install launcher from Play Store" });
  await dialog.waitFor();
  await dialog.getByText(/Opened the Play Store on the TV\. Confirm the install there/).waitFor();
  await dialog.getByRole("button", { name: "Check now", exact: true }).click();
  await dialog.waitFor();
  await dialog.getByRole("button", { name: "Done", exact: true }).click();
  await dialog.waitFor({ state: "detached" });
});

test("setting a custom launcher always prompts to disable stock with launcher-settings tip", async (t) => {
  const page = await open(t, {
    launchers: [stock(true), row(PROJECTIVY, { installed: true, enabled: true, entry: { name: "Projectivy Launcher" } })],
    current: STOCK,
  });
  await page.evaluate(() => {
    window.handlers.set_default_launcher = () => {
      window.current = "com.spocky.projengmenu";
      return {
        ok: true,
        strategy: "role_holder",
        current_launcher: "com.spocky.projengmenu",
        last_error: null,
        stock_takeover_available: false,
      };
    };
    window.handlers.disable_launcher = ({ package: pkg }) => {
      window.launchers = window.launchers.map((l) => (l.entry.package === pkg ? { ...l, enabled: false } : l));
      return { ok: true, message: "Disabled stock." };
    };
  });
  await page.locator(".launcher-row", { hasText: "Projectivy Launcher" }).getByRole("button", { name: /Set default/ }).click();
  const dialog = page.getByRole("dialog", { name: "Disable the stock launcher?" });
  await dialog.waitFor();
  await dialog.getByText(/Projectivy Launcher › Settings › General › Override current launcher/).waitFor();
  await dialog.getByRole("button", { name: "Disable stock launcher", exact: true }).click();
  await page.waitForFunction(() => window.calls.some((c) => c.command === "disable_launcher"));
  assert.equal(
    (await page.evaluate(() => window.calls.find((c) => c.command === "disable_launcher")?.args?.package)),
    STOCK,
  );
});

async function switchToProjectivy(t) {
  const page = await open(t, {
    launchers: [
      stock(true),
      wraith(true),
      row(PROJECTIVY, { entry: { name: "Projectivy Launcher" } }),
      row(FLAUNCHER, { entry: { name: "FLauncher" } }),
    ],
    current: STOCK,
  });
  await page.evaluate((projectivy) => {
    window.handlers.set_default_launcher = () => {
      window.current = projectivy;
      return { ok: true, strategy: "role_holder", current_launcher: projectivy, last_error: null, stock_takeover_available: false };
    };
    window.handlers.disable_launcher = () => ({ ok: true, message: "Disabled stock." });
  }, PROJECTIVY);
  await page.locator(".launcher-row", { hasText: "Projectivy Launcher" }).getByRole("button", { name: /Set default/ }).click();
  const dialog = page.getByRole("dialog", { name: "Disable the stock launcher?" });
  await dialog.waitFor();
  return { page, dialog };
}

test("the prompt after a switch says that Setup Wraith is disabled too", async (t) => {
  const { dialog } = await switchToProjectivy(t);
  await dialog.getByText(/Also disables Google TV's setup helper \(Setup Wraith\)/).waitFor();
});

test("the prompt after a switch disables nothing when the Home app changed while it was open", async (t) => {
  const { page, dialog } = await switchToProjectivy(t);
  await page.evaluate((flauncher) => (window.current = flauncher), FLAUNCHER);
  await dialog.getByRole("button", { name: "Disable stock launcher", exact: true }).click();
  await page.getByText(/Couldn't confirm that Projectivy Launcher is still the Home app\. Nothing was disabled\./).first().waitFor();
  assert.equal(await page.evaluate(() => window.calls.filter((c) => c.command === "disable_launcher").length), 0);
});

test("a slow Play Store check for one launcher leaves the next launcher's dialog open", async (t) => {
  const absent = { installed: false, enabled: false };
  const page = await open(t, {
    launchers: [
      stock(true),
      row(PROJECTIVY, { ...absent, entry: { name: "Projectivy Launcher" } }),
      row(FLAUNCHER, { ...absent, entry: { name: "FLauncher" } }),
    ],
    current: STOCK,
  });
  await page.evaluate(() => {
    window.handlers.open_play_store = () => ({ ok: true, message: "Opened." });
  });
  const install = (name) =>
    page.locator(".launcher-row", { hasText: name }).getByRole("button", { name: /Install/ }).click();
  const dialog = page.getByRole("dialog", { name: "Install launcher from Play Store" });
  await install("Projectivy Launcher");
  await dialog.waitFor();
  await page.evaluate((projectivy) => {
    window.handlers.list_launchers = () =>
      new Promise((resolve) => {
        window.finishCheck = () =>
          resolve(window.launchers.map((l) => (l.entry.package === projectivy ? { ...l, installed: true, enabled: true } : l)));
      });
  }, PROJECTIVY);
  await dialog.getByRole("button", { name: "Check now", exact: true }).click();
  await page.waitForFunction(() => window.finishCheck);
  await dialog.getByRole("button", { name: "Done", exact: true }).click();
  await install("FLauncher");
  await dialog.getByText("Install FLauncher on your TV").waitFor();
  await page.evaluate(() => window.finishCheck());
  await page.locator(".launcher-row", { hasText: "Projectivy Launcher" }).getByText("Installed", { exact: true }).waitFor();
  assert.equal(await dialog.count(), 1);
});
