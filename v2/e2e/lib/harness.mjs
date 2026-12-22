// Shared plumbing for the E2E harness: build + start the E2E server, start a
// Vite dev server in VITE_E2E mode on a free port, and hand each scenario a
// context with the page, the simulated device's control API and a
// screenshot-per-step helper.

import assert from "node:assert/strict";
import { randomBytes } from "node:crypto";
import { spawn } from "node:child_process";
import { mkdirSync, rmSync, existsSync } from "node:fs";
import { createServer as createNetServer } from "node:net";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

import { createRecorder, videoContextOptions } from "./recorder.mjs";

export const HERE = dirname(fileURLToPath(import.meta.url));
export const E2E = join(HERE, "..");
export const V2 = join(E2E, "..");
export const ARTIFACTS = join(E2E, "artifacts");

const EXE = process.platform === "win32" ? ".exe" : "";

export function freePort() {
  return new Promise((resolve, reject) => {
    const srv = createNetServer();
    srv.unref();
    srv.on("error", reject);
    srv.listen(0, "127.0.0.1", () => {
      const { port } = srv.address();
      srv.close(() => resolve(port));
    });
  });
}

function run(cmd, args, opts) {
  return new Promise((resolve, reject) => {
    const child = spawn(cmd, args, { stdio: "inherit", ...opts });
    child.on("error", reject);
    child.on("exit", (code) => (code === 0 ? resolve() : reject(new Error(`${cmd} ${args.join(" ")} exited ${code}`))));
  });
}

export function serverBinary() {
  const target = process.env.CARGO_TARGET_DIR || join(V2, "target");
  return join(target, "debug", `e2e_server${EXE}`);
}

export async function buildServer() {
  if (process.env.E2E_SKIP_BUILD === "1" && existsSync(serverBinary())) return;
  console.log("[e2e] building e2e_server (cargo, feature e2e)…");
  await run("cargo", ["build", "-p", "e2e-server", "--bin", "e2e_server"], { cwd: V2 });
}

export async function startServer(options = []) {
  const token = randomBytes(24).toString("hex");
  const child = spawn(serverBinary(), ["--port", "0", ...options], {
    cwd: V2,
    stdio: ["ignore", "pipe", "pipe"],
    env: { ...process.env, E2E_TOKEN: token },
  });
  const lines = [];
  const { port, dataDir } = await new Promise((resolve, reject) => {
    const timer = setTimeout(() => {
      // Kill it, or its open pipes keep Node (and a CI job) alive forever.
      child.kill("SIGKILL");
      child.stdout.destroy();
      child.stderr.destroy();
      reject(new Error(`e2e_server did not start within 30s:\n${lines.join("")}`));
    }, 30_000);
    child.stdout.on("data", (chunk) => {
      const text = chunk.toString();
      lines.push(text);
      const m = text.match(/E2E_SERVER_LISTENING port=(\d+) data_dir=(.*)/);
      if (m) {
        clearTimeout(timer);
        resolve({ port: Number(m[1]), dataDir: m[2].trim() });
      }
    });
    child.stderr.on("data", (chunk) => lines.push(chunk.toString()));
    child.on("exit", (code) => reject(new Error(`e2e_server exited ${code}:\n${lines.join("")}`)));
  });
  // Keep the pipes drained; the server logs every invoke at info.
  child.stdout.on("data", () => {});
  child.stderr.on("data", () => {});
  return { child, dataDir, url: `http://127.0.0.1:${port}/${token}` };
}

export async function startVite() {
  const { createServer } = await import("vite");
  process.env.VITE_E2E = "1";
  delete process.env.VITE_DEMO;
  delete process.env.TAURI_DEV_HOST;
  const port = await freePort();
  const vite = await createServer({
    root: V2,
    configFile: join(V2, "vite.config.js"),
    logLevel: "warn",
    server: { port, strictPort: true, host: "127.0.0.1", hmr: false },
  });
  await vite.listen();
  return { vite, url: `http://127.0.0.1:${port}` };
}

export function control(url) {
  const call = async (method, path, body) => {
    const res = await fetch(`${url}${path}`, {
      method,
      headers: { "content-type": "application/json" },
      body: body === undefined ? undefined : JSON.stringify(body),
    });
    const json = await res.json();
    if (!res.ok) throw new Error(`${method} ${path}: ${json?.error ?? res.status}`);
    return json;
  };
  return {
    reset: (scenario) => call("POST", "/control/reset", scenario),
    state: () => call("GET", "/control/state"),
    fault: (rule) => call("POST", "/control/fault", rule),
    clearFaults: () => call("POST", "/control/faults/clear", {}),
    shell: (serial, command) => call("POST", "/control/shell", { serial, command }),
    device: (serial, patch) => call("POST", "/control/device", { serial, ...patch }),
    attach: (key, serial, state = "device") => call("POST", "/control/attach", { key, serial, state }),
    detach: (key) => call("POST", "/control/detach", { key }),
    invokes: () => call("GET", "/control/invokes"),
    offlinePolicy: () => call("GET", "/control/offline-policy"),
    log: (since = 0) => call("GET", `/control/log?since=${since}`),
    invoke: (cmd, args = {}) => call("POST", "/invoke", { cmd, args }),
    replay: (path, profile = true) => call("POST", "/control/replay", { path, profile }),
    replayReport: () => call("GET", "/control/replay"),
    live: () => call("GET", "/control/live"),
    clearLive: () => call("POST", "/control/live/clear", {}),
  };
}

/// Poll `fn` until it returns a truthy value.
export async function waitFor(fn, { timeout = 15_000, interval = 150, message = "condition" } = {}) {
  const end = Date.now() + timeout;
  let last;
  while (Date.now() < end) {
    try {
      last = await fn();
      if (last) return last;
    } catch (e) {
      last = e;
    }
    await new Promise((r) => setTimeout(r, interval));
  }
  throw new Error(`timed out waiting for ${message} (last: ${last instanceof Error ? last.message : JSON.stringify(last)})`);
}

const VIEWPORT = { width: 1360, height: 900 };

/// Build the per-scenario context. `video` records the scenario to
/// <dir>/video.webm with a visible pointer.
export async function scenarioContext({ browser, base, serverUrl, name, colorScheme = "dark", video = false }) {
  const dir = join(ARTIFACTS, name);
  rmSync(dir, { recursive: true, force: true });
  mkdirSync(dir, { recursive: true });
  const context = await browser.newContext({
    viewport: VIEWPORT,
    colorScheme,
    ...(video ? videoContextOptions(dir, VIEWPORT) : {}),
  });
  const networkDenied = [];
  const allowedOrigins = new Set([new URL(base).origin, new URL(serverUrl).origin]);
  await context.route("**/*", route => {
    const url = route.request().url();
    if (allowedOrigins.has(new URL(url).origin)) return route.continue();
    networkDenied.push(url);
    return route.abort("blockedbyclient");
  });
  // Not through Vite, whose modules any local process can read.
  await context.addInitScript((url) => { window.__E2E_SERVER__ = url; }, serverUrl);
  const page = await context.newPage();
  const recorder = createRecorder({ dir, app: "desktop", video });
  await recorder.attach(page);
  page.setDefaultTimeout(20_000);
  const consoleErrors = [];
  page.on("pageerror", (e) => consoleErrors.push(`pageerror: ${e.message}`));
  page.on("console", (m) => {
    if (m.type() === "error") consoleErrors.push(m.text());
  });
  // Native confirm()/alert() dialogs are accepted unless a scenario says otherwise.
  const dialogs = [];
  let dialogAnswer = true;
  page.on("dialog", async (d) => {
    dialogs.push({ type: d.type(), message: d.message() });
    if (dialogAnswer) await d.accept();
    else await d.dismiss();
  });
  const ctl = control(serverUrl);
  const ctx = {
    name,
    page,
    base,
    assert,
    dir,
    dialogs,
    consoleErrors,
    networkDenied,
    ...ctl,
    answerDialogs(accept) {
      dialogAnswer = accept;
    },
    /// Confirms the in-app Optimize/Restore run dialog a Run plan click opens.
    async confirmRun() {
      const dialog = page.locator("[data-run-plan-dialog]");
      await dialog.waitFor();
      await dialog.getByRole("button", { name: /^Run (Optimize|Restore)$/ }).click();
      await dialog.waitFor({ state: "detached" });
    },
    /// Answers the in-app "Save snapshot" name dialog a save opens.
    async nameSnapshot(label = "") {
      const dialog = page.getByRole("dialog", { name: "Save snapshot" });
      await dialog.waitFor();
      if (label) await dialog.getByLabel("Name (optional)").fill(label);
      await dialog.getByRole("button", { name: "Save snapshot", exact: true }).click();
      await dialog.waitFor({ state: "detached" });
    },
    /// Full-page screenshot plus the UI audit (lib/audit.mjs).
    step: (label) => recorder.step(label),
    /// Distinct audit findings so far; `allowed` holds an allowlist reason.
    findings: () => recorder.findings(),
    steps: recorder.steps,
    async open(path = "/") {
      await page.goto(`${base}${path}`, { waitUntil: "networkidle" });
    },
    async openDevice(key, tab) {
      await page.goto(`${base}/devices/${encodeURIComponent(key)}`, { waitUntil: "networkidle" });
      await page.locator("#tab-overview").waitFor();
      if (tab) await ctx.tab(tab);
    },
    async tab(tab) {
      await page.locator(`#tab-${tab}`).click();
      await page.waitForLoadState("networkidle");
    },
    async device(serial) {
      const s = await ctl.state();
      const d = s.devices.find((x) => x.serial === serial);
      assert.ok(d, `no simulated device ${serial}`);
      return d;
    },
    deviceControl: ctl.device,
    waitFor,
    text: (t, opts) => page.getByText(t, opts),
    async close() {
      // Already gone when the browser crashed; the steps so far are still worth writing.
      await context.close().catch(() => {});
      await recorder.finish();
    },
  };
  return ctx;
}
