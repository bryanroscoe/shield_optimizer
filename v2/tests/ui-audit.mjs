// The e2e UI audit (e2e/lib/audit.mjs) reports each kind of fault on a page
// built to have it, and stays quiet on the deliberate look-alikes: an
// ellipsis, a scrolling list, a visually hidden label, a clear button inside
// a search field, a row scrolled under its list's header, a sheet that scrolls.
//
// Run via `npm run test:ui-audit` from v2/.

import assert from "node:assert/strict";
import { chromium } from "playwright";

import { auditPage } from "../e2e/lib/audit.mjs";

const FAULTS = `<!doctype html><meta charset="utf-8"><style>
  body { margin: 0; font: 16px sans-serif; } section { margin: 8px; }
</style>
<section><div id="wide" style="width: 2000px; height: 10px"></div></section>
<section><div style="width: 80px; overflow: hidden; white-space: nowrap"><span id="cut">A label much too long for its box</span></div></section>
<section style="position: relative; height: 40px">
  <button id="a" style="position: absolute; left: 0; width: 120px">First</button>
  <button id="b" style="position: absolute; left: 60px; width: 120px">Second</button>
</section>
<section><div style="width: 100px; overflow: hidden"><button id="clip" style="margin-left: 60px; width: 100px">Clipped</button></div></section>
<section><button id="nameless"><svg width="16" height="16"></svg></button></section>
<section><img id="broken" src="/missing.png" width="20" height="20" alt="x"></section>
<section><p id="undef">Free space: undefined GB</p><p id="obj">[object Object]</p></section>`;

const QUIET = `<!doctype html><meta charset="utf-8"><style>
  body { margin: 0; font: 16px sans-serif; } section { margin: 8px; }
  .sr { position: absolute; width: 1px; height: 1px; overflow: hidden; clip: rect(0 0 0 0); white-space: nowrap; }
</style>
<section><div style="width: 80px; overflow: hidden; white-space: nowrap; text-overflow: ellipsis">A label much too long for its box</div></section>
<section><div style="width: 80px; overflow-x: auto; white-space: nowrap">A label much too long for its box</div></section>
<section><span class="sr">Hidden label for screen readers only</span></section>
<section style="position: relative; width: 240px">
  <input aria-label="Search" style="width: 220px; padding-right: 28px">
  <button aria-label="Clear" style="position: absolute; right: 24px; top: 2px; width: 20px; height: 18px"></button>
</section>
<section style="width: 300px">
  <div style="display: flex; justify-content: space-between; height: 30px"><span>Apps</span><button>Refresh</button></div>
  <div id="list" style="height: 60px; overflow-y: auto">
    ${Array.from({ length: 8 }, (_, i) => `<div style="height: 30px; display: flex; justify-content: flex-end"><button>Open ${i}</button></div>`).join("")}
  </div>
</section>
<section><pre>value: null</pre><p>Nullable and NaN-free</p></section>
<div style="position: fixed; left: 0; right: 0; bottom: 0; height: 120px; overflow-y: auto">
  <div style="height: 300px"></div><button>Bottom of sheet</button>
</div>`;

const browser = await chromium.launch();
try {
  const page = await browser.newPage({ viewport: { width: 800, height: 600 } });
  // A made-up origin, so the broken image has a URL to fail on.
  await page.route("http://audit.test/**", (r) => {
    const path = new URL(r.request().url()).pathname;
    if (path === "/faults") return r.fulfill({ contentType: "text/html", body: FAULTS });
    if (path === "/quiet") return r.fulfill({ contentType: "text/html", body: QUIET });
    return r.fulfill({ status: 404, body: "" });
  });
  await page.goto("http://audit.test/faults");
  const found = await auditPage(page, "test");
  const has = (kind, text) => found.some((f) => f.kind === kind && (!text || f.where.includes(text) || f.text.includes(text)));
  assert.ok(has("page-overflow", "#wide"), "a 2000px box makes the page scroll sideways");
  assert.ok(has("clipped-text", "#cut"), "text cut by an overflow: hidden box");
  assert.ok(has("control-overlap", "First"), "two buttons on top of each other");
  assert.ok(has("control-cut", "#clip"), "a button cut by its box");
  assert.ok(has("unnamed-control", "#nameless"), "an icon button without a name");
  assert.ok(has("broken-image", "#broken"), "an image that failed to load");
  assert.ok(has("literal-value", "#undef") && has("literal-value", "#obj"), "undefined and [object Object] in text");

  await page.goto("http://audit.test/quiet");
  await page.locator("#list").evaluate((el) => (el.scrollTop = 120));
  const quiet = await auditPage(page, "test");
  assert.deepEqual(quiet, [], "deliberate look-alikes are not reported");
  console.log("UI audit: every fault kind found, no finding on the deliberate cases.");
} finally {
  await browser.close();
}
