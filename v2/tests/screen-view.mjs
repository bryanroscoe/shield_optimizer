// The Remote tab's experimental screen view: hidden unless Settings turns it
// on, one capture at a time, stopped by Pause, by leaving the tab and after
// three failures in a row (with Retry), and never shown for another TV.
import { freePort } from './lib/free-port.mjs';
import assert from 'node:assert/strict';
import { realpath } from 'node:fs/promises';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { createServer } from 'vite';
import { chromium } from 'playwright';

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const previous = { demo: process.env.VITE_DEMO, host: process.env.TAURI_DEV_HOST };
process.env.VITE_DEMO = '1';
delete process.env.TAURI_DEV_HOST;
let server, browser;
try {
  server = await createServer({ root, server: { host: '127.0.0.1', port: await freePort(), strictPort: true, hmr: false, fs: { allow: [root, await realpath(resolve(root, 'node_modules'))] } } });
  await server.listen();
  browser = await chromium.launch();
  const page = await browser.newPage({ viewport: { width: 1280, height: 950 } });
  const origin = `http://127.0.0.1:${server.httpServer.address().port}`;
  await page.goto(origin, { waitUntil: 'networkidle' });

  const openRemote = async () => {
    await page.getByText('NVIDIA SHIELD', { exact: false }).first().click();
    await page.getByRole('tab', { name: 'Remote', exact: true }).click();
    await page.getByRole('textbox', { name: /Live typing capture/ }).waitFor();
  };
  const instrument = () => page.evaluate(() => {
    const original = window.__TAURI_INTERNALS__.invoke.bind(window.__TAURI_INTERNALS__);
    Object.assign(window, { frames: [], inFlight: 0, maxInFlight: 0, failNext: 0, delay: 120 });
    window.__TAURI_INTERNALS__.invoke = async (command, args = {}) => {
      if (command !== 'capture_screen_frame') return original(command, args);
      window.frames.push(args.serial);
      window.inFlight++;
      window.maxInFlight = Math.max(window.maxInFlight, window.inFlight);
      try {
        await new Promise(r => setTimeout(r, window.delay));
        if (window.failNext > 0) { window.failNext--; throw 'Screenshot failed: simulated'; }
        return original(command, args);
      } finally {
        window.inFlight--;
      }
    };
  });
  const count = () => page.evaluate(() => window.frames.length);

  // Off by default: no panel and no captures.
  await openRemote();
  await instrument();
  await page.waitForTimeout(800);
  assert.equal(await page.locator('[data-screen-view]').count(), 0, 'screen view is hidden by default');
  assert.equal(await count(), 0, 'nothing is captured while the setting is off');

  // Settings › Experimental turns it on, and the choice persists.
  await page.getByRole('link', { name: 'Settings' }).click();
  const toggle = page.locator('#screen-view');
  assert.equal(await toggle.isChecked(), false);
  await toggle.check();
  assert.equal(await page.evaluate(() => localStorage.getItem('shieldopt.screenView')), 'true');

  await page.goto(origin, { waitUntil: 'networkidle' });
  await openRemote();
  await instrument();
  const image = page.getByRole('img', { name: /TV screen/ });
  await image.waitFor();
  assert.match(await image.getAttribute('src'), /^data:image\/png;base64,iVBOR/);
  await page.waitForFunction(() => window.frames.length >= 4);
  assert.equal(await page.evaluate(() => window.maxInFlight), 1, 'captures never overlap');
  await page.getByText(/Updated (just now|\ds ago)/).waitFor();

  // Pause stops the loop; Resume starts it again.
  await page.getByRole('button', { name: 'Pause screen view' }).click();
  await page.waitForTimeout(300);
  const paused = await count();
  await page.waitForTimeout(900);
  assert.equal(await count(), paused, 'Pause stops capturing');
  await page.getByText('Paused', { exact: true }).waitFor();
  await page.getByRole('button', { name: 'Resume screen view' }).click();
  await page.waitForFunction(n => window.frames.length > n, paused);

  // Pause and Resume while a slow capture is still running never start a second one.
  await page.evaluate(() => (window.delay = 700));
  await page.waitForFunction(() => window.inFlight === 1);
  await page.getByRole('button', { name: 'Pause screen view' }).click();
  await page.getByRole('button', { name: 'Resume screen view' }).click();
  await page.waitForTimeout(1600);
  assert.equal(await page.evaluate(() => window.maxInFlight), 1, 'a quick Pause/Resume never overlaps captures');
  await page.evaluate(() => (window.delay = 120));

  // Leaving the tab stops it.
  await page.getByRole('tab', { name: 'Overview', exact: true }).click();
  await page.waitForTimeout(300);
  const hidden = await count();
  await page.waitForTimeout(900);
  assert.equal(await count(), hidden, 'another tab stops capturing');
  await page.getByRole('tab', { name: 'Remote', exact: true }).click();
  await page.waitForFunction(n => window.frames.length > n, hidden);

  // Three failures in a row stop it with the error and a Retry.
  await page.evaluate(() => (window.failNext = 3));
  await page.getByRole('alert').filter({ hasText: 'Show the TV screen failed' }).waitFor();
  const stopped = await count();
  await page.waitForTimeout(900);
  assert.equal(await count(), stopped, 'stops after three failures');
  assert.equal(await page.getByRole('button', { name: 'Pause screen view' }).count(), 0);
  await page.getByRole('button', { name: 'Retry' }).click();
  await page.waitForFunction(n => window.frames.length > n, stopped);
  await page.getByRole('alert').filter({ hasText: 'Show the TV screen failed' }).waitFor({ state: 'detached' });

  // Turning the setting off removes the panel and stops capturing.
  await page.getByRole('link', { name: 'Settings' }).click();
  await page.locator('#screen-view').uncheck();
  await page.goBack();
  await page.getByRole('tab', { name: 'Remote', exact: true }).click();
  await page.waitForTimeout(300);
  const off = await count();
  await page.waitForTimeout(900);
  assert.equal(await count(), off, 'setting off stops capturing');
  assert.equal(await page.locator('[data-screen-view]').count(), 0);
  console.log('Screen view passed: off by default, sequential captures, pause, tab hide, stop after three failures with Retry, setting off.');
} finally {
  await browser?.close();
  await server?.close();
  if (previous.demo === undefined) delete process.env.VITE_DEMO; else process.env.VITE_DEMO = previous.demo;
  if (previous.host === undefined) delete process.env.TAURI_DEV_HOST; else process.env.TAURI_DEV_HOST = previous.host;
}
