// Remote's experimental screen view: off by default, switched on in More ›
// Settings, then one screencap at a time while Remote is open and in front.
// SIMULATED: demo fixtures, no phone or TV. The phone app has one (dark) theme.
import assert from "node:assert/strict";
import { mkdir } from "node:fs/promises";
import { after, before, test } from "node:test";
import { chromium } from "playwright";
import { startViteServer } from "./helpers/vite-harness.mjs";

process.env.VITE_DEMO = "1";
const evidence = process.env.MOBILE_SCREEN_VIEW_EVIDENCE;
const KEY = "atv.remoteScreenView.v1";
let server, browser, origin;
before(async () => {
  ({ server, origin } = await startViteServer());
  browser = await chromium.launch();
  if (evidence) await mkdir(evidence, { recursive: true });
});
after(async () => { await browser?.close(); await server?.close(); });

async function open(t, { screen = "remote", on = false, width = 384 } = {}) {
  const context = await browser.newContext({ viewport: { width, height: 812 }, isMobile: true, hasTouch: true });
  const page = await context.newPage();
  page.setDefaultTimeout(10000);
  t.after(() => context.close());
  await page.addInitScript(({ on, KEY }) => {
    localStorage.clear();
    localStorage.setItem("atv.autoConnect.v1", "0");
    if (on) localStorage.setItem(KEY, "1");
  }, { on, KEY });
  await page.goto(origin, { waitUntil: "networkidle" });
  await page.evaluate(async (screen) => {
    const { session } = await import("/src/lib/session.svelte.ts");
    const { router } = await import("/src/lib/router.svelte.ts");
    window.router = router;
    const invoke = window.__TAURI_INTERNALS__.invoke;
    window.frames_ = { calls: 0, inFlight: 0, maxInFlight: 0, fail: false };
    window.__TAURI_INTERNALS__.invoke = async (command, args) => {
      if (command !== "capture_screen_frame") return invoke(command, args);
      const f = window.frames_;
      f.calls += 1;
      f.inFlight += 1;
      f.maxInFlight = Math.max(f.maxInFlight, f.inFlight);
      try {
        await new Promise((r) => setTimeout(r, 120));
        if (f.fail) throw new Error("SIMULATED screencap failed");
        return await invoke(command, args);
      } finally {
        f.inFlight -= 1;
      }
    };
    await session.connect("192.168.1.42", 5555);
    router.reset(screen);
  }, screen);
  return page;
}

const frames = (page) => page.evaluate(() => ({ ...window.frames_ }));
const idle = (page, ms) => page.waitForTimeout(ms);

test("off by default: Remote looks as before and asks the TV for nothing", async (t) => {
  const page = await open(t);
  await page.getByRole("heading", { name: "Remote", exact: true }).waitFor();
  await idle(page, 1200);
  assert.equal(await page.getByTestId("screen-view").count(), 0);
  assert.equal((await frames(page)).calls, 0);
  if (evidence) await page.screenshot({ path: `${evidence}/remote-off-384.png` });
});

test("More › Settings switches it on, remembers it, and explains it behind ?", async (t) => {
  const page = await open(t, { screen: "more" });
  const card = page.getByTestId("settings-card");
  const toggle = card.getByRole("switch", { name: /Screen view on Remote/ });
  await toggle.scrollIntoViewIfNeeded();
  assert.equal(await toggle.getAttribute("aria-checked"), "false");
  assert.ok((await toggle.boundingBox()).height >= 44, "the switch is a full touch target");
  await toggle.tap();
  assert.equal(await toggle.getAttribute("aria-checked"), "true");
  assert.equal(await page.evaluate((k) => localStorage.getItem(k), KEY), "1");
  if (evidence) {
    await idle(page, 500); // let the touch highlight fade
    await card.screenshot({ path: `${evidence}/more-settings-on-384.png` });
  }

  await card.getByRole("button", { name: "About screen view" }).tap();
  const help = page.getByRole("dialog", { name: "About screen view" });
  await help.getByText("protect their video show it as black", { exact: false }).waitFor();
  await help.getByText("experimental", { exact: false }).waitFor();
  if (evidence) {
    await idle(page, 400); // the sheet slides up
    await page.screenshot({ path: `${evidence}/more-help-384.png` });
  }
  await page.keyboard.press("Escape");
  await help.waitFor({ state: "detached" });

  // The keyboard reaches and flips it too.
  await toggle.focus();
  await page.keyboard.press("Enter");
  assert.equal(await toggle.getAttribute("aria-checked"), "false");
  assert.equal(await page.evaluate((k) => localStorage.getItem(k), KEY), "0");
});

test("on: frames arrive one at a time; Pause, background and leaving stop them", async (t) => {
  const page = await open(t, { on: true });
  const view = page.getByTestId("screen-view");
  await view.getByRole("img", { name: /TV screen/ }).waitFor();
  await view.getByText("Live", { exact: true }).waitFor();
  await idle(page, 1500);
  let f = await frames(page);
  assert.ok(f.calls >= 3, `frames keep coming (${f.calls})`);
  assert.equal(f.maxInFlight, 1, "never more than one request at a time");
  const box = await view.getByRole("img").boundingBox();
  assert.ok(Math.abs(box.width / box.height - 16 / 9) < 0.05, "the frame keeps its aspect ratio");
  assert.ok(box.width >= 330, `the frame spans the content width (${box.width})`);
  // The remote is unchanged beneath it.
  await page.getByRole("button", { name: "Up", exact: true }).waitFor();
  if (evidence) await page.screenshot({ path: `${evidence}/remote-on-384.png` });

  await view.getByRole("button", { name: "Pause" }).tap();
  await view.getByText("Paused", { exact: true }).waitFor();
  await idle(page, 300);
  const paused = (await frames(page)).calls;
  await idle(page, 1200);
  assert.equal((await frames(page)).calls, paused, "Pause stops asking");
  if (evidence) await page.screenshot({ path: `${evidence}/remote-paused-384.png` });
  await view.getByRole("button", { name: "Resume" }).tap();
  await view.getByText("Live", { exact: true }).waitFor();
  await idle(page, 800);
  assert.ok((await frames(page)).calls > paused, "Resume starts again");

  await page.evaluate(() => {
    Object.defineProperty(document, "hidden", { configurable: true, get: () => true });
    document.dispatchEvent(new Event("visibilitychange"));
  });
  await idle(page, 300);
  const hidden = (await frames(page)).calls;
  await idle(page, 1200);
  assert.equal((await frames(page)).calls, hidden, "nothing is asked while the app is in the background");
  await page.evaluate(() => {
    Object.defineProperty(document, "hidden", { configurable: true, get: () => false });
    document.dispatchEvent(new Event("visibilitychange"));
  });
  await idle(page, 800);
  assert.ok((await frames(page)).calls > hidden, "coming back resumes");

  await page.evaluate(() => window.router.navigate("more"));
  await idle(page, 300);
  const left = (await frames(page)).calls;
  await idle(page, 1200);
  assert.equal((await frames(page)).calls, left, "leaving Remote stops it");
  f = await frames(page);
  assert.equal(f.maxInFlight, 1);
});

test("three failures in a row stop it with the error and a Retry", async (t) => {
  const page = await open(t, { on: true });
  const view = page.getByTestId("screen-view");
  await view.getByRole("img", { name: /TV screen/ }).waitFor();
  await page.evaluate(() => { window.frames_.fail = true; });
  const alert = view.getByRole("alert");
  await alert.getByText("SIMULATED screencap failed", { exact: false }).waitFor();
  await idle(page, 200);
  const stopped = (await frames(page)).calls;
  await idle(page, 1200);
  assert.equal((await frames(page)).calls, stopped, "a stopped view asks for nothing");
  assert.ok(await view.getByRole("img", { name: /TV screen/ }).isVisible(), "the last good frame stays up");
  if (evidence) await page.screenshot({ path: `${evidence}/remote-error-384.png` });

  await page.evaluate(() => { window.frames_.fail = false; });
  await alert.getByRole("button", { name: "Retry" }).tap();
  await view.getByText("Live", { exact: true }).waitFor();
  await idle(page, 800);
  assert.ok((await frames(page)).calls > stopped, "Retry starts it again");
});
