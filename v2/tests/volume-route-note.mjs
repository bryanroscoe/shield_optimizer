// The note under the Remote's volume buttons when the streamer reports that HDMI-CEC
// volume control is off: shown only on a positive reading, for the TV on screen.
//
// SIMULATED: demo fixtures, no TV.
import { freePort } from "./lib/free-port.mjs";
import assert from "node:assert/strict";
import { mkdir } from "node:fs/promises";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { createServer } from "vite";
import { chromium } from "playwright";

const V2 = join(dirname(fileURLToPath(import.meta.url)), "..");
const evidence = process.env.VOLUME_NOTE_EVIDENCE;
process.env.VITE_DEMO = "1";
delete process.env.TAURI_DEV_HOST;
const BLOCKED = { cec_volume_off: true, shield_setup: true };
const OK = { cec_volume_off: false, shield_setup: true };

const calls = (page, command) => page.evaluate((c) => window.noteCalls.filter((x) => x.command === c), command);
const note = (page) => page.getByTestId("volume-route-note");
const waitForRead = (page, n) => page.waitForFunction((n) => window.noteCalls.filter((c) => c.command === "volume_route").length >= n, n);

let server, browser;
async function openRemote(answer, { width = 1280, theme = "dark", video = false } = {}) {
  const context = await browser.newContext({ viewport: { width, height: 1000 }, colorScheme: theme,
    ...(video && evidence ? { recordVideo: { dir: join(evidence, "raw"), size: { width, height: 1000 } } } : {}) });
  const page = await context.newPage();
  page.setDefaultTimeout(15_000);
  await page.addInitScript((answer) => {
    Object.assign(window, { noteCalls: [], answer, held: [], hold: false, swapId: false });
    let internals;
    Object.defineProperty(window, "__TAURI_INTERNALS__", {
      configurable: true, get: () => internals,
      set(value) {
        const original = value.invoke.bind(value);
        value.invoke = async (command, args) => {
          window.noteCalls.push({ command, args });
          if (command === "volume_route") {
            const now = window.answer;
            if (window.hold) await new Promise((resolve) => window.held.push(resolve));
            if (now === "error") throw "SIMULATED read failed";
            return now;
          }
          const result = await original(command, args);
          if (command === "device_profile" && window.swapId) {
            return { ...result, properties: { ...result.properties, serial_number: "SIMULATED-OTHER-TV" } };
          }
          return result;
        };
        internals = value;
      },
    });
  }, answer);
  await page.goto(`http://127.0.0.1:${server.httpServer.address().port}`, { waitUntil: "networkidle" });
  if (evidence) await page.evaluate(() => {
    const label = document.createElement("div");
    label.textContent = "SIMULATED · demo fixtures, no TV";
    label.style.cssText = "position:fixed;bottom:0;right:0;z-index:99999;padding:6px 10px;background:#1a2540;color:white;font:13px sans-serif";
    document.body.append(label);
  });
  await page.getByText("NVIDIA SHIELD", { exact: false }).first().click();
  await page.getByRole("tab", { name: "Remote" }).click();
  await page.getByRole("button", { name: "Volume up" }).waitFor();
  return page;
}

try {
  server = await createServer({ root: V2, logLevel: "error", server: { host: "127.0.0.1", port: await freePort(), strictPort: true, hmr: false } });
  await server.listen();
  browser = await chromium.launch();
  if (evidence) await mkdir(evidence, { recursive: true });

  for (const [width, theme] of [[1280, "dark"], [720, "light"]]) {
    const page = await openRemote(BLOCKED, { width, theme, video: width === 1280 });
    await note(page).getByText("Volume can't reach your TV").waitFor();
    const layout = await note(page).evaluate((el) => {
      const row = document.querySelector('[aria-label="Volume up"]').closest(".remote-row").getBoundingClientRect();
      const box = el.getBoundingClientRect();
      return { below: box.top >= row.bottom, aligned: Math.abs(box.left - row.left) < 1.5 && Math.abs(box.right - row.right) < 1.5,
        clipped: [...el.querySelectorAll("button, span")].filter((n) => n.scrollWidth > n.clientWidth + 1 && n.clientWidth > 0).length };
    });
    assert.deepEqual(layout, { below: true, aligned: true, clipped: 0 });
    await note(page).scrollIntoViewIfNeeded();
    if (evidence) await page.screenshot({ path: join(evidence, `desktop-note-${width}-${theme}.png`) });

    await note(page).getByRole("button", { name: "About Volume can't reach your TV" }).click();
    await note(page).getByText(/HDMI-CEC volume control is off on this Shield/).waitFor();
    if (evidence) await page.screenshot({ path: join(evidence, `desktop-help-${width}-${theme}.png`) });
    await page.keyboard.press("Escape");

    await note(page).getByRole("button", { name: "Volume setup" }).click();
    await page.waitForFunction(() => window.noteCalls.some((c) => c.command === "open_volume_setup"));
    assert.equal((await calls(page, "open_volume_setup"))[0].args.generation, "1", "opened in the Remote's session");
    assert.equal((await calls(page, "open_settings")).length, 0);

    await page.evaluate((ok) => (window.answer = ok), OK);
    await note(page).waitFor({ state: "detached" });
    if (evidence) await page.screenshot({ path: join(evidence, `desktop-cleared-${width}-${theme}.png`) });
    const video = page.video();
    await page.context().close();
    if (video) await video.saveAs(join(evidence, "volume-note-desktop-simulated.webm"));
  }

  {
    const page = await openRemote({ cec_volume_off: true, shield_setup: false });
    await note(page).getByRole("button", { name: "Open Settings" }).click();
    await page.waitForFunction(() => window.noteCalls.some((c) => c.command === "open_settings"));
    assert.equal((await calls(page, "open_volume_setup")).length, 0);
    await page.context().close();
  }

  for (const answer of [OK, null, "error"]) {
    const page = await openRemote(answer);
    await waitForRead(page, 1);
    await page.waitForTimeout(200);
    assert.equal(await note(page).count(), 0, `${JSON.stringify(answer)} shows nothing`);
    await page.context().close();
  }

  {
    // Another tab, then another TV answering at the same address, while the first read is out.
    const page = await openRemote(OK);
    await waitForRead(page, 1);
    await page.getByRole("tab", { name: "Overview" }).click();
    await page.evaluate((b) => { window.answer = b; window.hold = true; }, BLOCKED);
    await page.getByRole("tab", { name: "Remote" }).click();
    await waitForRead(page, 2);
    await page.evaluate((ok) => { window.answer = ok; window.hold = false; window.swapId = true; }, OK);
    // Rename re-reads the device; the same address now answers as another TV.
    await page.getByRole("button", { name: "Rename", exact: true }).click();
    await page.locator(".rename-row input").fill("Den TV");
    await page.locator(".rename-row").getByRole("button", { name: "Save", exact: true }).click();
    await waitForRead(page, 3);
    await page.evaluate(() => window.held.forEach((resolve) => resolve()));
    await page.waitForTimeout(200);
    assert.equal(await note(page).count(), 0, "a late answer from another TV is dropped");
    await page.context().close();
  }
  console.log("Volume note passed: positive reading only, setup or Settings, clears when switched, late answers dropped.");
} finally {
  await browser?.close();
  await server?.close();
}
