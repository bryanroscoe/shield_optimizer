import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { after, before, test } from "node:test";
import { chromium } from "playwright";
import { startViteServer } from "./helpers/vite-harness.mjs";

process.env.VITE_DEMO = "1";
const { version } = JSON.parse(await readFile(new URL("../src-tauri/tauri.conf.json", import.meta.url), "utf8"));
let server, browser, origin;
before(async () => {
  ({ server, origin } = await startViteServer({ whatsNewSeen: false }));
  browser = await chromium.launch();
});
after(async () => {
  await browser?.close();
  await server?.close();
});

test("whatsNew helpers order semver, parse sections, and decide arrival honestly", async () => {
  const mod = await import("../src/lib/whatsNew.ts");
  assert.equal(mod.compareSemver("0.1.8", "0.1.7") > 0, true);
  assert.equal(mod.compareSemver("0.1.10", "0.1.9") > 0, true);
  assert.equal(mod.compareSemver("0.1.8", "0.1.8"), 0);
  assert.equal(mod.compareSemver("0.1.8-beta.1", "0.1.8") < 0, true);
  assert.deepEqual(
    mod.decideWhatsNewArrival({ running: "0.1.8", seenVersion: null, hasNotes: true, usedBefore: false }),
    { show: false, record: "0.1.8" },
  );
  assert.deepEqual(
    mod.decideWhatsNewArrival({ running: "0.1.8", seenVersion: null, hasNotes: true, usedBefore: true }),
    { show: true, record: null },
  );
  assert.deepEqual(
    mod.decideWhatsNewArrival({ running: "0.1.8", seenVersion: "0.1.8", hasNotes: true, usedBefore: true }),
    { show: false, record: null },
  );
  assert.deepEqual(
    mod.decideWhatsNewArrival({ running: "0.1.7", seenVersion: "0.1.8", hasNotes: true, usedBefore: true }),
    { show: false, record: null },
  );
  assert.deepEqual(
    mod.decideWhatsNewArrival({ running: "0.1.8", seenVersion: "0.1.7", hasNotes: false, usedBefore: true }),
    { show: false, record: "0.1.8" },
  );
  assert.deepEqual(
    mod.decideWhatsNewArrival({ running: "0.1.8", seenVersion: "0.1.7", hasNotes: true, usedBefore: true }),
    { show: true, record: null },
  );
  const parsed = mod.parseWhatsNewText(
    "New: experimental screen view (e.g. 1 fps). Setup warns on mobile data.\n\nFixes: blank screen on old WebView; tidier setup.",
  );
  assert.equal(parsed.length, 2);
  assert.equal(parsed[0].heading, "New");
  assert.equal(parsed[0].items.length, 2);
  assert.equal(parsed[1].heading, "Fixes");
  assert.deepEqual(parsed[1].items, ["Blank screen on old WebView", "Tidier setup."]);
});

async function openApp(t, { seen = null, savedTv = false, connect = false, pro = false, noticeUnread = false } = {}) {
  const context = await browser.newContext({
    viewport: { width: 390, height: 844 },
    isMobile: true,
    hasTouch: true,
  });
  const page = await context.newPage();
  page.setDefaultTimeout(10000);
  t.after(() => context.close());
  await page.addInitScript(({ seen, savedTv }) => {
    localStorage.clear();
    localStorage.setItem("atv.autoConnect.v1", "0");
    if (seen !== null) localStorage.setItem("atv.whatsNewSeen.v1", seen);
    if (savedTv) {
      localStorage.setItem("atv.savedDevices.v1", JSON.stringify([
        { host: "192.168.1.42", connectPort: 5555, name: "Living Room TV", hardwareId: "HW-1", lastUsed: "2026-12-01T00:00:00Z" },
      ]));
    }
  }, { seen, savedTv });
  if (noticeUnread) {
    await page.route("**/src/lib/demo-mock.ts*", async (route) => {
      const response = await route.fetch();
      await route.fulfill({ response, body: (await response.text()).replaceAll("notice_seen: true", "notice_seen: false") });
    });
  }
  await page.goto(origin, { waitUntil: "networkidle" });
  if (connect) {
    await page.evaluate(async ({ pro }) => {
      const { session } = await import("/src/lib/session.svelte.ts");
      const { router } = await import("/src/lib/router.svelte.ts");
      if (pro) session.entitlement = "pro";
      await session.connect("192.168.1.42", 5555);
      router.reset("dashboard");
    }, { pro });
  }
  return page;
}

test("What's New stays closed on first launch and records running version", async (t) => {
  const page = await openApp(t, { seen: null });
  assert.equal(await page.getByRole("dialog", { name: /What's new/ }).count(), 0);
  assert.equal(await page.evaluate(() => localStorage.getItem("atv.whatsNewSeen.v1")), version);
});

test("What's New opens for a phone that used the app before versions were recorded", async (t) => {
  const page = await openApp(t, { savedTv: true });
  await page.getByRole("dialog", { name: `What's new in v${version}` }).waitFor();
});

test("What's New waits while the notice about anonymous reports is unread", async (t) => {
  const page = await openApp(t, { seen: "0.0.1", noticeUnread: true });
  await page.getByRole("button", { name: "Turn off reports" }).waitFor();
  await page.waitForTimeout(200);
  assert.equal(await page.getByRole("dialog", { name: /What's new/ }).count(), 0);
  assert.equal(await page.evaluate(() => localStorage.getItem("atv.whatsNewSeen.v1")), "0.0.1");
});

test("What's New opens once on upgrade, dismisses cleanly, and opens from More > About", async (t) => {
  const page = await openApp(t, { seen: "0.0.1" });
  const dialog = page.getByRole("dialog", { name: `What's new in v${version}` });
  await dialog.waitFor();
  assert.ok((await dialog.locator("li").count()) > 0, "the bundled notes are listed");
  assert.equal(await page.evaluate(() => localStorage.getItem("atv.whatsNewSeen.v1")), "0.0.1");
  await dialog.getByRole("button", { name: "Got it", exact: true }).click();
  await dialog.waitFor({ state: "detached" });
  assert.equal(await page.evaluate(() => localStorage.getItem("atv.whatsNewSeen.v1")), version);

  await page.evaluate(async () => {
    const { session } = await import("/src/lib/session.svelte.ts");
    const { router } = await import("/src/lib/router.svelte.ts");
    await session.connect("192.168.1.42", 5555);
    router.reset("more");
  });
  await page.getByRole("button", { name: "What's new", exact: true }).click();
  const history = page.getByRole("dialog", { name: "What's new" });
  await history.waitFor();
  await history.getByText("Current", { exact: true }).waitFor();
  assert.equal(await history.locator(".wn-ver").first().innerText(), "v" + version, "unreleased notes stay hidden");
  await history.getByRole("button", { name: "Done", exact: true }).click();
  await history.waitFor({ state: "detached" });
});

test("Dashboard Optimize CTA, compact Pro card, inline ? help, Performance link, and TV mode warning", async (t) => {
  const page = await openApp(t, { seen: version, connect: true, pro: true });
  await page.getByRole("button", { name: /Optimize/ }).waitFor();
  assert.equal(await page.getByText("Review apps", { exact: true }).count(), 0);
  assert.equal(await page.getByText("Review app choices", { exact: true }).count(), 0);

  await page.evaluate(async () => {
    const { router } = await import("/src/lib/router.svelte.ts");
    router.navigate("more");
  });
  await page.getByRole("heading", { name: "More", exact: true }).waitFor();
  const card = page.locator(".more-card.pro-compact");
  await card.waitFor();
  assert.equal(await card.getByText(/Source:/).count(), 0);

  // Recovery compact ? sits inline with the Recovery label.
  const recoveryHelp = page.getByRole("button", { name: "About emergency recovery", exact: true });
  await recoveryHelp.waitFor();
  assert.equal(await recoveryHelp.evaluate((el) => el.classList.contains("compact")), true);

  // Performance & memory tuning reveals Open in Tweaks link when turned on.
  await page.getByRole("switch", { name: /Performance & memory tuning/ }).click();
  const openTweaks = page.getByRole("button", { name: /Open in Tweaks/ });
  await openTweaks.waitFor();

  // TV mode warns on non-TV devices before enabling.
  await page.getByRole("switch", { name: /TV mode \(10-foot layout\)/ }).click();
  const warn = page.getByRole("dialog", { name: "Turn on TV mode on this device?" });
  await warn.waitFor();
  await warn.getByRole("button", { name: "Cancel", exact: true }).click();
  await warn.waitFor({ state: "detached" });
  assert.equal(
    await page.getByRole("switch", { name: /TV mode \(10-foot layout\)/ }).getAttribute("aria-checked"),
    "false",
  );
  await openTweaks.click();
  await page.getByRole("heading", { name: "Tweaks", exact: true }).waitFor();
});
