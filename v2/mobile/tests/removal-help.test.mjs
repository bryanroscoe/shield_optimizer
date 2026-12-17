import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { chromium } from "playwright";
import { startViteServer } from "./helpers/vite-harness.mjs";

process.env.VITE_DEMO = "1";

let server;
let browser;
let origin;

before(async () => {
  ({ server, origin } = await startViteServer());
  browser = await chromium.launch({ headless: true });
});

after(async () => {
  await browser?.close();
  await server?.close();
});

async function openScreen(t, screen, { width, height, scale }) {
  const context = await browser.newContext({
    viewport: { width, height },
    isMobile: true,
    hasTouch: true,
  });
  const page = await context.newPage();
  page.setDefaultTimeout(10000);
  t.after(() => context.close());

  await page.addInitScript(() => {
    localStorage.clear();
    localStorage.setItem("atv.autoConnect.v1", "0");
  });
  await page.goto(origin, { waitUntil: "networkidle" });
  await page.evaluate(
    async ({ screen, scale }) => {
      const { session } = await import("/src/lib/session.svelte.ts");
      const { router } = await import("/src/lib/router.svelte.ts");
      await session.connect("192.168.1.42", 5555);
      router.reset("dashboard");
      router.navigate(screen);
      if (scale > 1) document.documentElement.style.fontSize = `${16 * scale}px`;
    },
    { screen, scale },
  );

  const heading = screen === "apps" ? "Apps" : "Optimize";
  await page.getByRole("heading", { name: heading, exact: true }).waitFor();
  if (screen === "optimize") {
    await page.locator(".optimize-summary-card").waitFor();
  } else {
    await page.locator(".app-row").first().waitFor();
  }
  return page;
}

async function verifyRemovalHelp(page, { screen, width, height, scale }) {
  const trigger = page.getByRole("button", { name: "Disable or uninstall", exact: true });
  await trigger.waitFor();
  assert.equal(await trigger.count(), 1, `${screen}: single Disable-or-uninstall help trigger`);
  assert.equal(await trigger.getAttribute("aria-haspopup"), "dialog");
  assert.equal(await trigger.getAttribute("aria-expanded"), "false");

  const triggerBox = await trigger.boundingBox();
  assert.ok(triggerBox && triggerBox.height >= 44, `${screen}: 44px minimum touch target, got ${triggerBox?.height}`);
  assert.ok(
    triggerBox.x >= 0 && triggerBox.x + triggerBox.width <= width + 0.5,
    `${screen}: trigger fits within ${width}px (${JSON.stringify(triggerBox)})`,
  );
  assert.equal(
    await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth),
    true,
    `${screen}: no horizontal overflow with help closed at ${width}px / ${scale * 100}%`,
  );

  const dialog = page.getByRole("dialog", { name: "Disable or uninstall", exact: true });
  assert.equal(await dialog.count(), 0, `${screen}: help is disclosed on demand`);

  // Touch tap opens; backdrop tap closes.
  await trigger.tap();
  await dialog.waitFor();
  assert.equal(await trigger.getAttribute("aria-expanded"), "true");
  await dialog.evaluate((el) => Promise.all(el.getAnimations().map((a) => a.finished)));
  await page.touchscreen.tap(Math.round(width / 2), 20);
  await dialog.waitFor({ state: "detached" });

  // Pointer click opens; Done button closes.
  await trigger.click();
  await dialog.waitFor();
  await dialog.evaluate((el) => Promise.all(el.getAnimations().map((a) => a.finished)));
  const doneBtn = dialog.getByRole("button", { name: "Done", exact: true });
  await doneBtn.click();
  await dialog.waitFor({ state: "detached" });

  // Keyboard: Tab/focus shows visible focus ring, Enter opens, Escape closes and returns focus.
  await trigger.focus();
  await page.keyboard.press("Shift+Tab");
  await page.keyboard.press("Tab");
  assert.equal(
    await trigger.evaluate((el) => document.activeElement === el),
    true,
    `${screen}: keyboard Tab reaches the help control`,
  );
  assert.equal(
    await trigger.evaluate((el) => getComputedStyle(el).outlineStyle),
    "solid",
    `${screen}: visible focus indicator on trigger`,
  );

  await page.keyboard.press("Enter");
  await dialog.waitFor();
  await dialog.evaluate((el) => Promise.all(el.getAnimations().map((a) => a.finished)));

  const bodyText = await dialog.innerText();
  assert.match(bodyText, /Disable is suggested for every Review app/);
  assert.match(bodyText, /doesn't prove an app came from the Play Store/);
  assert.match(bodyText, /Uninstall stays your explicit choice where it's offered/);
  assert.match(bodyText, /deleted app data isn't restored/);
  assert.match(bodyText, /Recorded absent apps are left unchanged/);

  // Readable font size (no shrunken text) and no horizontal overflow at narrow / scaled text.
  const firstPara = dialog.locator(".help-body p").first();
  const fontSize = await firstPara.evaluate((el) => parseFloat(getComputedStyle(el).fontSize));
  assert.equal(fontSize, 14 * scale, `${screen}: expected ${14 * scale}px body text, got ${fontSize}px`);

  assert.equal(
    await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth),
    true,
    `${screen}: no horizontal overflow with help open at ${width}px / ${scale * 100}%`,
  );

  const sheetBox = await dialog.boundingBox();
  assert.ok(
    sheetBox && sheetBox.x >= 0 && sheetBox.x + sheetBox.width <= width + 0.5,
    `${screen}: sheet fits width ${width}px (${JSON.stringify(sheetBox)})`,
  );
  assert.ok(
    sheetBox.y >= 0 && sheetBox.y + sheetBox.height <= height + 0.5,
    `${screen}: sheet fits height ${height}px (${JSON.stringify(sheetBox)})`,
  );
  const doneBox = await doneBtn.boundingBox();
  assert.ok(
    doneBox && doneBox.y + doneBox.height <= height + 0.5 && doneBox.height >= 44,
    `${screen}: Done button stays pinned and tappable (${JSON.stringify(doneBox)})`,
  );

  await page.keyboard.press("Escape");
  await dialog.waitFor({ state: "detached" });
  assert.equal(
    await trigger.evaluate((el) => document.activeElement === el),
    true,
    `${screen}: Escape returns focus to trigger`,
  );
  assert.equal(await trigger.getAttribute("aria-expanded"), "false");

  // Space also opens.
  await page.keyboard.press("Space");
  await dialog.waitFor();
  await page.keyboard.press("Escape");
  await dialog.waitFor({ state: "detached" });
}

const VIEWPORTS = [
  { width: 390, height: 844, scale: 1 },
  { width: 275, height: 812, scale: 1.5 },
];

for (const screen of ["apps", "optimize"]) {
  for (const vp of VIEWPORTS) {
    test(`${screen}: Disable-or-uninstall ? help works at ${vp.width}x${vp.height} (${vp.scale * 100}% text)`, async (t) => {
      const page = await openScreen(t, screen, vp);
      await verifyRemovalHelp(page, { screen, ...vp });
    });
  }
}

test("optimize: Disable-or-uninstall help hides in Restore mode and returns in Optimize mode", async (t) => {
  const page = await openScreen(t, "optimize", { width: 390, height: 844, scale: 1 });
  const trigger = page.getByRole("button", { name: "Disable or uninstall", exact: true });
  await trigger.waitFor();

  await page.getByRole("button", { name: "Restore", exact: true }).click();
  await page.getByRole("button", { name: "What Restore covers", exact: true }).waitFor();
  assert.equal(await trigger.count(), 0, "Restore mode does not show Disable-or-uninstall help");

  await page.getByRole("button", { name: "Optimize", exact: true }).click();
  await trigger.waitFor();
  assert.equal(await trigger.count(), 1, "Optimize mode shows Disable-or-uninstall help again");
});
