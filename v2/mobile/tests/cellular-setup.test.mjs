// Mobile data alone: the setup screens warn (without blocking anything) only
// when the phone reports cellular_only, and Buy Pro / Restore purchases are
// reachable before any TV is paired and after a saved TV doesn't answer.
// SIMULATED: a stubbed backend in the browser. Phone networks come from the
// `phone_network` command and the watcher's push (phoneNetwork.report); Google
// Play billing is mocked. No phone, TV or Play checkout is involved.
import assert from "node:assert/strict";
import { mkdir } from "node:fs/promises";
import { after, before, test } from "node:test";
import { chromium } from "playwright";
import { startViteServer } from "./helpers/vite-harness.mjs";

const evidence = process.env.MOBILE_CELLULAR_EVIDENCE;
let server, browser, origin;
before(async () => {
  ({ server, origin } = await startViteServer());
  browser = await chromium.launch({ headless: true });
  if (evidence) await mkdir(evidence, { recursive: true });
});
after(async () => {
  await browser?.close();
  await server?.close();
});

function installBackend(options) {
  localStorage.clear();
  localStorage.setItem("atv.autoConnect.v1", options.autoConnect ? "1" : "0");
  if (options.savedDevices) localStorage.setItem("atv.savedDevices.v1", JSON.stringify(options.savedDevices));
  window.calls = [];
  window.phone = { state: options.network ?? "local", fail: false };
  window.tvReachable = options.tvReachable ?? false;
  window.billingState = "not_owned";
  const billingStatus = () => {
    const owned = window.billingState === "owned";
    return {
      entitlement: owned ? "pro" : "free",
      sources: owned ? ["play"] : [],
      distribution: options.sideload ? "sideload" : "play",
      license_key_entry: !!options.sideload,
      available: !options.sideload,
      play: options.sideload
        ? { state: "unavailable", reason: "Purchases aren't available in this build of the app." }
        : owned
        ? { state: "owned", acknowledged: true, verified_at_ms: Date.now(), cached: false }
        : { state: "not_owned" },
      offer: { product_id: "atvopt_pro", formatted_price: "$1.00", title: "Pro", name: "Pro", description: "" },
      tips_available: false,
      tip_offers: [],
      tip_pending: false,
      ack_pending: false,
      product_id: "atvopt_pro",
    };
  };
  window.__TAURI_INTERNALS__ = {
    invoke: async (command, args) => {
      window.calls.push({ command, args });
      switch (command) {
        case "phone_network":
          if (window.phone.fail) throw "plugin unavailable";
          return { state: window.phone.state };
        case "telemetry_settings":
          return { enabled: false, available: true, notice_seen: true, support_id: null };
        case "get_entitlement":
          return window.billingState === "owned" ? "pro" : "free";
        case "billing_status":
        case "billing_refresh":
          return billingStatus();
        case "billing_purchase":
          window.billingState = "owned";
          return { outcome: "purchased", message: "Pro unlocked. Thank you!", status: billingStatus() };
        case "license_info":
          return null;
        case "wireless_discover":
          return { devices: [], message: "" };
        case "wireless_connect":
          if (window.tvReachable === "hang") return new Promise(() => {});
          return window.tvReachable
            ? { ok: true, message: "Connected." }
            : { ok: false, message: "Connection timed out: the TV didn't answer." };
        case "wireless_status":
          return { connected: false };
        case "list_devices":
          return [];
        default:
          return null;
      }
    },
  };
}

const SAVED_TV = [{ host: "192.168.1.42", connectPort: 5555, name: "Living Room", deviceType: "shield", hardwareId: "hw-a", lastUsed: "2026-11-30T00:00:00.000Z" }];

async function open(t, options = {}) {
  const page = await browser.newPage({ viewport: { width: options.width ?? 384, height: 812 }, isMobile: true, hasTouch: true });
  t.after(() => page.close());
  const errors = [];
  page.on("pageerror", (error) => errors.push(error.message));
  t.after(() => assert.deepEqual(errors, [], "no page errors"));
  await page.addInitScript(installBackend, options);
  await page.goto(origin);
  await page.evaluate(async () => {
    window.phoneNetwork = (await import("/src/lib/phoneNetwork.svelte.ts")).phoneNetwork;
    window.router = (await import("/src/lib/router.svelte.ts")).router;
  });
  return page;
}

const notice = (page) => page.locator("[data-cellular-notice]");
const calls = (page, name) => page.evaluate((name) => window.calls.filter((c) => c.command === name), name);
const resume = (page) => page.evaluate(() => document.dispatchEvent(new Event("visibilitychange")));
const shot = async (page, name) => evidence && page.screenshot({ path: `${evidence}/${name}.png`, fullPage: true });

test("clean install on mobile data alone: warning on Find your TV, scan and manual entry still work", async (t) => {
  const page = await open(t, { network: "cellular_only" });
  await page.getByRole("heading", { name: "Find your TV" }).waitFor();
  await notice(page).waitFor();
  assert.match(await notice(page).innerText(), /mobile data only.*same Wi-Fi, or to another local network/s);
  assert.equal(await notice(page).getAttribute("role"), "status", "announced, not an alert dialog");
  await shot(page, "01-find-tv-cellular-only");

  const scan = page.getByRole("button", { name: "Scan network" });
  assert.ok(await scan.isEnabled(), "scan is not blocked");
  await scan.click();
  await page.getByText("No TVs found").waitFor();
  assert.equal((await calls(page, "wireless_discover")).length, 1);

  await page.getByRole("button", { name: "Enter IP address manually" }).click();
  await page.getByRole("textbox", { name: "TV IP address" }).fill("10.8.0.5");
  const manual = page.getByRole("button", { name: "Connect (no code)" });
  assert.ok(await manual.isEnabled(), "manual connection is not blocked");
  await manual.click();
  await page.getByRole("heading", { name: "Couldn't connect" }).waitFor();
  assert.equal(await notice(page).count(), 1, "still shown while connecting fails");
  assert.equal(await notice(page).evaluate((el) => getComputedStyle(el).textAlign), "left", "a card, not centered text");
  assert.equal((await calls(page, "wireless_connect"))[0].args.host, "10.8.0.5");
  await shot(page, "02-connect-failed-cellular-only");
});

test("Wi-Fi (with or without mobile data), VPN, offline, unknown and unreadable never warn", async (t) => {
  const page = await open(t, { network: "local" });
  await page.getByRole("heading", { name: "Find your TV" }).waitFor();
  for (const state of ["local", "other", "offline", "unknown", "wifi", null]) {
    await page.evaluate((state) => { window.phone.state = state; }, state);
    await resume(page);
    await page.waitForFunction((n) => window.calls.filter((c) => c.command === "phone_network").length >= n,
      (await calls(page, "phone_network")).length);
    await page.waitForTimeout(50);
    assert.equal(await notice(page).count(), 0, `no warning for ${state}`);
  }
  await page.evaluate(() => { window.phone.state = "cellular_only"; });
  await resume(page);
  await notice(page).waitFor();
  await page.evaluate(() => { window.phone.fail = true; });
  await resume(page);
  await notice(page).waitFor({ state: "detached" });
});

test("the watcher's push: cellular-only settles before showing, Wi-Fi back clears it at once", async (t) => {
  const page = await open(t, { network: "local" });
  await page.getByRole("heading", { name: "Find your TV" }).waitFor();
  await page.evaluate(() => window.phoneNetwork.report("cellular_only"));
  await page.waitForTimeout(500);
  assert.equal(await notice(page).count(), 0, "a handover blip is not shown");
  await page.evaluate(() => window.phoneNetwork.report("local"));
  await page.waitForTimeout(2300);
  assert.equal(await notice(page).count(), 0, "the blip was superseded by Wi-Fi");

  await page.evaluate(() => window.phoneNetwork.report("cellular_only"));
  await notice(page).waitFor({ timeout: 4000 });
  await page.evaluate(() => window.phoneNetwork.report("local"));
  assert.equal(await notice(page).count(), 0, "back on Wi-Fi clears without waiting");
  await page.evaluate(() => window.phoneNetwork.report("garbage"));
  assert.equal(await page.evaluate(() => window.phoneNetwork.state), "unknown");
});

test("saved TV that doesn't answer: warning on reconnect, Buy Pro and Restore reachable, Back closes the sheet", async (t) => {
  const page = await open(t, { network: "cellular_only", savedDevices: SAVED_TV, autoConnect: true });
  await page.getByRole("heading", { name: "Couldn't reconnect" }).waitFor();
  await notice(page).waitFor();
  await shot(page, "03-reconnect-failed-cellular-only");

  await page.getByRole("button", { name: "Buy Pro or restore a purchase" }).click();
  const sheet = page.getByRole("dialog", { name: "ATV Optimizer Pro" });
  await sheet.waitFor();
  assert.equal(await sheet.locator("[data-cellular-notice]").count(), 0, "no network warning in billing");
  if (evidence) await page.waitForTimeout(500);
  await shot(page, "04-paywall-from-reconnect");
  const refreshes = (await calls(page, "billing_refresh")).length;
  await sheet.getByRole("button", { name: "Restore purchases" }).click();
  await sheet.getByText("No Pro purchase found").waitFor();
  const restore = (await calls(page, "billing_refresh")).slice(refreshes);
  assert.ok(restore.some((c) => c.args?.force === true), "Restore forces a Play check");

  await page.evaluate(() => history.back());
  await sheet.waitFor({ state: "detached" });
  assert.equal(await page.evaluate(() => window.router.current), "onboarding", "Back closed only the sheet");
  await page.getByRole("heading", { name: "Couldn't reconnect" }).waitFor();
  assert.ok(!(await calls(page, "wireless_connect")).some((c) => c.args?.host !== "192.168.1.42"), "no TV command but the user's reconnect");
});

test("before any pairing: Buy Pro completes (mocked Play) with no TV and no TV command", async (t) => {
  const page = await open(t, { network: "local" });
  await page.getByRole("heading", { name: "Find your TV" }).waitFor();
  await page.getByRole("button", { name: "Buy Pro or restore a purchase" }).click();
  const sheet = page.getByRole("dialog", { name: "ATV Optimizer Pro" });
  await sheet.getByRole("button", { name: "Buy Pro · $1.00" }).click();
  await sheet.waitFor({ state: "detached" });
  await page.getByRole("button", { name: "Pro is active" }).waitFor();
  assert.equal((await calls(page, "billing_purchase")).length, 1);
  const tvCommands = (await page.evaluate(() => window.calls.map((c) => c.command)))
    .filter((c) => /^wireless_(connect|pair)$|^run_shell$|^disable_|uninstall|install/.test(c));
  assert.deepEqual(tvCommands, [], "billing never reaches the TV");
  await shot(page, "05-pro-active-before-pairing");
});

test("sideload build: setup's sheet leaves the license key for later instead of opening More", async (t) => {
  const page = await open(t, { network: "local", sideload: true });
  await page.getByRole("button", { name: "Buy Pro or restore a purchase" }).click();
  const sheet = page.getByRole("dialog", { name: "ATV Optimizer Pro" });
  await sheet.getByText("Enter it in More once a TV is connected").waitFor();
  assert.equal(await sheet.getByRole("button", { name: "Enter license key" }).count(), 0, "More's tabs lead to TV screens");
  await sheet.getByRole("button", { name: "Not now" }).click();
  await sheet.waitFor({ state: "detached" });
  assert.deepEqual(await page.evaluate(() => window.router.stack), ["onboarding"]);
});

test("a hotspot started without a network callback clears the warning on the next re-check", async (t) => {
  const page = await open(t, { network: "cellular_only" });
  await notice(page).waitFor();
  await page.evaluate(() => { window.phone.state = "unknown"; });
  await notice(page).waitFor({ state: "detached", timeout: 13000 });
});

test("stopping that hotspot without a network callback brings the warning back on the next re-check", async (t) => {
  const page = await open(t, { network: "unknown" });
  await page.getByRole("heading", { name: "Find your TV" }).waitFor();
  assert.equal(await notice(page).count(), 0);
  await page.evaluate(() => { window.phone.state = "cellular_only"; });
  await notice(page).waitFor({ timeout: 13500 });
});

test("a fresh read mid-handover settles before warning", async (t) => {
  const page = await open(t, { network: "local" });
  await page.getByRole("heading", { name: "Find your TV" }).waitFor();
  await page.evaluate(() => { window.phone.state = "cellular_only"; });
  await page.getByRole("button", { name: "Scan network" }).click();
  await page.waitForTimeout(600);
  assert.equal(await notice(page).count(), 0, "not shown at once");
  await page.evaluate(() => { window.phone.state = "local"; });
  await resume(page);
  await page.waitForTimeout(2200);
  assert.equal(await notice(page).count(), 0, "Wi-Fi came back first");
});

test("pairing screen warns too; back on Wi-Fi clears it", async (t) => {
  const page = await open(t, { network: "cellular_only" });
  await page.getByRole("button", { name: "Enter IP address manually" }).click();
  await page.getByRole("textbox", { name: "TV IP address" }).fill("192.168.1.77");
  await page.getByRole("spinbutton", { name: "Pairing port" }).fill("37000");
  await page.getByRole("button", { name: "Pair with code" }).click();
  await page.getByRole("heading", { name: "Enter pairing code" }).waitFor();
  await notice(page).waitFor();
  assert.equal(await page.getByRole("button", { name: "Buy Pro or restore a purchase" }).count(), 0, "not on the pairing step");
  await page.evaluate(() => { window.phone.state = "local"; });
  await resume(page);
  await notice(page).waitFor({ state: "detached" });
});

test("lost TV banner names mobile data; Devices warns too", async (t) => {
  const page = await open(t, { network: "cellular_only", tvReachable: true });
  await page.evaluate(async () => {
    const { session } = await import("/src/lib/session.svelte.ts");
    session.connectedDevice = { serial: "192.168.1.42:5555", name: "Living Room", model: "SHIELD", status: "device", connection: "network", device_type: "shield", properties: {} };
    session.host = "192.168.1.42";
    session.connectPort = 5555;
    session.liveness = "lost";
    window.router.reset("dashboard");
  });
  const banner = page.locator(".conn-banner.lost");
  await banner.waitFor();
  await banner.locator("[data-cellular-notice]").waitFor();
  assert.match(await banner.innerText(), /mobile data only/);
  await shot(page, "06-lost-banner-cellular-only");
  await page.evaluate(() => window.router.navigate("devices"));
  await page.locator(".devices-content [data-cellular-notice]").waitFor();
  await page.evaluate(() => window.phoneNetwork.report("local"));
  assert.equal(await notice(page).count(), 0);
});

test("fits a 320px screen at 200% text without sideways scroll", async (t) => {
  const page = await open(t, { network: "cellular_only", width: 320 });
  await page.evaluate(() => { document.documentElement.style.fontSize = "32px"; });
  await notice(page).waitFor();
  const overflow = await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth);
  assert.ok(overflow <= 0, `no horizontal overflow (${overflow}px)`);
  const pro = page.getByRole("button", { name: "Buy Pro or restore a purchase" });
  assert.ok((await pro.boundingBox()).height >= 44);
  await shot(page, "07-narrow-large-text");
});

// The radar's pulse rings stop at its edge, so at their widest they never cross
// the help link, the warning or the heading above, or the rows below.
async function ringsAtWidest(page) {
  return page.evaluate(() => {
    for (const a of document.getAnimations()) {
      if (a.animationName !== "radar") continue;
      const { delay, duration } = a.effect.getTiming();
      a.pause();
      a.currentTime = delay + duration - 1;
    }
    const box = (el) => el.getBoundingClientRect();
    return [...document.querySelectorAll(".radar")].map((radar) => {
      const r = box(radar);
      const spill = Math.max(0, ...[...radar.querySelectorAll(".ring")].flatMap((ring) => {
        const b = box(ring);
        return [r.top - b.top, b.bottom - r.bottom];
      }));
      const above = radar.previousElementSibling ? box(radar.previousElementSibling).bottom - r.top : -1;
      return { spill, above };
    });
  });
}

test("radar rings stay inside the radar: Find your TV, after a scan and while connecting", async (t) => {
  const page = await open(t, { network: "cellular_only" });
  await notice(page).waitFor();
  const check = async (where) => {
    for (const { spill, above } of await ringsAtWidest(page)) {
      assert.ok(spill <= 1, `${where}: rings spill ${spill.toFixed(1)}px past the radar`);
      assert.ok(above <= 0, `${where}: the element above overlaps the radar by ${above.toFixed(1)}px`);
    }
  };
  await check("Find your TV");
  await page.getByRole("button", { name: "Scan network" }).click();
  await page.getByText("No TVs found").waitFor();
  await page.waitForTimeout(300);
  await check("after a scan");
  await page.getByRole("button", { name: "Enter IP address manually" }).click();
  await page.getByRole("textbox", { name: "TV IP address" }).fill("10.8.0.5");
  await page.getByRole("button", { name: "Connect (no code)" }).click();
  await page.getByRole("heading", { name: "Couldn't connect" }).waitFor();
  await check("connecting");
});

test("setup cards don't touch, and the connecting column's callout is a left-aligned card", async (t) => {
  const page = await open(t, { network: "cellular_only", savedDevices: SAVED_TV });
  await page.getByRole("button", { name: /Living Room/ }).click();
  await page.getByRole("heading", { name: "Couldn't reconnect" }).waitFor();
  await notice(page).waitFor();
  const gaps = await page.evaluate(() => {
    const cards = [...document.querySelectorAll(".screen > :is(.callout, .devices, .error-notice)")];
    return cards.slice(1).map((card, i) => card.getBoundingClientRect().top - cards[i].getBoundingClientRect().bottom);
  });
  assert.ok(gaps.length >= 2, "warning, saved TVs and error");
  for (const gap of gaps) assert.ok(gap >= 8, `cards ${gap.toFixed(1)}px apart`);

  await page.getByRole("button", { name: "Scan for a different TV" }).click();
  await page.evaluate(() => { window.tvReachable = "hang"; });
  await page.getByRole("button", { name: "Enter IP address manually" }).click();
  await page.getByRole("textbox", { name: "TV IP address" }).fill("10.8.0.5");
  await page.getByRole("button", { name: "Connect (no code)" }).click();
  const tip = page.locator(".center > .callout.accent");
  await tip.waitFor();
  assert.equal(await tip.evaluate((el) => getComputedStyle(el).textAlign), "left");
});
