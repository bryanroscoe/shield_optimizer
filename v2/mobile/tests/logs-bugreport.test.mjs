import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { after, before, test } from "node:test";
import { chromium } from "playwright";
import { startViteServer } from "./helpers/vite-harness.mjs";

// Device logs (desktop Logs tab parity) and the bug report on More: reads
// start only on request, filters reach the backend trimmed, log text never
// becomes HTML, a failed or partial read says so, a stopped read's late result
// is dropped, and the bug report is reviewed before it reaches the clipboard.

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

async function open(t, screen) {
  const page = await browser.newPage({ viewport: { width: 384, height: 1400 } });
  t.after(() => page.close());
  const errors = [];
  page.on("pageerror", (e) => errors.push(String(e)));
  t.after(() => assert.deepEqual(errors, []));
  await page.addInitScript(() => {
    window.calls = [];
    window.handlers = {};
    window.clipboardText = null;
    Object.defineProperty(navigator, "clipboard", {
      configurable: true,
      value: { writeText: async (text) => { window.clipboardText = text; } },
    });
    window.__TAURI_INTERNALS__ = {
      transformCallback: () => 0,
      invoke: async (command, args) => {
        window.calls.push({ command, args });
        if (window.handlers[command]) return window.handlers[command](args);
        switch (command) {
          case "get_entitlement": return "free";
          case "license_info": return null;
          case "list_devices": return [{
            id: 1, serial: "A:5555", name: "A", model: "Shield", status: "device",
            connection: "network", device_type: "shield", properties: null,
          }];
          case "wireless_status": return { connected: true };
          case "wireless_discover": return { devices: [], message: "" };
          case "wireless_connect": return { ok: true, message: "connected" };
          case "telemetry_settings": return { enabled: false, available: true, notice_seen: true, support_id: null };
          case "read_debug_log": return "";
          case "read_device_logs": return {
            package: args.options.package, pid: args.options.package ? 123 : null,
            output: { stdout: "First entry\nSecond <img src=x onerror=alert(1)> entry\n", stderr: "", exit_code: 0, termination: "completed" },
          };
          case "collect_diagnostics":
            return "## ATV Optimizer diagnostics\n\n- App version: test\n" +
              (args.publicReport ? "" : "\n- TV serial: PRIVATE-TV-ID\n");
          case "telemetry_action":
          case "telemetry_error":
            return null;
          default: return { ok: true, message: "done" };
        }
      },
    };
  });
  await page.goto(origin);
  if (screen === "onboarding") return page;
  await page.evaluate(async (target) => {
    const { session } = await import("/src/lib/session.svelte.ts");
    const { router } = await import("/src/lib/router.svelte.ts");
    await session.connect("A", 5555);
    router.reset("dashboard");
    router.navigate(target);
  }, screen);
  return page;
}

const calls = (page, command) =>
  page.evaluate((c) => window.calls.filter((call) => call.command === c).map((call) => call.args), command);

test("More lists Device logs as a Free tool", async (t) => {
  const page = await open(t, "more");
  const row = page.getByRole("button", { name: /Device logs/ });
  await row.click();
  await page.getByRole("heading", { name: "Device logs" }).waitFor();
});

test("logs are read only on request, with trimmed filters, as text", async (t) => {
  const page = await open(t, "logs");
  await page.getByRole("heading", { name: "Device logs" }).waitFor();
  assert.deepEqual(await calls(page, "read_device_logs"), [], "entering the screen never reads the TV");
  await page.getByLabel("Minimum severity").selectOption("warning");
  await page.getByLabel("Recent entries").selectOption("500");
  await page.getByLabel("Tag (optional)").fill(" ActivityManager ");
  await page.getByLabel("App package (optional)").fill(" com.example.app ");
  await page.getByRole("button", { name: "Read logs", exact: true }).click();
  const output = page.getByLabel("Log output");
  await output.waitFor();
  assert.deepEqual(await calls(page, "read_device_logs"), [{
    serial: "A:5555",
    options: { priority: "warning", lines: 500, tag: "ActivityManager", package: "com.example.app" },
  }]);
  assert.match(await output.innerText(), /<img src=x/);
  assert.equal(await output.locator("img").count(), 0, "log text never becomes HTML");
  assert.match(await page.getByText(/Snapshot at/).innerText(), /com\.example\.app \(PID 123\)/);

  await page.getByLabel("Find in this snapshot").fill("second");
  assert.doesNotMatch(await output.innerText(), /First/);
  assert.equal((await calls(page, "read_device_logs")).length, 1, "search is local");
});

test("a failed read is an error and a partial read is labelled", async (t) => {
  const page = await open(t, "logs");
  await page.evaluate(() => {
    window.handlers.read_device_logs = () => ({
      package: null, pid: null,
      output: { stdout: "", stderr: "logcat: unknown option", exit_code: 1, termination: "completed" },
    });
  });
  await page.getByRole("button", { name: "Read logs", exact: true }).click();
  await page.getByRole("alert").filter({ hasText: "logcat: unknown option" }).waitFor();
  assert.equal(await page.getByLabel("Log output").count(), 0);

  await page.evaluate(() => {
    window.handlers.read_device_logs = () => ({
      package: null, pid: null,
      output: { stdout: "cut short\n", stderr: "", exit_code: null, termination: "timeout" },
    });
  });
  await page.getByRole("button", { name: "Read logs", exact: true }).click();
  await page.getByRole("alert").filter({ hasText: "Partial snapshot: the read timed out." }).waitFor();
  assert.match(await page.getByLabel("Log output").innerText(), /cut short/);
});

test("Stop drops a late auto-refresh result", async (t) => {
  const page = await open(t, "logs");
  await page.evaluate(() => {
    window.pending = [];
    window.handlers.read_device_logs = () => new Promise((resolve) => window.pending.push(() => resolve({
      package: null, pid: null,
      output: { stdout: "LATE STOPPED OUTPUT\n", stderr: "", exit_code: 0, termination: "completed" },
    })));
  });
  await page.getByRole("button", { name: "Auto-refresh", exact: true }).click();
  await page.waitForFunction(() => window.pending.length === 1);
  assert.equal(await page.getByLabel("Minimum severity").isDisabled(), true);
  await page.getByRole("button", { name: "Stop refreshing", exact: true }).click();
  await page.evaluate(() => window.pending.shift()());
  await page.getByRole("button", { name: "Read logs", exact: true }).and(page.locator(":enabled")).waitFor();
  assert.doesNotMatch(await page.locator(".screen").innerText(), /LATE STOPPED OUTPUT/);
});

test("switching TVs and then backgrounding drops the old snapshot and the late read", async (t) => {
  const page = await open(t, "logs");
  await page.getByRole("button", { name: "Read logs", exact: true }).click();
  await page.getByLabel("Log output").waitFor();
  await page.evaluate(() => {
    window.pending = [];
    window.handlers.read_device_logs = () => new Promise((resolve) => window.pending.push(() => resolve({
      package: null, pid: null,
      output: { stdout: "LATE OLD TV OUTPUT\n", stderr: "", exit_code: 0, termination: "completed" },
    })));
  });
  await page.getByRole("button", { name: "Auto-refresh", exact: true }).click();
  await page.waitForFunction(() => window.pending.length === 1);
  await page.evaluate(async () => {
    window.handlers.list_devices = () => [{
      id: 2, serial: "B:5555", name: "B", model: "Chromecast", status: "device",
      connection: "network", device_type: "google_tv", properties: null,
    }];
    const { session } = await import("/src/lib/session.svelte.ts");
    await session.connect("B", 5555);
  });
  assert.equal(await page.getByLabel("Log output").count(), 0, "the old TV's snapshot is cleared");
  assert.equal(await page.getByLabel("Minimum severity").isDisabled(), true, "the old read is still running and says so");
  await page.evaluate(() => {
    Object.defineProperty(document, "visibilityState", { configurable: true, get: () => "hidden" });
    document.dispatchEvent(new Event("visibilitychange"));
  });
  await page.evaluate(() => window.pending.shift()());
  await page.getByLabel("Minimum severity").and(page.locator(":enabled")).waitFor();
  assert.doesNotMatch(await page.locator(".screen").innerText(), /LATE OLD TV OUTPUT/);
  await page.waitForTimeout(3500);
  assert.equal((await calls(page, "read_device_logs")).length, 2, "nothing refreshes in the background");
  assert.equal(await page.getByRole("button", { name: "Read logs", exact: true }).isDisabled(), true, "hidden screens don't read");

  await page.evaluate(() => {
    Object.defineProperty(document, "visibilityState", { configurable: true, get: () => "visible" });
    document.dispatchEvent(new Event("visibilitychange"));
    window.handlers.read_device_logs = null;
  });
  await page.getByRole("button", { name: "Read logs", exact: true }).click();
  await page.getByLabel("Log output").waitFor();
  assert.equal((await calls(page, "read_device_logs")).at(-1).serial, "B:5555");
});

test("Report a bug drops a summary built for the previous TV", async (t) => {
  const page = await open(t, "more");
  await page.evaluate(() => {
    window.prepared = 0;
    window.handlers.prepare_bug_report = (args) => ({ id: ++window.prepared, text: `## Summary for ${args.serial}\n`, bytes: 20 });
    window.handlers.redact_bug_note = (args) => args.note || null;
  });
  await page.getByRole("button", { name: "Report a bug" }).click();
  const sheet = page.getByRole("dialog", { name: "Report a bug" });
  await sheet.getByRole("button", { name: /Show exactly what's sent/ }).click();
  const preview = sheet.getByLabel("Report preview");
  await preview.getByText("## Summary for A:5555").waitFor();
  await page.evaluate(async () => {
    const { session } = await import("/src/lib/session.svelte.ts");
    await session.connect("A", 5555);
  });
  // A reconnect passes through more than one connection state; each drops
  // the summary, and the preview is rebuilt for the one that settles.
  await page.waitForFunction(() => window.prepared >= 2);
  await preview.getByText("## Summary for A:5555").waitFor();
  await sheet.getByLabel("What went wrong?").fill("Stale?");
  await sheet.getByRole("button", { name: "Send", exact: true }).click();
  await page.waitForFunction(() => window.calls.some((c) => c.command === "send_bug_report"));
  assert.equal((await calls(page, "send_bug_report"))[0].id, await page.evaluate(() => window.prepared),
    "the summary for the current connection");
});

test("the debug log is colored, hides again, and never becomes HTML", async (t) => {
  const page = await open(t, "more");
  await page.evaluate(() => {
    window.handlers.read_debug_log = () => [
      "2026-11-08T12:00:01.204512Z  INFO atv_optimizer_mobile: connected",
      "2026-11-08T12:00:03.442310Z ERROR atv_optimizer_core::adb: <img src=x onerror=alert(1)> failed",
    ].join("\n");
  });
  const card = page.locator(".more-card").filter({ has: page.getByText("Debug log", { exact: true }) });
  await card.getByRole("button", { name: "Show debug log" }).click();
  const view = card.getByLabel("Debug log");
  await view.getByText("# Native log").waitFor();
  assert.equal(await view.locator("img").count(), 0);
  assert.match(await view.innerText(), /<img src=x/);
  const colors = await view.evaluate((el) => {
    const color = (selector) => getComputedStyle(el.querySelector(selector)).color;
    return { error: color(".l-error"), info: color(".l-info"), section: color(".l-section"), plain: getComputedStyle(el).color };
  });
  assert.notEqual(colors.error, colors.info);
  assert.notEqual(colors.section, colors.plain);
  await card.getByRole("button", { name: "Hide" }).click();
  assert.equal(await card.getByLabel("Debug log").count(), 0);
  const show = card.getByRole("button", { name: "Show debug log" });
  await page.waitForFunction(() => document.activeElement?.textContent?.includes("Show debug log"));
  await show.click();
  await card.getByLabel("Debug log").waitFor();
  assert.equal((await calls(page, "read_debug_log")).length, 2, "showing again reads a fresh log");
});

test("failed onboarding exposes privacy, debug log and a public report without losing the scan", async (t) => {
  const { version } = JSON.parse(await readFile(new URL("../src-tauri/tauri.conf.json", import.meta.url), "utf8"));
  const page = await open(t, "onboarding");
  await page.getByRole("button", { name: "Scan network" }).click();
  await page.getByText("No TVs found", { exact: true }).waitFor();
  await page.getByRole("button", { name: "Support and privacy" }).click();
  const panel = page.getByRole("dialog", { name: "Support and privacy" });
  await page.setViewportSize({ width: 275, height: 610 });
  await panel.getByText(`App version ${version}`, { exact: true }).waitFor();
  await panel.getByRole("switch", { name: /anonymous/i }).waitFor();
  await panel.getByRole("button", { name: "Show debug log" }).click();
  assert.equal((await calls(page, "read_debug_log")).length, 1);
  assert.equal(await panel.getByRole("button", { name: "Review bug report" }).count(), 0, "one bug-report path");
  await panel.getByRole("button", { name: "Report a bug" }).click();
  const sheet = page.getByRole("dialog", { name: "Report a bug" });
  await sheet.getByLabel("What went wrong?").fill("No TVs found");
  await sheet.getByRole("button", { name: "Open GitHub issue" }).click();
  await sheet.getByText("The GitHub form opened.", { exact: false }).waitFor();
  assert.deepEqual(await calls(page, "collect_diagnostics"), [{ serial: null, publicReport: true }]);
  const opened = (await calls(page, "plugin:opener|open_url")).at(-1).url;
  const diagnostics = new URL(opened).searchParams.get("diagnostics");
  assert.match(diagnostics, /wireless_discover: ok/);
  assert.doesNotMatch(diagnostics, /PRIVATE-TV-ID/);
  assert.equal(await sheet.evaluate((el) => el.scrollWidth <= el.clientWidth), true);
  await sheet.getByRole("button", { name: "Close", exact: true }).click();
  await sheet.waitFor({ state: "detached" });
  assert.equal(await panel.evaluate((el) => el.scrollWidth <= el.clientWidth), true);
  await panel.getByRole("button", { name: "Done", exact: true }).click();
  await page.getByText("No TVs found", { exact: true }).waitFor();
  assert.equal((await calls(page, "wireless_discover")).length, 1);
  assert.equal((await calls(page, "wireless_connect")).length, 0);
});
