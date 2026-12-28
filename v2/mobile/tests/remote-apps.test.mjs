// The Remote's Open app sheet on the phone: a sheet of the TV's launchable apps by
// name, Open through the Remote's queue, and up to eight pinned shortcuts on
// the remote, filed under the TV's hardware id (never its address).
// SIMULATED: demo fixtures, no phone or TV. The phone app has one (dark) theme.
import assert from "node:assert/strict";
import { mkdir } from "node:fs/promises";
import { after, before, test } from "node:test";
import { chromium } from "playwright";
import { startViteServer } from "./helpers/vite-harness.mjs";

process.env.VITE_DEMO = "1";
const evidence = process.env.MOBILE_REMOTE_APPS_EVIDENCE;
const KEY = "atvopt.remotePins";
let server, browser, origin;
before(async () => {
  ({ server, origin } = await startViteServer());
  browser = await chromium.launch();
  if (evidence) await mkdir(evidence, { recursive: true });
});
after(async () => { await browser?.close(); await server?.close(); });

async function open(t, { width = 412, scale = 1, pins = null, hardwareId = "default", launchFails = false, launchRejects = false, video = false } = {}) {
  const context = await browser.newContext({ viewport: { width, height: 860 }, isMobile: true, hasTouch: true,
    ...(video && evidence ? { recordVideo: { dir: `${evidence}/raw`, size: { width, height: 860 } } } : {}) });
  const page = await context.newPage();
  page.setDefaultTimeout(10000);
  t.after(() => context.close());
  await page.addInitScript(({ pins, KEY }) => {
    localStorage.clear();
    localStorage.setItem("atv.autoConnect.v1", "0");
    if (pins) localStorage.setItem(KEY, JSON.stringify(pins));
  }, { pins, KEY });
  await page.goto(origin, { waitUntil: "networkidle" });
  const id = await page.evaluate(async ({ scale, hardwareId, launchFails, launchRejects }) => {
    const { session } = await import("/src/lib/session.svelte.ts");
    const { router } = await import("/src/lib/router.svelte.ts");
    window.session = session;
    const invoke = window.__TAURI_INTERNALS__.invoke;
    window.appCalls = [];
    window.__TAURI_INTERNALS__.invoke = async (command, args) => {
      window.appCalls.push({ command, args });
      if (command === "launch_app" && launchRejects) throw new Error("SIMULATED transport dropped");
      if (command === "launch_app" && launchFails) {
        return { ok: false, transport: "shell", message: "Starting: Intent { … }\nError: Activity not started, unable to resolve Intent { … }" };
      }
      const result = await invoke(command, args);
      if (command === "list_devices" && hardwareId !== "default") {
        return result.map((d) => ({ ...d, properties: { ...(d.properties ?? {}), serial_number: hardwareId ?? undefined } }));
      }
      return result;
    };
    await session.connect("192.168.1.42", 5555);
    router.reset("remote");
    if (scale > 1) document.documentElement.style.fontSize = `${16 * scale}px`;
    const label = document.createElement("div");
    label.textContent = "SIMULATION · demo fixtures · no phone or TV";
    label.style.cssText = "position:fixed;inset:0 0 auto;z-index:99999;background:#182238;color:white;padding:4px;font:10px sans-serif;text-align:center";
    document.body.append(label);
    return session.connectedDevice?.properties?.serial_number ?? null;
  }, { scale, hardwareId, launchFails, launchRejects });
  await page.getByRole("heading", { name: "Remote", exact: true }).waitFor();
  return { page, id };
}

const calls = (page, command) => page.evaluate((c) => window.appCalls.filter((x) => x.command === c), command);
const labels = async (locator) => (await locator.allInnerTexts()).map((t) => t.split("\n").pop().trim());

for (const [width, scale] of [[412, 1], [320, 1], [320, 2]]) {
  test(`Apps sheet opens, launches and pins at ${width}px / ${scale * 100}% text`, async (t) => {
    const { page, id } = await open(t, { width, scale, video: width === 412 && scale === 1 });
    assert.ok(id, "the demo TV reports a hardware id");
    const appsKey = page.locator("[data-shortcuts] .apps-key");
    assert.equal(await appsKey.locator(".dock-label").innerText(), "Open or pin an app");
    assert.ok((await page.locator("[data-shortcuts]").boundingBox()).height <= 48 * scale, "no pins is one slim row");
    assert.ok((await appsKey.boundingBox()).height >= 44);
    assert.equal((await calls(page, "list_launchable_apps")).length, 0, "nothing is read until the sheet is used");
    await appsKey.tap();
    const sheet = page.getByRole("dialog", { name: "Open an app" });
    await sheet.locator("li.app-item").first().waitFor();
    const names = await sheet.locator(".app-name").allInnerTexts();
    assert.deepEqual(names.slice(0, 3), ["Amazon Prime Video", "Crunchyroll", "Netflix"]);
    const unnamed = await sheet.locator('li[data-app="com.example.homecam"]').innerText();
    assert.equal(unnamed.split("com.example.homecam").length - 1, 1, "an unnamed app shows its package once");
    for (const b of await sheet.locator("button").all()) {
      if (await b.isVisible()) assert.ok((await b.boundingBox()).height >= 44, "touch targets are at least 44px");
    }
    const box = await sheet.boundingBox();
    assert.ok(box.x >= 0 && box.x + box.width <= width + 1, "the sheet fits the screen");
    const clipped = await sheet.evaluate((el) => [...el.querySelectorAll("button, .app-name, h3")]
      .filter((n) => n.scrollWidth > n.clientWidth + 1).map((n) => n.textContent.trim()));
    assert.deepEqual(clipped, [], "nothing is clipped");
    if (evidence) await page.screenshot({ path: `${evidence}/sheet-${width}-${scale * 100}.png` });

    await sheet.getByRole("searchbox", { name: "Search apps" }).fill("you");
    assert.deepEqual(await sheet.locator(".app-name").allInnerTexts(), ["YouTube"]);
    await sheet.getByRole("searchbox", { name: "Search apps" }).fill("");

    await sheet.getByRole("button", { name: "Open Netflix", exact: true }).tap();
    await sheet.getByText("Opened Netflix.", { exact: true }).waitFor();
    assert.equal((await calls(page, "launch_app"))[0].args.package, "com.netflix.ninja");

    for (const name of ["Netflix", "YouTube", "Plex"]) await sheet.getByRole("button", { name: `Pin ${name}`, exact: true }).tap();
    await sheet.getByText("Pinned Plex to Remote.", { exact: true }).waitFor();
    await sheet.getByText("3 of 8 pinned to Remote").waitFor();
    assert.deepEqual(await page.evaluate((k) => JSON.parse(localStorage.getItem(k)), KEY),
      { [id]: ["com.netflix.ninja", "com.google.android.youtube.tv", "com.plexapp.android"] }, "filed under the hardware id");
    await sheet.getByRole("button", { name: "Done", exact: true }).tap();
    await sheet.waitFor({ state: "detached" });
    assert.equal(await appsKey.evaluate((el) => el === document.activeElement), true, "focus returns to the sheet button");

    const shortcuts = page.locator("[data-shortcuts]");
    assert.deepEqual(await labels(shortcuts.getByRole("button")), ["Netflix", "YouTube", "Plex", "More apps"]);
    await shortcuts.locator('button[aria-label="Open Netflix"] img.dock-icon-img').waitFor();
    await shortcuts.locator('button[aria-label="Open YouTube"] img.dock-icon-img').waitFor();
    await shortcuts.locator('button[aria-label="Open Plex"] img.dock-icon-img').waitFor();
    const cachedIcons = await page.evaluate(() => JSON.parse(localStorage.getItem("atvopt.appIcons.v1") || "{}"));
    assert.ok(cachedIcons[id]?.["com.netflix.ninja"]?.base64, "real/demo icon cached under verified hardware id");
    for (const b of await shortcuts.getByRole("button").all()) {
      const r = await b.boundingBox();
      assert.ok(r.x >= 0 && r.x + r.width <= width + 1 && r.height >= 44, "shortcuts fit and are tappable");
    }
    const split = await shortcuts.evaluate((row) => [...row.querySelectorAll(".dock-label")].filter((el) => {
      // A name is split mid-word when one word's text spans more than one line box.
      const range = document.createRange();
      return [...el.childNodes].filter((n) => n.nodeType === 3).some((n) => {
        let at = 0;
        for (const word of n.textContent.split(/(\s+)/)) {
          if (word.trim()) {
            range.setStart(n, at);
            range.setEnd(n, at + word.length);
            if (range.getClientRects().length > 1) return true;
          }
          at += word.length;
        }
        return false;
      });
    }).map((el) => el.textContent.trim()));
    assert.deepEqual(split, [], "no app name breaks mid-word");
    if (evidence) {
      await shortcuts.scrollIntoViewIfNeeded();
      await page.screenshot({ path: `${evidence}/remote-${width}-${scale * 100}.png` });
    }
    await shortcuts.getByRole("button", { name: "Open Plex", exact: true }).tap();
    await page.waitForFunction(() => window.appCalls.filter((c) => c.command === "launch_app").length === 2);
    assert.equal((await calls(page, "launch_app"))[1].args.package, "com.plexapp.android");
    if (evidence && width === 412 && scale === 1) {
      const video = page.video();
      await page.context().close();
      await video.saveAs(`${evidence}/remote-apps-mobile-simulated.webm`);
    }
  });
}

test("pins are per TV, survive a reload and are named from one read", async (t) => {
  const { page, id } = await open(t, { pins: null });
  const store = { [id]: ["com.plexapp.android", "com.example.homecam"], "OTHER-TV": ["com.netflix.ninja"] };
  const again = await open(t, { pins: store });
  const shortcuts = again.page.locator("[data-shortcuts]");
  await shortcuts.getByRole("button", { name: "Open Plex", exact: true }).waitFor();
  await shortcuts.locator('button[aria-label="Open Plex"] img.dock-icon-img').waitFor();
  await shortcuts.locator('button[aria-label="Open com.example.homecam"] .dock-icon-fallback').waitFor();
  assert.deepEqual(await labels(shortcuts.getByRole("button")), ["Plex", "com.example.homecam", "More apps"]);
  assert.equal((await calls(again.page, "list_launchable_apps")).length, 1);
  void page;

  const other = await open(t, { pins: { [id]: ["com.plexapp.android"] }, hardwareId: "ANOTHER-TV" });
  await other.page.getByRole("button", { name: "Open or pin an app", exact: true }).waitFor();
  assert.deepEqual(await labels(other.page.locator("[data-shortcuts]").getByRole("button")), ["Open or pin an app"], "pins never follow another TV");
});

test("a TV with no hardware id keeps pins for the open screen only", async (t) => {
  const { page, id } = await open(t, { hardwareId: null });
  assert.equal(id, null);
  await page.getByRole("button", { name: "Open or pin an app", exact: true }).tap();
  const sheet = page.getByRole("dialog", { name: "Open an app" });
  await sheet.getByRole("button", { name: "Pin Plex", exact: true }).tap();
  await sheet.getByText("Pinned Plex until you leave Remote.", { exact: true }).waitFor();
  await sheet.getByRole("button", { name: "Done", exact: true }).tap();
  await page.getByRole("button", { name: "Open Plex", exact: true }).waitFor();
  assert.equal(await page.evaluate((k) => localStorage.getItem(k), KEY), null, "nothing stored without an id");
  assert.equal(await page.evaluate(() => localStorage.getItem("atvopt.appIcons.v1")), null, "no icons cached without an id");
  assert.equal(await page.evaluate(() => localStorage.getItem("atvopt.tvApps.v1")), null, "no app list cached without an id");
});

test("a launch the TV refuses says so in words", async (t) => {
  const { page } = await open(t, { launchFails: true });
  await page.getByRole("button", { name: "Open or pin an app", exact: true }).tap();
  const sheet = page.getByRole("dialog", { name: "Open an app" });
  await sheet.getByRole("button", { name: "Open Plex", exact: true }).tap();
  await sheet.getByText("Couldn't open Plex. Error: Activity not started, unable to resolve Intent { … }").waitFor();
});

test("a launch that fails in transit says so in the sheet, and on the Remote from a shortcut", async (t) => {
  const { page, id } = await open(t, { launchRejects: true });
  await page.getByRole("button", { name: "Open or pin an app", exact: true }).tap();
  const sheet = page.getByRole("dialog", { name: "Open an app" });
  await sheet.getByRole("button", { name: "Open Plex", exact: true }).tap();
  await sheet.getByText("Couldn't open Plex. Error: SIMULATED transport dropped").waitFor();
  await sheet.getByRole("button", { name: "Pin Plex", exact: true }).tap();
  await sheet.getByRole("button", { name: "Done", exact: true }).tap();
  await page.getByRole("button", { name: "Open Plex", exact: true }).tap();
  await page.locator(".remote-message").getByText("Couldn't open Plex. Error: SIMULATED transport dropped").waitFor();
  void id;
});

const EIGHT = ["com.netflix.ninja", "com.google.android.youtube.tv", "com.plexapp.android", "com.amazon.amazonvideo.livingroom",
  "com.crunchyroll.crunchyroid", "org.videolan.vlc", "com.example.homecam", "com.example.removed"];

for (const [width, scale] of [[320, 1], [384, 1], [412, 1], [320, 2]]) {
  test(`the dock fits 0 to 8 shortcuts at ${width}px / ${scale * 100}% text`, async (t) => {
    const { id } = await open(t, { width, scale });
    for (const count of [1, 3, 4, 8]) {
      const { page } = await open(t, { width, scale, pins: { [id]: EIGHT.slice(0, count) } });
      const dock = page.locator("[data-shortcuts]");
      await dock.getByRole("button", { name: "Open Netflix", exact: true }).waitFor();
      assert.equal(await dock.getByRole("button").count(), count + 1);
      const layout = await dock.evaluate((el) => ({
        pageWidth: Math.max(document.documentElement.scrollWidth, innerWidth),
        out: [...el.querySelectorAll("button")].filter((b) => {
          const r = b.getBoundingClientRect();
          return r.left < 0 || r.right > document.documentElement.clientWidth + 1 || r.height < 44;
        }).length,
        clipped: [...el.querySelectorAll(".dock-label")]
          .filter((l) => l.scrollWidth > l.clientWidth + 1 || l.scrollHeight > l.clientHeight + 1).map((l) => l.textContent.trim()),
        crunchyroll: [...el.querySelectorAll('[aria-label="Open Crunchyroll"] .dock-label')]
          .map((l) => { const r = document.createRange(); r.selectNodeContents(l); return new Set([...r.getClientRects()].map((c) => Math.round(c.top))).size; }),
      }));
      assert.ok(layout.pageWidth <= width, `no horizontal page scroll with ${count} (${layout.pageWidth})`);
      assert.equal(layout.out, 0, `every tile fits and is tappable with ${count}`);
      assert.deepEqual(layout.clipped, []);
      for (const lines of layout.crunchyroll) assert.equal(lines, 1, "a one-word name stays on one line");
      if (evidence) await dock.screenshot({ path: `${evidence}/dock-${width}-${scale * 100}-${count}.png` });
    }
  });
}

test("a ninth pin is refused in words, and unpinning makes room", async (t) => {
  const { id } = await open(t);
  const { page } = await open(t, { pins: { [id]: EIGHT } });
  await page.getByRole("button", { name: "More apps", exact: true }).tap();
  const sheet = page.getByRole("dialog", { name: "Open an app" });
  await sheet.getByText("8 of 8 pinned to Remote").waitFor();
  await sheet.getByRole("button", { name: "Pin com.example.phoneonly", exact: true }).tap();
  await sheet.getByText("Remote holds 8 pinned apps. Unpin one first.", { exact: true }).waitFor();
  const stored = () => page.evaluate((k) => JSON.parse(localStorage.getItem(k)), KEY);
  assert.deepEqual(await stored(), { [id]: EIGHT }, "nothing changed");

  // A pinned app the TV no longer lists can still be taken off Remote.
  const pinned = sheet.locator('[data-section="pinned"]');
  assert.equal(await pinned.locator("li").count(), 8);
  const unpin = pinned.getByRole("button", { name: "Unpin com.example.removed", exact: true });
  await unpin.focus();
  await page.keyboard.press("Enter");
  await sheet.getByText("Unpinned com.example.removed.", { exact: true }).waitFor();
  assert.equal(await page.evaluate(() => document.activeElement?.getAttribute("aria-label")), "Pin com.example.removed", "the row and its focus stay put");
  await sheet.getByRole("button", { name: "Pin com.example.phoneonly", exact: true }).tap();
  await sheet.getByText("Pinned com.example.phoneonly to Remote.", { exact: true }).waitFor();
  assert.deepEqual(await stored(), { [id]: [...EIGHT.slice(0, 7), "com.example.phoneonly"] });
});

const LISTS = "atvopt.tvApps.v1";

test("an app list read over ADB is kept only for the TV that answered", async (t) => {
  const { page, id } = await open(t);
  const kept = () => page.evaluate((k) => JSON.parse(localStorage.getItem(k) ?? "null"), LISTS);
  await page.getByRole("button", { name: "Open or pin an app", exact: true }).tap();
  await page.waitForFunction((k) => localStorage.getItem(k), LISTS);
  const [list, ...rest] = await kept();
  assert.equal(rest.length, 0);
  assert.equal(list.id, id, "filed under the hardware id");
  assert.ok(Math.abs(Date.now() - list.readAt) < 60_000);
  assert.deepEqual(list.apps.find((a) => a.package === "com.plexapp.android"), { package: "com.plexapp.android", name: "Plex" });
  assert.ok(!JSON.stringify(list).includes("192.168."), "no address is stored");

  // Another TV took over the address while the list was read.
  const other = await open(t);
  await other.page.evaluate(() => {
    const invoke = window.__TAURI_INTERNALS__.invoke;
    window.__TAURI_INTERNALS__.invoke = async (command, args) => {
      const result = await invoke(command, args);
      return command === "device_mac_address" ? { ...result, hardware_id: "ANOTHER-TV" } : result;
    };
    window.appCalls.length = 0;
  });
  await other.page.getByRole("button", { name: "Open or pin an app", exact: true }).tap();
  await other.page.waitForFunction(() => window.appCalls.some((c) => c.command === "device_mac_address"));
  await other.page.waitForTimeout(100);
  assert.equal(await other.page.evaluate((k) => localStorage.getItem(k), LISTS), null);
});

test("the kept lists are per hardware id, bounded, and survive corrupt storage", async (t) => {
  const { page } = await open(t);
  const result = await page.evaluate(async (KEY) => {
    const m = await import("/src/lib/tvApps.ts");
    const s = localStorage;
    const names = (id) => m.savedTvApps(s, id)?.apps.map((a) => a.package) ?? null;
    m.saveTvApps(s, " TV-1 ", [{ package: "com.one.app", name: "One" }, { package: "bad; reboot", name: "x" }], 1000);
    m.saveTvApps(s, "TV-2", [{ package: "com.two.app", name: null }], 2000);
    const out = { one: names("TV-1"), two: names("TV-2"), readAt: m.savedTvApps(s, "TV-1").readAt };
    const before = s.getItem(KEY);
    for (const id of [null, undefined, "", "unknown", "r2:shield"]) m.saveTvApps(s, id, [{ package: "com.x.y", name: null }]);
    m.saveTvApps(s, "TV-1", []);
    out.unchanged = s.getItem(KEY) === before;
    out.noId = [null, "", "unknown", "r2:shield", "192.168.1.42:5555", "__proto__"].map(names);
    for (let i = 0; i < 12; i++) m.saveTvApps(s, `MANY-${i}`, Array.from({ length: 900 }, (_, n) => ({ package: `com.${"a".repeat(150)}.app${n}`, name: "N".repeat(500) })));
    out.size = s.getItem(KEY).length;
    out.tvs = JSON.parse(s.getItem(KEY)).map((l) => l.id);
    out.apps = names("MANY-11").length;
    out.corrupt = ["{not json", "null", "7", '{"TV-1":[]}', '[null,7,{"id":"TV-1"},{"id":"TV-1","readAt":"x","apps":[]},{"id":"TV-1","readAt":1e300,"apps":[{"package":"com.a.b"}]},{"id":"TV-1","readAt":5,"apps":[null,{"package":7}]}]'].map((raw) => {
      s.setItem(KEY, raw);
      return names("TV-1");
    });
    s.setItem(KEY, '[{"id":"TV-1","readAt":5,"apps":[null,{"package":"com.a.b","name":9},{"package":"com.a.b"}]}]');
    out.partial = m.savedTvApps(s, "TV-1");
    m.saveTvApps({ getItem: () => null, setItem: () => { throw new Error("quota"); } }, "TV-1", [{ package: "com.a.b", name: null }]);
    out.noStorage = m.savedTvApps(null, "TV-1");
    out.dates = [m.readDate(Date.UTC(2026, 11, 20, 12), new Date(2026, 11, 28)), m.readDate(Date.UTC(2025, 11, 20, 12), new Date(2026, 11, 28))];
    return out;
  }, LISTS);
  assert.deepEqual(result.one, ["com.one.app"]);
  assert.deepEqual(result.two, ["com.two.app"]);
  assert.equal(result.readAt, 1000);
  assert.equal(result.unchanged, true, "no id, a remote id and an empty list are never kept");
  assert.deepEqual(result.noId, [null, null, null, null, null, null]);
  assert.ok(result.size <= 256 * 1024, `bounded (${result.size})`);
  assert.equal(result.tvs[0], "MANY-11", "the newest TV stays");
  assert.ok(result.tvs.length <= 8);
  assert.equal(result.apps, 400);
  assert.deepEqual(result.corrupt, [null, null, null, null, null]);
  assert.deepEqual(result.partial, { readAt: 5, apps: [{ package: "com.a.b", name: null }] });
  assert.equal(result.noStorage, null);
  assert.deepEqual(result.dates, ["Dec 20", "Dec 20, 2025"]);
});

async function openRemoteOnly(t, { link, lists }) {
  const context = await browser.newContext({ viewport: { width: 384, height: 780 }, isMobile: true, hasTouch: true, locale: "en-US" });
  const page = await context.newPage();
  page.setDefaultTimeout(10000);
  t.after(() => context.close());
  await page.addInitScript(({ lists, LISTS }) => {
    localStorage.clear();
    localStorage.setItem("atv.autoConnect.v1", "0");
    localStorage.setItem(LISTS, typeof lists === "string" ? lists : JSON.stringify(lists));
  }, { lists, LISTS });
  await page.goto(origin, { waitUntil: "networkidle" });
  await page.evaluate(async (link) => {
    const { remote2 } = await import("/src/lib/remote2.svelte.ts");
    const { router } = await import("/src/lib/router.svelte.ts");
    const id = "r2:demo-shield-1";
    const withLink = (tv) =>
      tv?.id === id ? { ...tv, adbLink: link ? { hardwareId: link, verifiedAt: "2026-12-20T00:00:00Z" } : null } : tv;
    const invoke = window.__TAURI_INTERNALS__.invoke;
    window.appCalls = [];
    window.__TAURI_INTERNALS__.invoke = async (command, args) => {
      window.appCalls.push({ command, args });
      const result = await invoke(command, args);
      if (command === "remote2_list_saved") return result.map(withLink);
      if (command === "remote2_connect") return { ...result, tv: withLink(result.tv) };
      return result;
    };
    await remote2.load();
    await remote2.activate(id);
    router.reset("remote");
  }, link);
  assert.equal(await page.evaluate(async () => {
    const { remote2 } = await import("/src/lib/remote2.svelte.ts");
    return remote2.saved.find((tv) => tv.id === "r2:demo-shield-1")?.adbLink?.hardwareId ?? null;
  }), link, "the fixture's link is in effect");
  await page.locator("[data-shortcuts] .apps-key").tap();
  return { page, sheet: page.getByRole("dialog", { name: "Open an app" }) };
}

const TWO_TVS = [
  { id: "HW-A", readAt: Date.UTC(2026, 11, 20, 12), apps: [{ package: "com.example.onlya", name: "Only on A" }, { package: "com.plexapp.android", name: "Plex" }] },
  { id: "HW-B", readAt: Date.UTC(2026, 11, 21, 12), apps: [{ package: "com.example.onlyb", name: "Only on B" }] },
];

test("over the Wi-Fi remote a linked TV shows its own dated list, and opening never claims success", async (t) => {
  const { page, sheet } = await openRemoteOnly(t, { link: "HW-A", lists: TWO_TVS });
  await sheet.getByText(/Read over ADB on Dec 20(, 2026)?\. Apps may have changed since\./).waitFor();
  assert.deepEqual(await sheet.locator(".app-name").allInnerTexts(), ["Only on A", "Plex"], "never the other TV's list");
  assert.equal(await sheet.getByText("Common TV apps").count(), 0);
  await sheet.getByRole("button", { name: "Connect ADB", exact: true }).waitFor();
  await sheet.getByRole("searchbox", { name: "Search apps" }).fill("plex");
  assert.deepEqual(await sheet.locator(".app-name").allInnerTexts(), ["Plex"]);
  await sheet.getByRole("button", { name: "Open Plex", exact: true }).tap();
  await sheet.getByText("Asked the TV to open Plex.", { exact: true }).waitFor();
  assert.equal(await sheet.getByText(/^Opened/).count(), 0);
  await sheet.getByRole("searchbox", { name: "Search apps" }).fill("");
  await sheet.getByRole("button", { name: "Pin Only on A", exact: true }).tap();
  await sheet.getByLabel("Package ID").fill("com.example.custom");
  await sheet.locator(".custom-pkg-box").getByRole("button", { name: "Pin", exact: true }).tap();
  await sheet.getByRole("button", { name: "Unpin com.example.custom", exact: true }).waitFor();
  await sheet.getByRole("button", { name: "Done", exact: true }).tap();
  assert.deepEqual(await labels(page.locator("[data-shortcuts]").getByRole("button")), ["Only on A", "com.example.custom", "More apps"]);
  assert.equal((await calls(page, "list_launchable_apps")).length, 0);
  assert.equal((await calls(page, "remote2_launch_app"))[0].args.package, "com.plexapp.android");
});

for (const [name, options] of [
  ["an unlinked TV", { link: null, lists: TWO_TVS }],
  ["a linked TV with no list", { link: "HW-C", lists: TWO_TVS }],
  ["corrupt storage", { link: "HW-A", lists: "{not json" }],
]) {
  test(`${name} gets the common apps, not claimed as installed`, async (t) => {
    const { sheet } = await openRemoteOnly(t, options);
    await sheet.getByRole("heading", { name: "Common TV apps" }).waitFor();
    await sheet.getByText("The Wi-Fi remote can't read this TV's apps. Some of these may not be installed.").waitFor();
    assert.equal(await sheet.getByText("Apps on this TV").count(), 0);
    assert.equal(await sheet.getByText(/Read over ADB/).count(), 0);
    assert.equal(await sheet.getByText(/Only on/).count(), 0);
    await sheet.getByRole("button", { name: "Open YouTube", exact: true }).waitFor();
  });
}
