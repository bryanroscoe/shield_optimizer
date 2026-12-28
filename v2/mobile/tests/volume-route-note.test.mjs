// The note under the Remote's volume buttons when the streamer reports that HDMI-CEC
// volume control is off. ADB reads the setting, so it shows only while ADB is connected
// to the TV on screen, whichever transport sends the keys.
// SIMULATED: demo fixtures, no phone or TV.
import assert from "node:assert/strict";
import { mkdir } from "node:fs/promises";
import { after, before, test } from "node:test";
import { chromium } from "playwright";
import { startViteServer } from "./helpers/vite-harness.mjs";

process.env.VITE_DEMO = "1";
const evidence = process.env.MOBILE_VOLUME_NOTE_EVIDENCE;
const BLOCKED = { cec_volume_off: true, shield_setup: true };
const OK = { cec_volume_off: false, shield_setup: true };
let server, browser, origin;
before(async () => {
  ({ server, origin } = await startViteServer());
  browser = await chromium.launch();
  if (evidence) await mkdir(evidence, { recursive: true });
});
after(async () => { await browser?.close(); await server?.close(); });

async function open(t, answer, { width = 412, scale = 1, target = "adb", linked = true, setupFails = false, video = false } = {}) {
  const context = await browser.newContext({ viewport: { width, height: 915 }, isMobile: true, hasTouch: true,
    ...(video && evidence ? { recordVideo: { dir: `${evidence}/raw`, size: { width, height: 915 } } } : {}) });
  t.after(() => context.close());
  const page = await context.newPage();
  page.setDefaultTimeout(10000);
  const errors = [];
  page.on("pageerror", (e) => errors.push(e.message));
  t.after(() => assert.deepEqual(errors, []));
  await page.addInitScript(() => {
    localStorage.clear();
    localStorage.setItem("atv.autoConnect.v1", "0");
  });
  await page.goto(origin, { waitUntil: "networkidle" });
  await page.evaluate(async ({ answer, scale, target, linked, setupFails }) => {
    const { session } = await import("/src/lib/session.svelte.ts");
    const { remote2 } = await import("/src/lib/remote2.svelte.ts");
    const { router } = await import("/src/lib/router.svelte.ts");
    Object.assign(window, { session, remote2, calls: [], answer, held: [], hold: false });
    const invoke = window.__TAURI_INTERNALS__.invoke;
    window.__TAURI_INTERNALS__.invoke = async (command, args) => {
      window.calls.push({ command, args });
      if (command === "volume_route") {
        const now = window.answer;
        if (window.hold) await new Promise((resolve) => window.held.push(resolve));
        if (now === "error") throw new Error("SIMULATED read failed");
        return now;
      }
      if (command === "send_key" && window.holdKeys) await new Promise((resolve) => window.held.push(resolve));
      if (command === "open_volume_setup" && setupFails) {
        return { ok: false, transport: "shell", message: "Error: Activity class does not exist." };
      }
      return invoke(command, args);
    };
    await session.connect("192.168.1.42", 5555);
    if (target === "remote2") {
      const hardwareId = linked ? session.connectedDevice.properties.serial_number : "ANOTHER-TV";
      const tv = { id: "r2:tv", short: "4A91F2", name: "Paired TV", lastHost: "192.168.1.42", lastPort: 6466, model: "SHIELD Android TV",
        vendor: "NVIDIA", pairedAt: "2026-12-10T00:00:00Z", lastUsed: "2026-12-10T00:00:00Z",
        adbLink: { hardwareId, verifiedAt: "2026-12-10T00:00:00Z", method: "adb-loopback-cert" } };
      remote2.saved = [tv];
      remote2.status = { tvId: tv.id, generation: 1, liveness: "live", power: "on", volume: null, textField: null, currentApp: null, lastError: null };
      remote2.setTarget({ kind: "remote2", id: tv.id });
    }
    router.reset("remote");
    if (scale > 1) document.documentElement.style.fontSize = `${16 * scale}px`;
    const label = document.createElement("div");
    label.textContent = "SIMULATION · demo fixtures · no phone or TV";
    label.style.cssText = "position:fixed;inset:0 0 auto;z-index:99999;background:#182238;color:white;padding:4px;font:10px sans-serif;text-align:center";
    document.body.append(label);
  }, { answer, scale, target, linked, setupFails });
  await page.getByRole("button", { name: "Volume up" }).waitFor();
  return page;
}

const note = (page) => page.getByTestId("volume-route-note");
const calls = (page, command) => page.evaluate((c) => window.calls.filter((x) => x.command === c), command);
const waitForRead = (page, n = 1) => page.waitForFunction((n) => window.calls.filter((c) => c.command === "volume_route").length >= n, n);

for (const [width, scale] of [[412, 1], [320, 1], [320, 2]]) {
  test(`a positive reading shows the note, its setup button and help at ${width}px / ${scale * 100}% text`, async (t) => {
    const page = await open(t, BLOCKED, { width, scale, video: width === 412 });
    await note(page).getByText("Volume can't reach your TV.", { exact: true }).waitFor();
    const order = await page.evaluate(() => {
      const top = (s) => document.querySelector(s).getBoundingClientRect().top;
      return [top('[aria-label="Mute"]'), top('[data-testid="volume-route-note"]'), top('[aria-label="Keyboard input"]')];
    });
    assert.deepEqual([...order].sort((a, b) => a - b), order, "between the volume row and the row below it");
    const layout = await note(page).evaluate((el) => ({
      page: document.documentElement.scrollWidth <= innerWidth,
      clipped: [...el.querySelectorAll("p, button")].filter((n) => n.scrollWidth > n.clientWidth + 1).length,
      short: [...el.querySelectorAll("button")].filter((n) => n.getBoundingClientRect().height < 44).length,
    }));
    assert.deepEqual(layout, { page: true, clipped: 0, short: 0 });
    await note(page).scrollIntoViewIfNeeded();
    if (evidence) await page.screenshot({ path: `${evidence}/mobile-note-${width}-${scale * 100}.png` });

    await note(page).getByRole("button", { name: "Volume help" }).tap();
    const help = page.getByRole("dialog", { name: "Volume help" });
    await help.getByText(/HDMI-CEC volume control is off on this Shield/).waitFor();
    if (evidence) {
      await page.waitForTimeout(400);
      await page.screenshot({ path: `${evidence}/mobile-help-${width}-${scale * 100}.png` });
    }
    await help.getByRole("button", { name: "Done" }).tap();
    await help.waitFor({ state: "detached" });

    await note(page).getByRole("button", { name: "Volume setup" }).tap();
    await page.waitForFunction(() => window.calls.some((c) => c.command === "open_volume_setup"));
    assert.equal((await calls(page, "open_settings")).length, 0);

    await page.evaluate((ok) => (window.answer = ok), OK);
    await note(page).waitFor({ state: "detached" });
    if (evidence && width === 412) {
      await page.waitForTimeout(800);
      await page.screenshot({ path: `${evidence}/mobile-cleared-412.png` });
      const video = page.video();
      await page.context().close();
      await video.saveAs(`${evidence}/volume-note-mobile-simulated.webm`);
    }
  });
}

test("a streamer without the Shield's setup gets Open Settings and its own help", async (t) => {
  const page = await open(t, { cec_volume_off: true, shield_setup: false });
  await note(page).getByRole("button", { name: "Open Settings" }).tap();
  await page.waitForFunction(() => window.calls.some((c) => c.command === "open_settings"));
  assert.equal((await calls(page, "open_volume_setup")).length, 0);
  await note(page).getByRole("button", { name: "Volume help" }).tap();
  assert.doesNotMatch(await page.getByRole("dialog", { name: "Volume help" }).innerText(), /Shield/);
});

test("volume that works, an unknown answer and a failed read show nothing", async (t) => {
  for (const answer of [OK, null, "error"]) {
    const page = await open(t, answer);
    await waitForRead(page);
    await page.waitForTimeout(200);
    assert.equal(await note(page).count(), 0, JSON.stringify(answer));
    assert.equal((await calls(page, "volume_route")).length, 1, "read once per connection");
    await page.context().close();
  }
});

test("over the Wi-Fi remote the note needs ADB on the same TV", async (t) => {
  const linked = await open(t, BLOCKED, { target: "remote2" });
  await linked.locator('[data-testid="connection-pill"][data-connection="remote2"].live').waitFor();
  await note(linked).waitFor();

  const other = await open(t, BLOCKED, { target: "remote2", linked: false });
  await other.locator('[data-testid="connection-pill"][data-connection="remote2"].live').waitFor();
  await other.waitForTimeout(300);
  assert.equal(await note(other).count(), 0, "ADB is connected to a different TV");
  assert.equal((await calls(other, "volume_route")).length, 0, "and that TV isn't asked");
});

test("losing ADB hides the note, and only a new reading brings it back", async (t) => {
  const page = await open(t, BLOCKED);
  await note(page).waitFor();
  await page.evaluate(() => { window.hold = true; window.session.liveness = "lost"; });
  await note(page).waitFor({ state: "detached" });
  const reads = (await calls(page, "volume_route")).length;
  await page.evaluate(() => (window.session.liveness = "live"));
  await waitForRead(page, reads + 1);
  assert.equal(await note(page).count(), 0, "nothing is claimed until the TV answers again");
  await page.evaluate(() => { window.hold = false; window.held.forEach((resolve) => resolve()); });
  await note(page).waitFor();
});

test("a late answer from the previous TV or connection is dropped", async (t) => {
  const page = await open(t, OK);
  await waitForRead(page);
  for (const change of ["serial", "generation"]) {
    const reads = (await calls(page, "volume_route")).length;
    await page.evaluate(({ BLOCKED, change }) => {
      const { session } = window;
      window.held = [];
      window.hold = true;
      window.answer = BLOCKED;
      // Ask the first TV again and leave it unanswered.
      session.connectedDevice = { ...session.connectedDevice, serial: `192.168.1.50:${change === "serial" ? 5555 : 5556}` };
    }, { BLOCKED, change });
    await waitForRead(page, reads + 1);
    await page.evaluate(({ OK, change }) => {
      const { session } = window;
      window.answer = OK;
      window.hold = false;
      if (change === "serial") session.connectedDevice = { ...session.connectedDevice, serial: "192.168.1.51:5555" };
      else session.connectionGeneration += 1;
    }, { OK, change });
    await waitForRead(page, reads + 2);
    await page.evaluate(() => window.held.forEach((resolve) => resolve()));
    await page.waitForTimeout(200);
    assert.equal(await note(page).count(), 0, `${change} changed: the old answer isn't shown`);
  }
});

test("setup waits for the presses made before it, and is dropped if the TV changes or Remote closes first", async (t) => {
  const page = await open(t, BLOCKED);
  const setup = note(page).getByRole("button", { name: "Volume setup" });
  const pressThenSetup = async (presses) => {
    await page.evaluate(() => { window.holdKeys = true; window.held = []; });
    await page.getByRole("button", { name: "Mute", exact: true }).tap();
    await page.waitForFunction((n) => window.calls.filter((c) => c.command === "send_key").length === n, presses);
    await setup.tap();
    await page.waitForTimeout(200);
  };
  const release = () => page.evaluate(() => { window.holdKeys = false; window.held.forEach((resolve) => resolve()); });

  await pressThenSetup(1);
  assert.equal((await calls(page, "open_volume_setup")).length, 0, "the pending press goes first");
  await release();
  await page.waitForFunction(() => window.calls.some((c) => c.command === "open_volume_setup"));

  await page.waitForFunction(() => !document.querySelector(".volume-note-btn").disabled);
  await pressThenSetup(2);
  await page.evaluate(async () => (await import("/src/lib/router.svelte.ts")).router.navigate("dashboard"));
  await note(page).waitFor({ state: "detached" });
  await release();
  await page.waitForTimeout(300);
  assert.equal((await calls(page, "open_volume_setup")).length, 1, "never opened after leaving Remote");
  await page.evaluate(async () => (await import("/src/lib/router.svelte.ts")).router.navigate("remote"));
  await setup.waitFor();

  await pressThenSetup(3);
  await page.evaluate(() => { window.session.connectedDevice = { ...window.session.connectedDevice, serial: "192.168.1.51:5555" }; });
  await release();
  await page.waitForTimeout(300);
  assert.equal((await calls(page, "open_volume_setup")).length, 1, "never opened on the next TV");
});

test("a setup screen that won't open says so on the note", async (t) => {
  const page = await open(t, BLOCKED, { setupFails: true });
  await note(page).getByRole("button", { name: "Volume setup" }).tap();
  await note(page).getByText("Couldn't open Volume setup").waitFor();
});
