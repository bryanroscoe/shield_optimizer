// The Launcher tab lists HOME handlers only. YouTube, Plex and the Play Store
// all declare LEANBACK_LAUNCHER, which is how an app gets a tile on the home
// screen, not a claim to be the home screen. Anything else can be tried from
// the Advanced picker, which never disables the stock launcher as a side
// effect.
//
// A fresh snapshot does not list the launcher as a change, and the preview's
// "Now" column is filled in.
//
// Runs against the demo fixture layer. Plex is installed there
// (list_installed_packages) but declares no Home screen, so it must reach the
// picker and must not reach the launcher list.
import { freePort } from "./lib/free-port.mjs";
import assert from "node:assert/strict";
import { dirname, join } from "node:path";
import { mkdir } from "node:fs/promises";
import { fileURLToPath } from "node:url";

const HERE = dirname(fileURLToPath(import.meta.url));
const V2 = join(HERE, "..");
const LEANBACK_ONLY = "com.plexapp.android";

function serverURL(server) {
  const address = server.httpServer?.address();
  if (!address || typeof address === "string") throw new Error("no address");
  const host = address.address.includes(":") ? `[${address.address}]` : address.address;
  return `http://${host}:${address.port}`;
}

function setHarnessEnvironment() {
  const keys = ["VITE_DEMO", "TAURI_DEV_HOST"];
  const previous = new Map(keys.map((k) => [k, { present: Object.hasOwn(process.env, k), value: process.env[k] }]));
  process.env.VITE_DEMO = "1";
  delete process.env.TAURI_DEV_HOST;
  return () => {
    for (const [k, prior] of previous) {
      if (prior.present) process.env[k] = prior.value;
      else delete process.env[k];
    }
  };
}

async function launcherTab(page) {
  await page.getByRole("tab", { name: "Launcher" }).click();
  const rows = page.locator(".launcher-list li");
  await rows.first().waitFor({ timeout: 15000 });

  const listed = await page.locator(".launcher-list .launcher-pkg").allInnerTexts();
  assert.ok(listed.length > 0, "the launcher list has rows");
  assert.ok(
    !listed.includes(LEANBACK_ONLY),
    `a leanback-only app must not be listed as a Home app: ${JSON.stringify(listed)}`,
  );
  const homeAppRows = await rows.filter({ has: page.locator(".tag", { hasText: "HOME APP" }) }).count();
  assert.equal(homeAppRows, 0, "no ordinary app is badged HOME APP in the demo");

  const currentProjectivy = rows.filter({ has: page.locator(".launcher-pkg", { hasText: "com.spocky.projengmenu" }) });
  assert.equal(await currentProjectivy.locator(".current-default").count(), 1);
  assert.equal(
    await currentProjectivy.getByRole("button", { name: "Open the developer's page for Projectivy Launcher in your browser" }).count(),
    1,
    "the current default keeps its source link without offering to disable it",
  );
  assert.equal(
    await currentProjectivy.getByRole("button", { name: "Open Projectivy Launcher's page on github.com in your browser" }).count(),
    1,
    "Projectivy's GitHub releases stay beside its Play listing (#161)",
  );
  const buttonTops = await currentProjectivy.locator(".row-actions > *").evaluateAll((els) =>
    els.map((el) => { const r = el.getBoundingClientRect(); return Math.round((r.top + r.bottom) / 2); }));
  assert.ok(
    Math.max(...buttonTops) - Math.min(...buttonTops) <= 2,
    `a row's actions share one line in a wide window: ${JSON.stringify(buttonTops)}`,
  );

  // The Advanced picker lists every installed app, so the leanback-only app is
  // reachable there — proof the fixture has it and the list above left it out.
  await page.locator("details.home-picker summary").click();
  const picker = page.getByLabel("App to set as Home");
  await picker.waitFor();
  await page.waitForFunction(
    (pkg) => [...document.querySelectorAll("details.home-picker option")].some((o) => o.value === pkg),
    LEANBACK_ONLY,
    { timeout: 10000 },
  );
  const disableStock = page.getByRole("button", { name: "Disable stock launcher" });

  // Picking an app never implies taking over from stock.
  await picker.selectOption(LEANBACK_ONLY);
  assert.equal(await disableStock.isDisabled(), true, "Disable stock launcher is off until the pick is Home");
  await page.getByRole("button", { name: "Set as Home" }).click();
  await page.getByText("doesn't declare a Home screen", { exact: false }).waitFor({ timeout: 10000 });
  assert.equal(await disableStock.isDisabled(), true, "a refused pick still can't disable stock");

  // Once the pick is Home, the takeover is a separate, confirmed step.
  await picker.selectOption("com.spocky.projengmenu");
  assert.equal(await disableStock.isDisabled(), false, "Disable stock launcher is offered when the pick is Home");
  await disableStock.click();
  const confirm = page.getByRole("alertdialog", { name: "Confirm disabling the stock launcher" });
  await confirm.waitFor();
  assert.ok(await confirm.getByRole("button", { name: "Save snapshot first" }).isVisible());
  await confirm.getByRole("button", { name: "Cancel" }).click();
  await confirm.waitFor({ state: "detached" });

  // "Open Play Store on TV" has to say it worked, where the user is looking.
  const missing = rows.filter({ has: page.locator(".tag", { hasText: "MISSING" }) }).first();
  await missing.getByRole("button", { name: "Open Play Store on TV" }).click();
  await page
    .getByText("Opened the Play Store on the TV. Confirm the install there.")
    .waitFor({ timeout: 10000 });
  assert.ok(await missing.getByRole("button", { name: "Source site" }).count() <= 1);
}

async function snapshotTab(page) {
  await page.getByRole("tab", { name: /Snapshot/ }).click();
  assert.ok(await page.locator("#tabpanel-snapshot .beta-tag").isVisible(), "Snapshots are marked Beta");

  // The newest demo snapshot recorded the launcher that is Home right now.
  await page.getByRole("button", { name: "Preview restore" }).first().click();
  const table = page.locator("#tabpanel-snapshot .plan-table");
  await table.waitFor({ timeout: 10000 });

  const launcherRows = table.locator('tr[data-plan-item="launcher"]');
  const launcherRowCount = await launcherRows.count();
  for (let i = 0; i < launcherRowCount; i++) {
    const row = launcherRows.nth(i);
    assert.ok(
      await row.evaluate((el) => el.classList.contains("plan-noop")),
      `a fresh snapshot must not list the launcher as a change: ${await row.innerText()}`,
    );
  }

  const settingRows = table.locator("tbody tr").filter({ hasText: /^(global|secure|system)\./ });
  const settings = await settingRows.evaluateAll((trs) =>
    trs.map((tr) => {
      const cells = [...tr.cells].filter((td) => !td.classList.contains("plan-check-col"));
      return [cells[0].innerText.trim(), cells[1].innerText.trim()];
    }),
  );
  assert.ok(settings.length > 0, "the preview lists settings");
  const blank = settings.filter(([, now]) => now === "" || now === "—");
  assert.deepEqual(blank, [], `every setting row needs a real Now value: ${JSON.stringify(settings)}`);
  // The demo TV has HDMI-CEC on ("1" in the tweaks fixture); the row must say so.
  assert.deepEqual(
    settings.find(([key]) => key === "global.hdmi_control_enabled"),
    ["global.hdmi_control_enabled", "1"],
    `the Now column must carry the device's value: ${JSON.stringify(settings)}`,
  );
  const unchanged = await table.locator("tr.plan-noop").filter({ hasText: /^(global|secure)\./ }).count();
  assert.ok(unchanged > 0, "settings already at the snapshot's value are shown, not hidden");
}

async function exercise({ browser, base }) {
  const page = await browser.newPage({ viewport: { width: 1400, height: 1000 } });
  page.on("dialog", (d) => d.dismiss());
  const pageErrors = [];
  page.on("pageerror", (e) => pageErrors.push(String(e)));
  await page.goto(base, { waitUntil: "networkidle" });
  await page.getByText("NVIDIA SHIELD", { exact: false }).first().click();
  await launcherTab(page);
  await snapshotTab(page);
  assert.deepEqual(pageErrors, [], "the page must not throw");
  console.log(
    "Launcher rows passed: leanback-only app not listed, picker renders and gates the stock takeover, Play Store callout shows, fresh snapshot previews no launcher change with a populated Now column.",
  );
}

/// Rows stay one line tall while the window has room for their buttons. A
/// launcher that isn't the current one has the most: Projectivy's four.
async function rowsShareOneLine({ browser, base }) {
  const page = await browser.newPage({ viewport: { width: 1360, height: 1000 } });
  for (const [home, widths] of [
    ["com.spocky.projengmenu", [1360, 1100, 1024, 940]],
    ["me.efesser.flauncher", [1360, 1100, 1024]],
    ["com.google.android.tvlauncher", [1360, 1100, 1024]],
  ]) {
    await page.goto(base, { waitUntil: "networkidle" });
    await page.evaluate((home) => {
      const original = window.__TAURI_INTERNALS__.invoke;
      window.__TAURI_INTERNALS__.invoke = async (command, args) =>
        command === "current_launcher" ? { package: home, activity: ".MainActivity" } : original(command, args);
    }, home);
    await page.getByText("NVIDIA SHIELD", { exact: false }).first().click();
    await page.getByRole("tab", { name: "Launcher" }).click();
    const current = page.locator(".launcher-list li.is-current .launcher-pkg", { hasText: home });
    await current.waitFor();
    for (const width of widths) {
      await page.setViewportSize({ width, height: 1000 });
      const rows = await page.locator(".launcher-list li").evaluateAll((els) =>
        els.map((el) => [el.querySelector(".launcher-pkg").textContent.trim(), Math.round(el.getBoundingClientRect().height)]));
      const heights = rows.map(([, h]) => h);
      assert.ok(rows.length > 3, "the list has rows to compare");
      assert.ok(
        Math.max(...heights) - Math.min(...heights) <= 2,
        `${width}px, ${home} is Home: every row is one line tall: ${JSON.stringify(rows)}`,
      );
    }
  }
  await page.close();
  console.log("Launcher rows are one line tall from 1024px, whichever launcher is Home.");
}

async function genericHomeStates({ browser, base }) {
  const packageId = "com.gathin.tvhome";
  const name = packageId;
  const evidence = process.env.LAUNCHER_CURATION_EVIDENCE === "1";
  const dir = join(V2, "evidence/launcher-curation-2026-10-23");
  if (evidence) await mkdir(dir, { recursive: true });
  const context = await browser.newContext({ viewport: { width: 1280, height: 900 }, ...(evidence ? { recordVideo: { dir: join(dir, "raw"), size: { width: 1280, height: 900 } } } : {}) });
  const page = await context.newPage();
  try {
    for (const state of ["missing", "installed", "disabled", "current"]) {
      await page.goto(base, { waitUntil: "networkidle" });
      await page.evaluate(() => {
        const original = window.__TAURI_INTERNALS__.invoke;
        window.__TAURI_INTERNALS__.invoke = async (command, args) => {
          const result = await original(command, args);
          const state = window.genericHomeState;
          if (command === "list_launchers" && state && state !== "missing") return [...result, {
            entry: { name: "com.gathin.tvhome", package: "com.gathin.tvhome", source_url: null, disable_with: [] },
            installed: true, enabled: state !== "disabled", stock: false, other: true, setup_helper: false,
          }];
          if (command === "current_launcher" && state === "current") return { package: "com.gathin.tvhome", activity: ".MainActivity" };
          return result;
        };
      });
      await page.evaluate(state => { window.genericHomeState = state; }, state);
      await page.getByText("NVIDIA SHIELD", { exact: false }).first().click();
      await page.getByRole("tab", { name: "Launcher" }).click();
      const row = page.locator(".launcher-list li").filter({ has: page.locator(".launcher-pkg", { hasText: packageId }) });
      await page.locator(".launcher-list li").first().waitFor();
      if (state === "missing") {
        assert.equal(await row.count(), 0, "uncurated missing packages have no recommendation");
      } else {
        await row.waitFor();
        assert.equal(await row.count(), 1);
        assert.equal(await row.locator(".launcher-name").innerText(), name);
        const tags = await row.locator(".tag").allTextContents();
        assert.equal(tags.includes("MISSING"), state === "missing");
        assert.equal(tags.includes("INSTALLED"), false);
        assert.equal(tags.includes("DISABLED"), state === "disabled");
        assert.equal(tags.includes("ACTIVE"), state === "current");
        assert.equal(tags.includes("HOME APP"), true);
        assert.equal(await row.getByRole("button", { name: "Enable", exact: true }).count(), state === "disabled" ? 1 : 0);
        assert.equal(await row.getByRole("button", { name: "Set as default", exact: true }).count(), state === "installed" ? 1 : 0);
        assert.equal(await row.getByRole("button", { name: "Enable & set default", exact: true }).count(), state === "disabled" ? 1 : 0);
        assert.equal(await row.locator(".current-default").count(), state === "current" ? 1 : 0);
        assert.equal(await row.getByRole("button", { name: /Open the developer/ }).count(), 0);
      }
      if (evidence) {
        if (state !== "missing") await row.scrollIntoViewIfNeeded();
        await page.evaluate(state => {
          const label = document.createElement("div"); label.textContent = `SIMULATED CATALOG STATE: ${state} — no real device`;
          label.style.cssText = "position:fixed;top:0;right:0;z-index:99999;padding:8px;background:#1a2540;color:white;font:14px sans-serif";
          document.body.appendChild(label);
        }, state);
        await page.screenshot({ path: join(dir, `${state}-simulated.png`), animations: "disabled" });
        await page.waitForTimeout(650);
      }
    }
    const video = page.video();
    await context.close();
    if (evidence) await video.saveAs(join(dir, "launcher-states-simulated.webm"));
  } finally { await context.close(); }
  console.log("Uncurated package: absent recommendation and generic installed/disabled/current HOME states pass.");
}

// With the Home app unknown, any stock row could be the only Home screen, so
// its Disable is off with a visible reason; the rest of the list still loads.
async function stockDisableNeedsKnownHome({ browser, base }) {
  const stock = "com.google.android.tvlauncher";
  const page = await browser.newPage({ viewport: { width: 1280, height: 900 } });
  const pageErrors = [];
  page.on("pageerror", (e) => pageErrors.push(String(e)));
  try {
    for (const mode of ["known", "unread", "none"]) {
      await page.goto(base, { waitUntil: "networkidle" });
      await page.evaluate((mode) => {
        const original = window.__TAURI_INTERNALS__.invoke;
        window.launcherCalls = [];
        window.__TAURI_INTERNALS__.invoke = async (command, args) => {
          window.launcherCalls.push(command);
          if (command === "current_launcher" && mode === "unread") throw new Error("Simulated: neither Home source answered");
          if (command === "current_launcher" && mode === "none") return { package: null, activity: null };
          return original(command, args);
        };
      }, mode);
      await page.getByText("NVIDIA SHIELD", { exact: false }).first().click();
      await page.getByRole("tab", { name: "Launcher" }).click();
      const row = page.locator(".launcher-list li").filter({ has: page.locator(".launcher-pkg", { hasText: stock }) });
      await row.waitFor({ timeout: 15000 });
      assert.equal(await page.locator("#tabpanel-launcher > .error").count(), 0, `${mode}: the list still shows`);
      const disable = row.getByRole("button", { name: "Disable", exact: true });
      const reason = row.locator(".launcher-blocked");
      if (mode === "known") {
        assert.equal(await disable.isDisabled(), false, "stock Disable is offered once Home is known");
        assert.equal(await reason.count(), 0);
        continue;
      }
      assert.equal(await disable.isDisabled(), true, `${mode}: stock Disable is off while Home is unknown`);
      assert.match(await reason.innerText(), /Disable is off until the TV reports its current Home app/);
      assert.ok(await reason.isVisible(), `${mode}: the reason is visible, not hover-only`);
      assert.equal(await disable.getAttribute("aria-describedby"), await reason.getAttribute("id"));
      const projectivy = page.locator(".launcher-list li").filter({ has: page.locator(".launcher-pkg", { hasText: "com.spocky.projengmenu" }) });
      assert.equal(await projectivy.getByRole("button", { name: "Disable", exact: true }).isDisabled(), false, "a non-stock launcher keeps its Disable");
      const calls = await page.evaluate(() => window.launcherCalls);
      assert.equal(calls.filter((c) => c === "disable_launcher").length, 0);
    }
    assert.deepEqual(pageErrors, [], "the page must not throw");
  } finally {
    await page.close();
  }
  console.log("Stock Disable: offered with a known Home app; off with a visible reason when the Home read fails or names none.");
}

async function main() {
  const restore = setHarnessEnvironment();
  let server, browser;
  try {
    const { createServer } = await import("vite");
    const { chromium } = await import("playwright");
    server = await createServer({ root: V2, server: { host: "127.0.0.1", port: await freePort(), strictPort: true, hmr: false } });
    await server.listen();
    browser = await chromium.launch();
    await exercise({ browser, base: serverURL(server) });
    await rowsShareOneLine({ browser, base: serverURL(server) });
    await genericHomeStates({ browser, base: serverURL(server) });
    await stockDisableNeedsKnownHome({ browser, base: serverURL(server) });
  } finally {
    await browser?.close().catch((e) => console.error("browser cleanup failed", e));
    await server?.close().catch((e) => console.error("Vite cleanup failed", e));
    restore();
  }
}

main().catch((error) => {
  console.error(error);
  process.exitCode = 1;
});
