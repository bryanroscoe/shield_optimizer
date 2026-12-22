// Per-scenario recording shared by the desktop e2e run and the mobile
// walkthrough: a screenshot and a UI audit at every step, the step's time
// offset into the video, and (when asked) a video with a visible pointer.
// Writes <dir>/steps.json and <dir>/video.webm.
//
// No npm imports: v2/mobile loads this file with only its own node_modules.

import { writeFileSync } from "node:fs";
import { join } from "node:path";

import { auditPage, findingKey } from "./audit.mjs";

// A dot that follows the pointer and a ring on every press, so a reviewer can
// follow clicks in the video. Headless Chromium draws no cursor of its own.
function installPointer() {
  const install = () => {
    if (document.getElementById("__e2e-pointer")) return;
    const style = document.createElement("style");
    style.id = "__e2e-pointer-style";
    style.textContent = `
      #__e2e-pointer { position: fixed; left: -40px; top: -40px; width: 16px; height: 16px; margin: -8px 0 0 -8px;
        border-radius: 50%; background: rgba(255, 45, 85, .75); border: 2px solid #fff; box-shadow: 0 0 0 1px #000;
        pointer-events: none; z-index: 2147483647; }
      .__e2e-press { position: fixed; width: 44px; height: 44px; margin: -22px 0 0 -22px; border-radius: 50%;
        border: 3px solid rgba(255, 45, 85, .9); pointer-events: none; z-index: 2147483647; }`;
    const dot = document.createElement("div");
    dot.id = "__e2e-pointer";
    dot.setAttribute("aria-hidden", "true");
    document.documentElement.append(style, dot);
    const move = (e) => {
      dot.style.left = `${e.clientX}px`;
      dot.style.top = `${e.clientY}px`;
    };
    addEventListener("pointermove", move, true);
    addEventListener("pointerdown", (e) => {
      move(e);
      const ring = document.createElement("div");
      ring.id = "__e2e-press";
      ring.className = "__e2e-press";
      ring.setAttribute("aria-hidden", "true");
      ring.style.left = `${e.clientX}px`;
      ring.style.top = `${e.clientY}px`;
      document.documentElement.append(ring);
      setTimeout(() => ring.remove(), 700);
    }, true);
  };
  if (document.documentElement) install();
  else addEventListener("DOMContentLoaded", install);
}

// The video shows the pointer; the screenshots leave it out.
const HIDE_POINTER = "#__e2e-pointer, .__e2e-press { display: none !important; }";

/// Options to spread into `browser.newContext()` so it records a video at the
/// viewport size. The file lands in a temporary name inside `dir` until finish().
export function videoContextOptions(dir, viewport) {
  return { recordVideo: { dir, size: viewport } };
}

function slug(text) {
  return text.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "").slice(0, 60);
}

// Waits for running, finite animations (Svelte transitions) so neither the
// screenshot nor the audit catches a box mid-slide. Spinners loop forever and
// are not waited on.
async function settleAnimations(page) {
  await page.evaluate(() => Promise.race([
    Promise.all(document.getAnimations()
      .filter((a) => a.effect?.getComputedTiming().endTime !== Infinity && a.playState === "running")
      .map((a) => a.finished.catch(() => {}))),
    new Promise((r) => setTimeout(r, 1500)),
  ])).catch(() => {});
}

// On a loaded machine Chromium now and then answers "Unable to capture screenshot".
export async function capture(page, options) {
  for (let attempt = 1; ; attempt++) {
    try {
      return await page.screenshot(options);
    } catch (error) {
      if (attempt === 3 || !String(error?.message).includes("Unable to capture")) throw error;
      await page.waitForTimeout(500);
    }
  }
}

/// `app` picks the allowlist ("desktop" or "mobile"). Call `await
/// recorder.attach(page)` right after `newPage()`, `step(label)` at each step
/// and `finish()` after the context is closed.
export function createRecorder({ dir, app, video = false, fullPage = true, audit = auditPage }) {
  const steps = [];
  const findings = new Map();
  let page;
  let started = Date.now();
  return {
    steps,
    async attach(p) {
      page = p;
      started = Date.now();
      if (video) {
        await page.addInitScript(installPointer);
        await page.evaluate(installPointer).catch(() => {});
      }
    },
    async step(label) {
      const n = steps.length + 1;
      await page.waitForTimeout(150);
      await settleAnimations(page);
      const t = Date.now() - started;
      const file = `${String(n).padStart(2, "0")}-${slug(label)}.png`;
      await capture(page, { path: join(dir, file), fullPage, animations: "disabled", style: HIDE_POINTER });
      const found = await audit(page, app, label).catch((e) => [{ kind: "audit-error", where: "", text: "", detail: String(e?.message ?? e) }]);
      const fresh = [];
      for (const f of found) {
        const key = findingKey(f);
        const known = findings.get(key);
        // Allowed on one step says nothing about the same fault elsewhere.
        if (known && !(known.allowed && !f.allowed)) continue;
        findings.set(key, { ...f, step: n, label });
        fresh.push(f);
      }
      const { dpr, x, y } = await page.evaluate(() => ({ dpr: devicePixelRatio, x: scrollX, y: scrollY }));
      // Where the screenshot starts on the page; findings are in page coordinates.
      const origin = fullPage ? { x: 0, y: 0 } : { x, y };
      steps.push({ n, label, file, t, dpr, origin, findings: found });
      const flagged = fresh.filter((f) => !f.allowed);
      console.log(`    · ${String(n).padStart(2, "0")} ${label}${flagged.length ? `  ⚠ ${flagged.length} audit finding(s)` : ""}`);
      for (const f of flagged) console.log(`        ${f.kind}: ${f.where} "${f.text}" ${f.detail ?? ""}`);
      return join(dir, file);
    },
    /// Distinct findings so far, first sighting first.
    findings: () => [...findings.values()],
    /// Saves the video (after the browser context has closed) and writes steps.json.
    async finish() {
      let videoFile = null;
      const v = video && page?.video();
      if (v) {
        try {
          await v.saveAs(join(dir, "video.webm"));
          await v.delete();
          videoFile = "video.webm";
        } catch (error) {
          console.warn(`  video not saved: ${error?.message ?? error}`);
        }
      }
      writeFileSync(join(dir, "steps.json"), JSON.stringify({ video: videoFile, steps, findings: [...findings.values()] }, null, 2));
      return videoFile;
    },
  };
}
