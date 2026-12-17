// Clean-room Fire OS support: version parsing, Play Store suppression,
// Fire OS Settings shortcuts, Fire OS 8 Amazon uninstallable system-apps list,
// and Optimize 1x animation safety — driven against the real desktop screens
// with the demo fixture layer (`fireTv` flag).
import { freePort } from "./lib/free-port.mjs";
import assert from "node:assert/strict";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const HERE = dirname(fileURLToPath(import.meta.url));
const V2 = join(HERE, "..");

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

const stub = (body) => ({ status: 200, contentType: "application/javascript", body });

async function newPage(browser, flags = []) {
  const page = await browser.newPage({ viewport: { width: 1360, height: 950 } });
  await page.route(/plugin-updater/, (r) => r.fulfill(stub(`export async function check() { return null; }`)));
  await page.route(/plugin-opener/, (r) =>
    r.fulfill(stub(`export async function openUrl() {} export async function revealItemInDir() {}`)),
  );
  await page.route(/plugin-process/, (r) => r.fulfill(stub(`export async function relaunch() {}`)));
  await page.addInitScript((flags) => {
    localStorage.clear();
    for (const f of flags) localStorage.setItem(`shieldopt.demo.${f}`, "1");
  }, flags);
  return page;
}

async function checkPureHelpers(server) {
  const fireOs = await server.ssrLoadModule("/shared/fire-os.ts");
  const rec = await server.ssrLoadModule("/src/lib/recommendation.ts");
  const confirm = await server.ssrLoadModule("/src/lib/run-confirmation.ts");

  assert.equal(fireOs.parseFireOsVersion("Fire OS 8.1.8.5 (RS8185.3891N)"), "Fire OS 8.1.8.5");
  assert.equal(fireOs.parseFireOsVersion("11"), null);
  assert.equal(
    fireOs.formatDeviceOsLabel({ android_release: "11", build_version_name: "Fire OS 8.1.8.5 (RS8185.3891N)" }),
    "Fire OS 8.1.8.5 (Android 11)",
  );
  assert.equal(fireOs.formatDeviceOsLabel({ android_release: "11", build_version_name: "" }), "Android 11");
  assert.equal(fireOs.isFireOsProps({ model: "AFTKRT" }), true);
  assert.equal(fireOs.isFireOsProps({ model: "55QD6QF", build_version_name: "Fire OS 8.1.8.5" }), true);
  assert.equal(fireOs.isFireOsProps({ model: "SHIELD Android TV", build_version_name: "" }), false);
  assert.equal(fireOs.formatFireOsSizeKb(179_200), "175 MB");

  const playStoreApp = {
    package: "com.example.play",
    name: "Play App",
    method: "uninstall",
    risk: "safe",
    optimize_description: "Optional.",
    restore_description: "",
    default_optimize: true,
    default_restore: false,
    play_store: true,
  };
  assert.equal(rec.effectiveMethod(playStoreApp), "uninstall");
  assert.equal(rec.effectiveMethod(playStoreApp, { fireOs: true }), "disable");
  assert.equal(rec.canOfferStoreUninstall(playStoreApp), true);
  assert.equal(rec.canOfferStoreUninstall(playStoreApp, { fireOs: true }), false);
  assert.equal(rec.canOfferUninstall(playStoreApp, { fireOs: true }), false);
  assert.match(rec.uninstallOutcome(playStoreApp.package, playStoreApp, { fireOs: true }).short, /no Play Store/i);

  const defunctApp = { ...playStoreApp, package: "com.example.defunct", play_store: false, defunct: true };
  assert.equal(rec.effectiveMethod(defunctApp, { fireOs: true }), "uninstall");
  assert.equal(rec.canOfferUninstall(defunctApp, { fireOs: true }), true);

  const run = confirm.runConfirmation(
    [
      {
        package: playStoreApp.package,
        name: playStoreApp.name,
        action: "uninstall",
        verdict: { kind: "safe", reason: "Reviewed.", source: "reviewed_catalog" },
        entry: playStoreApp,
      },
    ],
    { fireOs: true },
  );
  assert.equal(run.sections[0].apps[0].noWayBack, true);
  assert.match(run.sections[0].apps[0].outcome ?? "", /no Play Store/i);
}

async function checkDesktopFireOsUi({ browser, base }) {
  const page = await newPage(browser, ["fireTv"]);
  await page.goto(`${base}/devices/${encodeURIComponent("192.168.1.91:5555")}`, { waitUntil: "networkidle" });

  // Header shows Fire OS version parsed from build_version_name.
  const header = page.locator(".device-header");
  await header.waitFor();
  assert.match(await header.innerText(), /Fire OS 8\.1\.8\.5 \(Android 9\)/);

  // App List hides Play Store links on Fire OS and offers App Info on TV instead.
  await page.getByRole("tab", { name: "App List" }).click();
  await page.locator("table.app-table tbody tr").first().waitFor();
  assert.equal(
    await page.locator('button[aria-label*="on the Play Store"]').count(),
    0,
    "Play Store buttons must be hidden on Fire OS",
  );
  const appInfoBtn = page.locator('button[aria-label*="Open App Info"]').first();
  assert.ok((await appInfoBtn.count()) > 0, "Fire OS App List offers Open App Info on TV");
  await appInfoBtn.click();
  await page.getByText(/Opened App Info on the TV/).waitFor();

  // Launcher tab shows Fire TV Settings shortcuts and Amazon uninstallable apps (Fire OS 8).
  await page.getByRole("tab", { name: "Launcher" }).click();
  const tools = page.locator("section.fire-os-tools");
  await tools.waitFor();
  await tools.getByRole("button", { name: /Privacy Settings/ }).click();
  await tools.getByText(/Opened privacy on the TV/).waitFor();

  await tools.getByRole("button", { name: /Check list/ }).click();
  await tools.getByText("Amazon Silk").waitFor();
  assert.match(await tools.innerText(), /175 MB/);
  assert.match(await tools.innerText(), /Stub \(removed\)/);
  await tools.getByRole("button", { name: "Open on TV" }).first().click();
  await tools.getByText(/Opened com\.amazon\.cloud9 on the TV/).waitFor();

  // Optimize tab does not offer 0.5x animations on Fire OS and explains why.
  await page.getByRole("tab", { name: "Optimize" }).click();
  const optimizePanel = page.locator("#tabpanel-optimize");
  await optimizePanel.getByRole("button", { name: /Run plan/ }).waitFor();
  await optimizePanel.getByRole("button", { name: /Run plan/ }).click();
  await page.getByRole("button", { name: /^Run Optimize$/ }).click();
  await optimizePanel.getByText(/Skipped 0\.5× animations on Fire OS/).waitFor();
  assert.equal(
    await optimizePanel.getByRole("button", { name: /Apply 0\.5× animations/ }).count(),
    0,
    "Fire OS Optimize must not offer 0.5x animations",
  );

  await page.close();
}

const restoreEnv = setHarnessEnvironment();
const { createServer } = await import("vite");
const { chromium } = await import("playwright");
const server = await createServer({
  root: V2,
  logLevel: "error",
  server: { host: "127.0.0.1", port: await freePort(), strictPort: true },
});
await server.listen();
const browser = await chromium.launch({ headless: true });

try {
  await checkPureHelpers(server);
  await checkDesktopFireOsUi({ browser, base: serverURL(server) });
  console.log("fire-os-support: ok");
} finally {
  await browser.close();
  await server.close();
  restoreEnv();
}
