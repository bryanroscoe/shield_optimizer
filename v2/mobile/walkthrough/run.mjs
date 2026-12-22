// `npm run walkthrough [-- [--video] <screen-name-filter>…]`
//
// Walks every screen and flow in screenshots/screens.mjs against the demo
// fixtures (VITE_DEMO=1), once per phone profile below, with the shared e2e
// recorder: a screenshot and a UI audit per screen (../../e2e/lib/audit.mjs),
// a contact sheet per profile and walkthrough/artifacts/report.html.
// `--video` also records each profile to <profile>/video.webm.

import { mkdirSync, rmSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright";

import { createRecorder, videoContextOptions } from "../../e2e/lib/recorder.mjs";
import { writeContactSheet, writeReport } from "../../e2e/lib/report.mjs";
import { SCREENS, openScreen, seedSavedTv, startDemoServer } from "../screenshots/screens.mjs";

const ARTIFACTS = join(dirname(fileURLToPath(import.meta.url)), "artifacts");

// A common phone, and a small one with Android's font size at 130% (the
// app's WebView follows the system font scale through textZoom).
const PROFILES = [
  { name: "phone-412", viewport: { width: 412, height: 915 } },
  { name: "small-360-text-130", viewport: { width: 360, height: 740 }, textScale: 1.3 },
];

const args = process.argv.slice(2);
const video = args.includes("--video");
const filters = args.filter((a) => !a.startsWith("--"));
const screens = filters.length ? SCREENS.filter((s) => filters.some((f) => s.name.includes(f))) : SCREENS;
if (!screens.length) {
  console.error(`no screens match ${filters.join(", ")}`);
  process.exit(2);
}

async function walk(browser, origin, profile) {
  const dir = join(ARTIFACTS, profile.name);
  rmSync(dir, { recursive: true, force: true });
  mkdirSync(dir, { recursive: true });
  const context = await browser.newContext({
    viewport: profile.viewport,
    deviceScaleFactor: 2,
    isMobile: true,
    hasTouch: true,
    colorScheme: "dark",
    ...(video ? videoContextOptions(dir, profile.viewport) : {}),
  });
  const page = await context.newPage();
  // The screen as the phone shows it: a full-page capture would paint the
  // fixed tab bar in the middle of a long screen.
  const recorder = createRecorder({ dir, app: "mobile", video, fullPage: false });
  await recorder.attach(page);
  const consoleErrors = [];
  page.on("pageerror", (e) => consoleErrors.push(`pageerror: ${e.message}`));
  page.on("console", (m) => m.type() === "error" && consoleErrors.push(m.text()));
  page.on("dialog", (d) => d.dismiss());
  await seedSavedTv(page);
  if (profile.textScale) {
    // Under mobile emulation Chromium scales text the way WebView textZoom does.
    await page.addInitScript((pct) => {
      const add = () => {
        const style = document.createElement("style");
        style.textContent = `html { text-size-adjust: ${pct}% !important; }`;
        document.documentElement.append(style);
      };
      if (document.documentElement) add();
      else addEventListener("DOMContentLoaded", add);
    }, Math.round(profile.textScale * 100));
  }
  const errors = [];
  let inARow = 0;
  for (const screen of screens) {
    try {
      await openScreen(page, origin, screen);
      await recorder.step(screen.name);
      inARow = 0;
    } catch (error) {
      inARow += 1;
      errors.push(`${screen.name}: ${error?.message ?? error}`);
      console.log(`  ✗ ${screen.name}: ${error?.message ?? error}`);
      await recorder.step(`${screen.name} FAILED`).catch(() => {});
      // Each failure can cost a 30 s timeout: when nothing loads, stop while
      // CI still has time to upload the report.
      if (inARow === 3) {
        errors.push("three screens in a row failed; the rest were not opened");
        break;
      }
    }
  }
  await context.close().catch(() => {});
  await recorder.finish();
  const flagged = recorder.findings().filter((f) => !f.allowed);
  if (flagged.length) errors.push(`UI audit: ${flagged.map((f) => `step ${f.step} ${f.kind} ${f.where} "${f.text}" ${f.detail ?? ""}`).join("; ")}`);
  await writeContactSheet(browser, dir, recorder.steps, { title: profile.name, columns: 6, cell: 300, ratio: 2.3 });
  return { name: profile.name, dir, consoleErrors, ok: !errors.length, error: errors.join("\n") || undefined };
}

const server = await startDemoServer();
let browser = await chromium.launch();
const results = [];
try {
  for (const profile of PROFILES) {
    const started = Date.now();
    console.log(`\n▶ ${profile.name}`);
    if (!browser.isConnected()) browser = await chromium.launch();
    const result = await walk(browser, server.origin, profile);
    results.push({ ...result, ms: Date.now() - started });
    console.log(`  ${result.ok ? "✓" : "✗"} ${profile.name} (${((Date.now() - started) / 1000).toFixed(1)}s)`);
  }
} finally {
  await browser.close();
  await server.close();
}
const report = writeReport(ARTIFACTS, results, { title: "ATV Optimizer phone walkthrough" });
const failed = results.filter((r) => !r.ok);
console.log(`\n${results.length - failed.length}/${results.length} profiles passed. Report: ${report}`);
for (const f of failed) console.log(`  ✗ ${f.name}:\n${f.error}`);
process.exit(failed.length ? 1 : 0);
