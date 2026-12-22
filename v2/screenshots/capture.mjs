// Repeatable screenshot capture for the ATV Optimizer desktop app (v2).
//
// Boots the SvelteKit dev server in demo mode (VITE_DEMO=1 → fixture-backed
// invoke(), no device needed), drives a headless Chromium through every screen
// at a fixed retina viewport in BOTH dark and light themes, writing one PNG per
// screen to screenshots/frames/ (dark) and screenshots/frames-light/ (light).
// `build-gif.sh` stitches each into gallery.gif / gallery-light.gif.
//
// Run via `npm run screenshots` from v2/.

import { spawn } from "node:child_process";
import { createServer } from "node:net";
import { mkdir, rm } from "node:fs/promises";
import { fileURLToPath } from "node:url";
import { dirname, join } from "node:path";
import { chromium } from "playwright";

const HERE = dirname(fileURLToPath(import.meta.url));
const V2 = join(HERE, "..");
// A fixed port could already be another checkout's server, whose screens would
// be captured without a word.
const PORT = await new Promise((resolve, reject) => {
  const probe = createServer();
  probe.on("error", reject);
  probe.listen(0, () => {
    const { port } = probe.address();
    probe.close(() => resolve(port));
  });
});
const BASE = `http://localhost:${PORT}`;
const SERIAL = "192.168.1.42:5555";
const DEVICE_URL = `${BASE}/devices/${encodeURIComponent(SERIAL)}`;

// One output dir per theme. colorScheme drives prefers-color-scheme, which the
// app's "Auto" theme follows.
const SCHEMES = [
  { name: "dark", dir: join(HERE, "frames") },
  { name: "light", dir: join(HERE, "frames-light") },
];

// Fixed, uniform frame so every gallery slide is the same size.
const VIEWPORT = { width: 1280, height: 860 };

async function waitForServer(url, timeoutMs = 30000) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    try {
      const r = await fetch(url);
      if (r.ok) return;
    } catch {
      // not up yet
    }
    await new Promise((r) => setTimeout(r, 300));
  }
  throw new Error(`dev server did not come up at ${url} within ${timeoutMs}ms`);
}

// Walk every screen, shooting one PNG per screen via `shot(name)`.
async function captureScreens(page, shot) {
    // 1. Device list (landing): the saved Shield online, a saved box that
    // didn't answer its launch dial, and unsaved devices found on the network.
    await page.goto(BASE, { waitUntil: "networkidle" });
    await page.getByText("NVIDIA SHIELD", { exact: false }).first().waitFor();
    await page.locator(".device-status", { hasText: "Didn't answer" }).waitFor();
    await shot("devices");

    // 2. Pairing, caught while it waits for the device to advertise its
    // connect port (the demo never advertises one, so the frame is stable).
    await page.locator(".connect-form").getByRole("button", { name: "Pair PIN" }).click();
    await page.locator(".pair-form .pair-steps").waitFor();
    const pairAddress = page.getByPlaceholder("IP:pair_port — e.g. 192.168.42.71:43219");
    const pairPin = page.getByPlaceholder("6-digit PIN");
    const connectAddress = page.getByPlaceholder("IP[:port] — e.g. 192.168.42.71");
    await pairAddress.fill("192.168.1.42:43219");
    await pairPin.fill("123456");
    await page.getByRole("button", { name: "Pair", exact: true }).click();
    await page.getByText("Close the pairing dialog on your phone/TV.", { exact: false }).waitFor();
    await page.getByText("Waiting for the device's connection port…", { exact: false }).waitFor();
    if (await pairPin.inputValue()) throw new Error("pairing PIN was not cleared after submission");
    if (await pairAddress.inputValue()) throw new Error("pairing address was not cleared after success");
    // The paired host carries over with a bare trailing colon (#88); the
    // connect port is different from the pairing port, so it is never guessed.
    const carried = await connectAddress.inputValue();
    if (carried !== "192.168.1.42:") {
      throw new Error(`pairing should carry only the host into connect, got ${JSON.stringify(carried)}`);
    }
    await shot("pair-device");

    // 3. Device → Overview (default tab).
    await page.goto(DEVICE_URL, { waitUntil: "networkidle" });
    await page.locator("#tab-overview").waitFor();
    await page.getByRole("heading", { name: "Profile" }).waitFor();
    await shot("overview");

    // 4. Health report.
    await page.locator("#tab-health").click();
    await page.getByText("3840x2160", { exact: false }).first().waitFor();
    await shot("health");

    // 5. Playback capabilities.
    await page.locator("#tab-media").click();
    await page.getByText("Video codecs", { exact: true }).waitFor();
    await shot("playback");

    // 6. Launcher.
    await page.locator("#tab-launcher").click();
    await page.getByText("Projectivy Launcher", { exact: false }).first().waitFor();
    await shot("launcher");

    // 7. App list.
    await page.locator("#tab-apps").click();
    await page.getByText("App List", { exact: false }).first().waitFor();
    await page.waitForTimeout(400);
    // Open the first row's detail panel so the gallery shows the measurements
    // with their source and read time, not just the collapsed table.
    await page.locator(".app-table .row-caret").first().click();
    await page.locator(".measures [data-measure='storage']").first().waitFor();
    await page.mouse.move(0, 0);
    await shot("app-list");

    // 8. Optimize wizard — the plan loads on its own.
    await page.locator("#tab-optimize").click();
    await page.getByText("Run", { exact: false }).first().waitFor().catch(() => {});
    await page.waitForTimeout(600);
    await shot("optimize");

    // 9. Tweaks.
    await page.locator("#tab-tweaks").click();
    await page.getByText("HDMI", { exact: false }).first().waitFor();
    await shot("tweaks");

    // 10. Remote.
    await page.locator("#tab-remote").click();
    await page.getByText("Live typing", { exact: false }).first().waitFor();
    await shot("remote");

    // 11. Files.
    await page.locator("#tab-files").click();
    // The row tools are icons, and the legend's text node sits beside an icon
    // ligature, so the wait is on a listing row landing.
    await page.locator(".files-table tbody tr").first().waitFor();
    await shot("files");

    // 12. Install APK.
    await page.locator("#tab-sideload").click();
    await page.getByText("Install APK", { exact: false }).first().waitFor();
    await shot("install-apk");

    // 13. Snapshot (per-device).
    await page.locator("#tab-snapshot").click();
    await page.waitForTimeout(400);
    await shot("snapshot");

    // Logs: one explicit bounded synthetic snapshot, with no background capture.
    await page.locator("#tab-logs").click();
    await page.getByRole("button", { name: "Read logs", exact: true }).click();
    await page.getByLabel("Log output").waitFor();
    await shot("logs");

    // 15. Shell runner.
    await page.locator("#tab-shell").click();
    await page.getByText("Disabled packages", { exact: false }).first().waitFor();
    await shot("shell");

    // 16. Global snapshots page.
    await page.goto(`${BASE}/snapshots`, { waitUntil: "networkidle" });
    await page.waitForTimeout(500);
    await shot("snapshots");

    // 17. Catalog.
    await page.getByRole("link", { name: "Catalog", exact: true }).click();
    await page.getByRole("searchbox", { name: "Search device profiles" }).fill("acer-ar3-r3");
    await page.getByRole("searchbox", { name: "Search package names" }).fill("com.realtek.leanbacklauncher.partnercustomizer");
    await page.locator('[data-profile="acer-ar3-r3"]').click();
    await page.locator('[data-package-source="com.realtek.leanbacklauncher.partnercustomizer"]').waitFor();
    await shot("catalog");

    // 18. Settings, reached from the header gear.
    await page.getByRole("link", { name: "Settings" }).click();
    await page.locator("[data-support-id]").waitFor();
    await page.getByText("Built-in · direct connection", { exact: false }).waitFor();
    await page.mouse.move(0, 0);
    await shot("settings");

    await page.evaluate(() => localStorage.setItem("shieldopt.demo.noDevices", "1"));
    await page.goto(BASE, { waitUntil: "networkidle" });
    await page.getByRole("heading", { name: "No devices connected.", exact: true }).waitFor();
    await page.getByText("Connected by USB?", { exact: false }).waitFor();
    await page.mouse.move(0, 0);
    await shot("no-devices");
    await page.evaluate(() => localStorage.removeItem("shieldopt.demo.noDevices"));
}

async function main() {
  console.log("Starting dev server (demo mode)…");
  const server = spawn("npm", ["run", "dev", "--", "--port", String(PORT)], {
    cwd: V2,
    env: { ...process.env, VITE_DEMO: "1" },
    stdio: ["ignore", "pipe", "pipe"],
  });
  server.stdout.on("data", () => {});
  server.stderr.on("data", (d) => process.stderr.write(`[vite] ${d}`));

  const browser = await chromium.launch();
  let exitCode = 0;
  try {
    await waitForServer(BASE);
    console.log("Dev server up. Capturing…");

    for (const scheme of SCHEMES) {
      await rm(scheme.dir, { recursive: true, force: true });
      await mkdir(scheme.dir, { recursive: true });

      const context = await browser.newContext({
        viewport: VIEWPORT,
        deviceScaleFactor: 2, // crisp retina PNGs
        colorScheme: scheme.name, // drives prefers-color-scheme → app "Auto"
      });
      // The gallery shows what a fresh install runs: the built-in engine.
      await context.addInitScript(() => localStorage.setItem("shieldopt.demo.adbEngineBuiltin", "1"));
      const page = await context.newPage();

      let n = 0;
      const shot = async (name) => {
        n += 1;
        const file = join(scheme.dir, `${String(n).padStart(2, "0")}-${name}.png`);
        await page.waitForTimeout(450); // let layout/fonts settle
        // SHOT_FULLPAGE=1 captures everything below the fold too. Off by
        // default: the gallery wants a window, not a long strip. It is how you
        // review a screen's whole length without scrolling by hand.
        await page.screenshot({ path: file, fullPage: process.env.SHOT_FULLPAGE === "1" });
        console.log(`  ✓ ${file}`);
      };

      console.log(`\n[${scheme.name}]`);
      await captureScreens(page, shot);
      await context.close();
      console.log(`Captured ${n} ${scheme.name} frames to ${scheme.dir}`);
    }
  } catch (err) {
    console.error("Capture failed:", err);
    exitCode = 1;
  } finally {
    await browser.close();
    server.kill("SIGTERM");
  }
  process.exit(exitCode);
}

main();
