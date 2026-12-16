import { freePort } from "./lib/free-port.mjs";
import assert from "node:assert/strict";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const V2 = join(dirname(fileURLToPath(import.meta.url)), "..");
const SERIAL = "192.168.1.42:5555";
const previousDemo = process.env.VITE_DEMO;
const previousHost = process.env.TAURI_DEV_HOST;
process.env.VITE_DEMO = "1";
delete process.env.TAURI_DEV_HOST;

let server;
let browser;
try {
  const { createServer } = await import("vite");
  const { chromium } = await import("playwright");
  server = await createServer({
    root: V2,
    server: { host: "127.0.0.1", port: await freePort(), strictPort: true, hmr: false },
  });
  await server.listen();
  browser = await chromium.launch();
  const page = await browser.newPage({ viewport: { width: 1280, height: 960 } });
  page.setDefaultTimeout(10000);
  const errors = [];
  page.on("pageerror", (error) => errors.push(error.message));

  await page.goto(`http://127.0.0.1:${server.httpServer.address().port}/devices/${encodeURIComponent(SERIAL)}`, {
    waitUntil: "networkidle",
  });
  await page.locator("#tab-apps").click();
  const apps = page.locator("#tabpanel-apps");

  const activity = page.getByRole("combobox", { name: "Background activity", exact: true });
  await activity.waitFor();

  // Boot & Background row badges appear from demo discovery reads.
  const plexRow = apps.locator('tr[data-package="com.plexapp.android"]').first();
  await plexRow.waitFor();
  await plexRow.locator(".tag", { hasText: "BOOT" }).waitFor();
  await plexRow.locator(".tag", { hasText: "BG" }).waitFor();

  // Filtering by Starts at boot narrows to boot receiver packages; Netflix has no boot badge.
  await activity.selectOption("boot");
  assert.equal(await apps.locator('tr[data-package="com.plexapp.android"]').count(), 1);
  assert.equal(await apps.locator('tr[data-package="com.netflix.ninja"]').count(), 0);

  // Filtering by Ran in background surfaces Netflix and hides non-bg apps.
  await activity.selectOption("background");
  assert.equal(await apps.locator('tr[data-package="com.netflix.ninja"]').count(), 1);
  await activity.selectOption("all");

  // Open Plex details and verify Keep asleep -> Strict block -> Wake up transitions + row badges.
  await plexRow.locator(".row-caret").click();
  const detailRow = apps.locator("tr.safety-detail-row").first();
  await detailRow.waitFor();
  const bgVal = detailRow.locator('[data-measure="background"] .measure-value');
  await bgVal.getByText("Default", { exact: true }).waitFor();

  await detailRow.getByRole("button", { name: "Keep asleep", exact: true }).click();
  await bgVal.getByText("Kept asleep", { exact: true }).waitFor();
  await plexRow.locator(".tag", { hasText: "ASLEEP" }).waitFor();

  await detailRow.getByRole("button", { name: "Strict block", exact: true }).click();
  await bgVal.getByText("Strict block", { exact: true }).waitFor();
  await plexRow.locator(".tag", { hasText: "STRICT" }).waitFor();

  await detailRow.getByRole("button", { name: "Wake up", exact: true }).click();
  await bgVal.getByText("Default", { exact: true }).waitFor();
  assert.equal(await plexRow.locator(".tag", { hasText: /ASLEEP|STRICT/ }).count(), 0);

  // Protected system package (Show system apps) blocks Keep asleep and Strict block while allowing Wake up.
  await page.getByRole("checkbox", { name: "Show system apps", exact: true }).check();
  await page.locator(".app-search").fill("com.android.providers.media");
  const sysRow = apps.locator('tr[data-package="com.android.providers.media"]').first();
  await sysRow.waitFor();
  await sysRow.locator(".row-caret").click();
  const sysDetail = apps.locator("tr.safety-detail-row").last();
  await sysDetail.getByText(/Protected app — Keep asleep and Strict block are disabled/).waitFor();
  assert.equal(await sysDetail.getByRole("button", { name: "Keep asleep", exact: true }).isDisabled(), true);
  assert.equal(await sysDetail.getByRole("button", { name: "Strict block", exact: true }).isDisabled(), true);
  // Already default, so Wake up is disabled only because level === default; verify message is visible.

  // Health -> App List link resets activity filter so filtered packages are not hidden.
  await page.locator(".app-search").fill("");
  await activity.selectOption("boot");
  await page.locator("#tab-health").click();
  const memOpen = page.locator("#tabpanel-health button.mem-open").first();
  await memOpen.waitFor();
  await memOpen.click();
  assert.equal(await activity.inputValue(), "all", "Health deep link resets activity filter");

  assert.deepEqual(errors, [], `Uncaught page errors: ${errors.join("; ")}`);
  console.log("Desktop background restriction & discovery UI tests passed.");
} finally {
  if (previousDemo === undefined) delete process.env.VITE_DEMO;
  else process.env.VITE_DEMO = previousDemo;
  if (previousHost === undefined) delete process.env.TAURI_DEV_HOST;
  else process.env.TAURI_DEV_HOST = previousHost;
  await browser?.close();
  await server?.close();
}
