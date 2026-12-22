// Review output shared by the desktop e2e run and the mobile walkthrough:
// a contact sheet PNG per scenario (labelled step thumbnails, audit findings
// boxed in red) and one static report.html over the whole run.
//
// No npm imports: v2/mobile loads this file with only its own node_modules.

import { existsSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join, relative } from "node:path";
import { pathToFileURL } from "node:url";

import { capture } from "./recorder.mjs";

const esc = (s) => String(s ?? "").replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]);

function pngSize(file) {
  const b = readFileSync(file);
  return { width: b.readUInt32BE(16), height: b.readUInt32BE(20) };
}

// Red boxes over the findings a step shows, in percent of the screenshot.
function boxes(step, size) {
  return step.findings
    .filter((f) => !f.allowed && f.box)
    .map((f) => `<i style="left:${((f.box.x - (step.origin?.x ?? 0)) / size.width) * 100}%;top:${((f.box.y - (step.origin?.y ?? 0)) / size.height) * 100}%;width:${(f.box.w / size.width) * 100}%;height:${(f.box.h / size.height) * 100}%"></i>`)
    .join("");
}

/// Writes <dir>/contact-sheet.png. `cell` is a thumbnail's width in px;
/// `ratio` caps a thumbnail's height (a multiple of its width) so one tall
/// full-page screenshot does not stretch the whole row.
export async function writeContactSheet(browser, dir, steps, { title, columns = 3, cell = 560, ratio = 1.1 } = {}) {
  if (!steps.length) return null;
  const cells = steps.map((s) => {
    const path = join(dir, s.file);
    const size = pngSize(path);
    // Screenshots are taken at the device scale; boxes are in CSS px.
    const css = { width: size.width / (s.dpr ?? 1), height: size.height / (s.dpr ?? 1) };
    const flagged = s.findings.filter((f) => !f.allowed).length;
    return `<figure><figcaption><b>${String(s.n).padStart(2, "0")}</b> ${esc(s.label)}${flagged ? ` <em>${flagged}</em>` : ""}</figcaption>
      <div class="crop"><div class="shot"><img src="${esc(s.file)}">${boxes(s, css)}</div></div></figure>`;
  });
  // A file next to the screenshots, so they load by path instead of as
  // megabytes of inline base64.
  const html = join(dir, ".contact-sheet.html");
  writeFileSync(html, `<!doctype html><style>
      body { margin: 0; padding: 16px; background: #101317; font: 15px system-ui, sans-serif; color: #c9d1d9; }
      h1 { font-size: 18px; margin: 0 0 12px; }
      main { display: grid; grid-template-columns: repeat(${columns}, ${cell}px); gap: 16px; align-items: start; }
      figure { margin: 0; }
      figcaption { margin-bottom: 4px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
      em { font-style: normal; background: #d0312d; color: #fff; border-radius: 9px; padding: 0 7px; }
      .crop { max-height: ${Math.round(cell * ratio)}px; overflow: hidden; border: 1px solid #30363d; }
      .shot { position: relative; } img { width: 100%; display: block; }
      i { position: absolute; outline: 3px solid #ff2d55; background: rgba(255, 45, 85, .12); }
    </style><h1>${esc(title)}</h1><main>${cells.join("")}</main>`);
  const file = join(dir, "contact-sheet.png");
  const shoot = async (from) => {
    const page = await from.newPage({ viewport: { width: columns * (cell + 16) + 32, height: 600 } });
    try {
      await page.goto(pathToFileURL(html).href, { waitUntil: "load" });
      await capture(page, { path: file, fullPage: true });
    } finally {
      await page.close();
    }
  };
  try {
    // A browser that keeps refusing, or has crashed, still leaves a fresh one.
    await shoot(browser).catch(async () => {
      const fresh = await browser.browserType().launch();
      await shoot(fresh).finally(() => fresh.close());
    });
    return file;
  } catch (error) {
    // A missing sheet must not sink the run; the step PNGs are all there.
    console.warn(`  contact sheet for ${title} not written: ${error?.message ?? error}`);
    return null;
  } finally {
    rmSync(html);
  }
}

/// Writes <root>/report.html. Each result: { name, ok, ms, error, dir,
/// consoleErrors }, with steps, video and findings read from <dir>/steps.json.
export function writeReport(root, results, { title }) {
  const sections = results.map((r) => {
    const recorded = existsSync(join(r.dir, "steps.json")) ? JSON.parse(readFileSync(join(r.dir, "steps.json"), "utf8")) : { steps: [], findings: [] };
    const rel = (f) => relative(root, join(r.dir, f)).split(/[\\/]/).map(encodeURIComponent).join("/");
    const findings = recorded.findings ?? [];
    const flagged = findings.filter((f) => !f.allowed);
    const id = esc(r.name);
    const video = recorded.video ? `<video id="v-${id}" controls preload="metadata" src="${rel(recorded.video)}"></video>` : "";
    const thumbs = recorded.steps.map((s) => {
      const n = s.findings.filter((f) => !f.allowed).length;
      return `<a class="thumb" href="${rel(s.file)}" data-video="${recorded.video ? `v-${id}` : ""}" data-t="${s.t / 1000}">
        <img loading="lazy" src="${rel(s.file)}" alt=""><span>${String(s.n).padStart(2, "0")} ${esc(s.label)}${n ? ` <em>${n}</em>` : ""}</span></a>`;
    }).join("");
    const rows = findings.map((f) => `<tr class="${f.allowed ? "allowed" : ""}"><td>${esc(f.kind)}</td><td>${f.step ?? ""}</td><td><code>${esc(f.where)}</code></td><td>${esc(f.text)}</td><td>${esc(f.detail)}</td><td>${esc(f.allowed ?? "")}</td></tr>`).join("");
    const sheet = existsSync(join(r.dir, "contact-sheet.png")) ? ` · <a href="${rel("contact-sheet.png")}">contact sheet</a>` : "";
    return `<section id="${id}" class="${r.ok ? "ok" : "fail"}">
      <h2>${r.ok ? "✓" : "✗"} ${id} <small>${(r.ms / 1000).toFixed(1)}s${flagged.length ? ` · ${flagged.length} findings` : ""}${sheet}</small></h2>
      ${r.error ? `<pre class="error">${esc(r.error)}</pre>` : ""}
      ${video}
      <div class="thumbs">${thumbs}</div>
      ${rows ? `<table><tr><th>Finding</th><th>Step</th><th>Where</th><th>Text</th><th>Detail</th><th>Allowed</th></tr>${rows}</table>` : ""}
      ${r.consoleErrors?.length ? `<h3>Console errors</h3><pre>${esc(r.consoleErrors.join("\n"))}</pre>` : ""}
    </section>`;
  });
  const passed = results.filter((r) => r.ok).length;
  const nav = results.map((r) => `<a class="${r.ok ? "ok" : "fail"}" href="#${esc(r.name)}">${r.ok ? "✓" : "✗"} ${esc(r.name)}</a>`).join("");
  const html = `<!doctype html><html lang="en"><meta charset="utf-8"><title>${esc(title)}</title>
<style>
  :root { color-scheme: dark; } body { margin: 0; padding: 20px 28px; background: #101317; color: #c9d1d9; font: 14px system-ui, sans-serif; }
  h1 { font-size: 20px; margin: 0 0 8px; } h2 { font-size: 16px; margin: 0 0 10px; } h2 small { font-weight: normal; color: #8b949e; }
  a { color: #58a6ff; } nav { display: flex; flex-wrap: wrap; gap: 6px 14px; margin-bottom: 20px; }
  .ok > h2, nav .ok { color: #3fb950; } .fail > h2, nav .fail { color: #f85149; }
  section { border-top: 1px solid #30363d; padding: 16px 0; }
  video { max-width: min(100%, 960px); max-height: 70vh; display: block; margin-bottom: 10px; background: #000; }
  .thumbs { display: flex; flex-wrap: wrap; gap: 10px; }
  .thumb { width: 168px; color: inherit; text-decoration: none; font-size: 12px; }
  .thumb img { width: 168px; height: 112px; object-fit: cover; object-position: top; display: block; border: 1px solid #30363d; }
  .thumb:hover img, .thumb.current img { border-color: #58a6ff; }
  em { font-style: normal; background: #d0312d; color: #fff; border-radius: 8px; padding: 0 6px; }
  table { border-collapse: collapse; margin-top: 12px; font-size: 13px; } td, th { border: 1px solid #30363d; padding: 3px 8px; text-align: left; vertical-align: top; }
  tr.allowed { color: #8b949e; } pre { white-space: pre-wrap; background: #161b22; padding: 8px; } .error { color: #f85149; }
</style>
<h1>${esc(title)}</h1>
<p>${passed}/${results.length} passed · ${esc(new Date().toISOString().slice(0, 16).replace("T", " "))} UTC</p>
<nav>${nav}</nav>
${sections.join("\n")}
<script>
  for (const a of document.querySelectorAll(".thumb[data-video]")) {
    const video = a.dataset.video && document.getElementById(a.dataset.video);
    if (!video) continue;
    a.addEventListener("click", (e) => {
      e.preventDefault();
      video.pause();
      video.currentTime = Number(a.dataset.t);
      video.scrollIntoView({ block: "nearest" });
      for (const t of a.parentElement.children) t.classList.toggle("current", t === a);
    });
  }
</script>
</html>`;
  const file = join(root, "report.html");
  writeFileSync(file, html);
  return file;
}
