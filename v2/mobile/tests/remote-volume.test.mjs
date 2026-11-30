// SIMULATED native channel and demo TV: no physical Android key injection.
import assert from 'node:assert/strict';
import { before, after, test } from 'node:test';
import { mkdir } from 'node:fs/promises';
import { chromium } from 'playwright';
import { startViteServer } from './helpers/vite-harness.mjs';
process.env.VITE_DEMO = '1';
let server, browser, origin;
before(async () => {
  ({ server, origin } = await startViteServer());
  browser = await chromium.launch();
});
after(async () => { await browser?.close(); await server?.close(); });

for (const [width, scale] of [[412, 1], [320, 1], [720, 1.5]]) test(`volume events at ${width}px/${scale}x follow the remote lifecycle, modal state and selected session`, async () => {
  const evidence = process.env.MOBILE_VOLUME_EVIDENCE;
  if (evidence) await mkdir(evidence, { recursive: true });
  const context = await browser.newContext({ viewport: { width, height: 860 },
    ...(evidence ? { recordVideo: { dir: evidence, size: { width, height: 860 } } } : {}) });
  const page = await context.newPage();
  try {
    await page.addInitScript(() => { localStorage.clear(); localStorage.setItem('atv.autoConnect.v1', '0'); });
    await page.goto(origin, { waitUntil: 'networkidle' });
    await page.evaluate(async (scale) => {
      document.documentElement.style.fontSize = `${16 * scale}px`;
      const { session } = await import('/src/lib/session.svelte.ts');
      const { router } = await import('/src/lib/router.svelte.ts');
      window.session = session; window.router = router;
      window.volumeCalls = []; window.keyCalls = []; window.handlers = [];
      window.emitVolume = (key, repeat = false, owner = window.volumeCalls.findLast(c => c.enabled)?.owner) => {
        for (const handler of window.handlers) handler({ payload: { owner, key, repeat } });
      };
      const invoke = window.__TAURI_INTERNALS__.invoke;
      window.__TAURI_INTERNALS__.invoke = async (cmd, args) => {
        if (cmd === 'plugin:event|listen' && args.event === 'remote-volume-key') {
          window.handlers.push(args.handler);
          return window.handlers.length;
        }
        if (cmd === 'plugin:event|unlisten') return null;
        if (cmd === 'remote_volume_keys') {
          window.volumeCalls.push({ enabled: args.enabled, owner: args.owner });
          if (args.enabled) window.oldOwner ??= args.owner;
          return null;
        }
        if (cmd === 'send_key') window.keyCalls.push(args);
        return invoke(cmd, args);
      };
      await session.connect('192.168.1.42', 5555);
      router.reset('remote');
    }, scale);
    await page.waitForFunction(() => window.volumeCalls.some(c => c.enabled));
    await page.evaluate(() => window.emitVolume('volume_up'));
    await page.waitForFunction(() => window.keyCalls.length === 1);
    assert.equal(await page.evaluate(() => window.keyCalls[0].key), 'volume_up');
    const help = page.getByRole('button', { name: 'Help: Remote controls' });
    // HelpSheet gives its control the topic itself as its accessible name.
    const helpButton = await help.count() ? help : page.getByRole('button', { name: 'Remote controls', exact: true });
    await helpButton.click();
    await page.getByText('The phone’s volume buttons control this TV while Remote is open.', { exact: false }).waitFor();
    await page.waitForFunction(() => window.volumeCalls.at(-1)?.enabled === false);
    await page.evaluate(() => window.emitVolume('volume_down'));
    assert.equal(await page.evaluate(() => window.keyCalls.length), 1);
    await page.getByRole('dialog', { name: 'Remote controls' }).evaluate(async el => {
      await Promise.all(el.getAnimations().map(a => a.finished));
    });
    assert.equal(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), true);
    if (evidence) await page.screenshot({ path: `${evidence}/remote-volume-help-${width}.png`, animations: 'disabled' });
    await page.keyboard.press('Escape');
    await page.waitForFunction(() => window.volumeCalls.at(-1)?.enabled === true);
    await page.evaluate(() => window.router.reset('dashboard'));
    await page.waitForFunction(() => window.volumeCalls.at(-1)?.enabled === false);
    await page.evaluate(() => window.emitVolume('volume_down', false, window.oldOwner));
    assert.equal(await page.evaluate(() => window.keyCalls.length), 1);
    await page.evaluate(() => window.router.reset('remote'));
    await page.waitForFunction(() => window.volumeCalls.at(-1)?.enabled === true);
    await page.evaluate(() => {
      window.emitVolume('volume_up', false, window.oldOwner);
      window.emitVolume('volume_down');
    });
    await page.waitForFunction(() => window.keyCalls.length === 2);
    assert.equal(await page.evaluate(() => window.keyCalls[1].key), 'volume_down');
    await page.evaluate(() => { window.session.liveness = 'lost'; });
    await page.waitForFunction(() => window.volumeCalls.at(-1)?.enabled === false);
    await page.evaluate(() => window.emitVolume('volume_up'));
    assert.equal(await page.evaluate(() => window.keyCalls.length), 2);
  } finally { await context.close(); }
});
