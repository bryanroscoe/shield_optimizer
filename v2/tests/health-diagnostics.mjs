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
  const previous = new Map(
    keys.map((k) => [k, { present: Object.hasOwn(process.env, k), value: process.env[k] }]),
  );
  process.env.VITE_DEMO = "1";
  delete process.env.TAURI_DEV_HOST;
  return () => {
    for (const [k, prior] of previous) {
      if (prior.present) process.env[k] = prior.value;
      else delete process.env[k];
    }
  };
}

async function installInvocationRecorder(page, extraInit = () => {}) {
  await page.addInitScript((extra) => {
    localStorage.clear();
    if (extra?.netPrivateDns) localStorage.setItem("shieldopt.demo.netPrivateDns", "1");
    window.__DIAG_CALLS__ = [];
    let bridge;
    Object.defineProperty(window, "__TAURI_INTERNALS__", {
      configurable: true,
      get: () => bridge,
      set(value) {
        const original = value.invoke.bind(value);
        value.invoke = async (command, args) => {
          window.__DIAG_CALLS__.push({ command, args });
          return original(command, args);
        };
        bridge = value;
      },
    });
  }, extraInit);
}

async function exercise(browser, base) {
  const page = await browser.newPage({ viewport: { width: 1280, height: 1000 } });
  page.setDefaultTimeout(10000);
  try {
    await installInvocationRecorder(page);
    await page.goto(base, { waitUntil: "networkidle" });
    await page.getByText("NVIDIA SHIELD", { exact: false }).first().click();
    await page.getByRole("tab", { name: "Health" }).click();
    await page.getByText("Top memory users").waitFor();

    // Optional diagnostics never fire automatically on Health tab open.
    const onMountCmds = await page.evaluate(() => window.__DIAG_CALLS__.map((c) => c.command));
    for (const cmd of [
      "network_check",
      "crash_digest",
      "list_disabled_system_updates",
      "trim_memory",
    ]) {
      assert.equal(onMountCmds.includes(cmd), false, `${cmd} must not run on mount`);
    }

    // RAM trim and Cache clear feedback.
    await page.getByRole("button", { name: "Trim RAM" }).click();
    await page.getByText("Trimmed 3 background process(es) (42.5 MB more MemAvailable).").waitFor();

    await page.getByRole("button", { name: "Clear caches" }).click();
    await page.getByText("App caches cleared (118.4 MB freed on /data); fstrim completed.").waitFor();

    // Why is it buffering? (Healthy Wi-Fi verdict)
    await page.getByRole("button", { name: "Run check" }).click();
    await page.getByText("TV network path looks healthy").waitFor();
    await page.getByText("5 GHz", { exact: false }).first().waitFor();

    // Crashes & freezes + uptime >= 14d note + Force Stop + Clear Data guard.
    await page.getByRole("button", { name: "Scan crashes" }).click();
    await page.getByText("16 days").waitFor();
    await page.getByText("2026-11-22").waitFor();
    await page.getByText("16+ days without a restart", { exact: false }).waitFor();

    const crashSection = page.locator(".diag-card", { hasText: "Crashes & freezes" });
    const plexRow = crashSection.locator(".diag-crash-row", { hasText: "com.plexapp.android" });
    const katnissRow = crashSection.locator(".diag-crash-row", {
      hasText: "com.google.android.katniss",
    });
    const sysUiRow = crashSection.locator(".diag-crash-row", { hasText: "com.android.systemui" });

    await plexRow.waitFor();
    assert.equal(await plexRow.getByRole("button", { name: "Force Stop" }).count(), 1);
    assert.equal(await plexRow.getByRole("button", { name: "Clear Data" }).count(), 1);
    assert.equal(await katnissRow.getByRole("button", { name: "Clear Data" }).count(), 0);
    assert.equal(await sysUiRow.getByRole("button", { name: "Clear Data" }).count(), 0);

    await plexRow.getByRole("button", { name: "Force Stop" }).click();
    await crashSection.getByText("Force-stopped com.plexapp.android.").waitFor();

    // Cancel Clear Data confirmation -> must NOT invoke clear_app_data.
    page.once("dialog", (d) => d.dismiss());
    await plexRow.getByRole("button", { name: "Clear Data" }).click();
    await page.waitForTimeout(100);
    const afterCancel = await page.evaluate(() =>
      window.__DIAG_CALLS__.filter((c) => c.command === "clear_app_data").length,
    );
    assert.equal(afterCancel, 0, "dismissing confirmation must not call clear_app_data");

    // Accept Clear Data confirmation -> invokes clear_app_data for com.plexapp.android.
    page.once("dialog", (d) => d.accept());
    await plexRow.getByRole("button", { name: "Clear Data" }).click();
    await crashSection.getByText("Cleared app data for com.plexapp.android.").waitFor();

    // Reclaim disabled app updates.
    const reclaimCard = page.locator(".diag-card", { hasText: "Reclaim disabled app updates" });
    await reclaimCard.getByRole("button", { name: "Scan updates" }).click();
    await reclaimCard.getByText("YouTube", { exact: true }).waitFor();
    await reclaimCard.getByText("NVIDIA Games", { exact: true }).waitFor();

    let reclaimDialogMessage = "";
    page.once("dialog", (d) => {
      reclaimDialogMessage = d.message();
      d.dismiss();
    });
    await reclaimCard.getByRole("button", { name: "Reclaim (2)" }).click();
    await page.waitForTimeout(100);
    assert.match(reclaimDialogMessage, /permanently deletes.*saved app data/i);
    assert.match(reclaimDialogMessage, /logins/i);
    assert.equal(
      await page.evaluate(
        () => window.__DIAG_CALLS__.filter((c) => c.command === "reclaim_disabled_system_updates").length,
      ),
      0,
    );

    page.once("dialog", (d) => d.accept());
    await reclaimCard.getByRole("button", { name: "Reclaim (2)" }).click();
    await reclaimCard.getByText("Reclaimed updates for 2 disabled app(s)", { exact: false }).waitFor();
    await reclaimCard.getByText("Update removed; app remains disabled.").first().waitFor();
    const reclaimArgs = await page.evaluate(
      () =>
        window.__DIAG_CALLS__.find((c) => c.command === "reclaim_disabled_system_updates")?.args,
    );
    assert.deepEqual(reclaimArgs?.packages, [
      "com.google.android.youtube.tv",
      "com.nvidia.tegrazone3",
    ]);

    assert.equal(
      await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth),
      true,
      "desktop Health tab stays within viewport width",
    );
  } finally {
    await page.close();
  }

  // Verify Private DNS verdict rendering in a fresh session.
  const dnsPage = await browser.newPage({ viewport: { width: 1280, height: 900 } });
  dnsPage.setDefaultTimeout(10000);
  try {
    await installInvocationRecorder(dnsPage, { netPrivateDns: true });
    await dnsPage.goto(base, { waitUntil: "networkidle" });
    await dnsPage.getByText("NVIDIA SHIELD", { exact: false }).first().click();
    await dnsPage.getByRole("tab", { name: "Health" }).click();
    await dnsPage.getByRole("button", { name: "Run check" }).click();
    await dnsPage.getByText("Custom Private DNS (broken.dns.example) is blocking lookups").waitFor();
  } finally {
    await dnsPage.close();
  }
}

async function main() {
  const restore = setHarnessEnvironment();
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
    await exercise(browser, serverURL(server));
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
