import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { chromium } from "playwright";
import { startViteServer } from "./helpers/vite-harness.mjs";

process.env.VITE_DEMO = "1";
let server, origin, browser;

before(async () => {
  ({ server, origin } = await startViteServer());
  browser = await chromium.launch({ headless: true });
});

after(async () => {
  await browser?.close();
  await server?.close();
});

async function openDemo(t, screen, { width = 412, height = 915, scale = 1, tvMode = false } = {}) {
  const context = await browser.newContext({
    viewport: { width, height },
    isMobile: !tvMode,
    hasTouch: !tvMode,
  });
  const page = await context.newPage();
  page.setDefaultTimeout(10000);
  t.after(() => context.close());

  await page.addInitScript(() => {
    localStorage.clear();
    localStorage.setItem("atv.autoConnect.v1", "0");
    window.__MOUNT_CALLS__ = [];
    let bridge;
    Object.defineProperty(window, "__TAURI_INTERNALS__", {
      configurable: true,
      get: () => bridge,
      set(value) {
        const orig = value.invoke.bind(value);
        value.invoke = async (command, args) => {
          window.__MOUNT_CALLS__.push(command);
          return orig(command, args);
        };
        bridge = value;
      },
    });
  });

  await page.goto(origin + (tvMode ? "?tv=1" : ""), { waitUntil: "networkidle" });
  await page.evaluate(
    async ({ screen, scale, tvMode }) => {
      const { session } = await import("/src/lib/session.svelte.ts");
      const { router } = await import("/src/lib/router.svelte.ts");
      await session.connect("192.168.1.42", 5555);
      router.reset("dashboard");
      router.navigate(screen);
      if (tvMode) document.documentElement.classList.add("tv-mode");
      document.documentElement.style.fontSize = `${16 * scale}px`;
    },
    { screen, scale, tvMode },
  );

  const headings = {
    diagnostics: "Diagnostics",
    tweaks: "Tweaks",
    apps: "Apps",
    optimize: "Optimize",
  };
  await page.getByRole("heading", { name: headings[screen], exact: true }).waitFor();
  await page.waitForTimeout(200);
  return page;
}

test("Diagnostics fits RAM, Storage, and Temperature above the 412x915 fold without auto-running checks", async (t) => {
  const page = await openDemo(t, "diagnostics", { width: 412, height: 915 });
  const ram = page.getByRole("region", { name: "RAM usage" });
  const storage = page.getByRole("region", { name: "Storage usage" });
  const temp = page.getByRole("region", { name: "Temperature context" });
  await ram.waitFor();
  await storage.waitFor();
  await temp.waitFor();

  const tempBox = await temp.boundingBox();
  assert.ok(tempBox && tempBox.y < 915, `Temperature card should start above 915px fold (got y=${tempBox?.y})`);

  // Storage card uses formatted units (GB/MB) and has no Scan button.
  assert.equal(await storage.getByRole("button", { name: /Scan/i }).count(), 0);
  const storageText = await storage.innerText();
  assert.doesNotMatch(storageText, /\/data/);

  // Nothing optional runs automatically on mount.
  const calls = await page.evaluate(() => window.__MOUNT_CALLS__);
  for (const cmd of [
    "trim_memory",
    "trim_caches",
    "list_disabled_system_updates",
    "network_check",
    "crash_digest",
    "media_report",
    "resource_sample",
  ]) {
    assert.equal(calls.includes(cmd), false, `${cmd} must not auto-run on Diagnostics mount`);
  }
});

for (const screen of ["diagnostics", "tweaks", "apps", "optimize"]) {
  for (const [width, scale] of [[320, 1], [384, 1], [320, 2], [384, 2]]) {
    test(`${screen} has no horizontal overflow and >=44px targets at ${width}px / ${scale * 100}%`, async (t) => {
      const page = await openDemo(t, screen, { width, height: 844, scale });
      if (screen === "optimize") {
        await page.getByText(/Sources:/).waitFor();
      } else if (screen === "diagnostics") {
        await page.getByRole("region", { name: "RAM usage" }).waitFor();
      } else if (screen === "apps") {
        await page.locator(".app-row").first().waitFor();
      } else if (screen === "tweaks") {
        await page.locator(".tweak-group").first().waitFor();
      }

      const overflow = await page.evaluate(() => ({
        scroll: document.documentElement.scrollWidth,
        inner: window.innerWidth,
      }));
      assert.ok(
        overflow.scroll <= overflow.inner + 1,
        `${screen} overflows horizontally at ${width}px/${scale * 100}%: ${overflow.scroll} > ${overflow.inner}`,
      );

      const small = await page.evaluate(() => {
        const selectors = 'button, summary, [role="switch"]';
        const bad = [];
        for (const el of document.querySelectorAll(selectors)) {
          const style = getComputedStyle(el);
          if (style.display === "none" || style.visibility === "hidden") continue;
          const rect = el.getBoundingClientRect();
          if (rect.width === 0 || rect.height === 0) continue;
          // Exclude decorative/backdrop buttons that aren't normal controls.
          if (el.classList.contains("dropdown-backdrop")) continue;
          if (rect.width < 43.5 || rect.height < 43.5) {
            bad.push({
              text: (el.getAttribute("aria-label") || el.textContent || "").trim().slice(0, 40),
              cls: el.className,
              w: Math.round(rect.width * 10) / 10,
              h: Math.round(rect.height * 10) / 10,
            });
          }
        }
        return bad;
      });
      assert.deepEqual(
        small,
        [],
        `${screen} has controls under 44x44 at ${width}px/${scale * 100}%: ${JSON.stringify(small)}`,
      );
    });
  }
}

for (const screen of ["diagnostics", "apps"]) {
  test(`${screen} has no horizontal overflow in tv-mode`, async (t) => {
    const page = await openDemo(t, screen, { width: 1280, height: 720, tvMode: true });
    if (screen === "diagnostics") await page.getByRole("region", { name: "RAM usage" }).waitFor();
    if (screen === "apps") await page.locator(".app-row").first().waitFor();
    const overflow = await page.evaluate(() => ({
      scroll: document.documentElement.scrollWidth,
      inner: window.innerWidth,
    }));
    assert.ok(overflow.scroll <= overflow.inner + 1, `${screen} tv-mode overflow: ${overflow.scroll} > ${overflow.inner}`);
  });
}

test("Diagnostics icons draw as glyphs, not as their names", async (t) => {
  const page = await openDemo(t, "diagnostics");
  await page.getByRole("region", { name: "RAM usage" }).waitFor();
  await page.evaluate(() => document.fonts.ready);
  const spelledOut = await page.evaluate(() =>
    [...document.querySelectorAll(".msr")]
      .filter((icon) => icon.getBoundingClientRect().width > parseFloat(getComputedStyle(icon).fontSize) * 1.5)
      .map((icon) => icon.textContent.trim()),
  );
  assert.deepEqual(spelledOut, [], "run npm run subset-icons after adding an icon");
});
