import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { chromium } from "playwright";
import { startViteServer } from "./helpers/vite-harness.mjs";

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

const entry = (name, options = {}) => ({
  package: options.package ?? `com.example.${name.toLowerCase().replaceAll(" ", "-")}`,
  name,
  method: options.method ?? "disable",
  risk: options.risk ?? "safe",
  category: options.category,
  optimize_description: `${name} is optional on this TV.`,
  restore_description: `Restore ${name}.`,
  default_optimize: options.defaultOptimize ?? false,
  default_restore: options.defaultRestore ?? false,
  play_store: true,
});

const item = (name, options = {}) => ({
  entry: entry(name, options),
  action: options.action ?? { kind: options.method === "uninstall" ? "uninstall" : "disable" },
  memory_mb: options.memoryMb ?? null,
});

async function createPage(t, options = {}) {
  const page = await browser.newPage({ viewport: options.viewport ?? { width: 384, height: 812 } });
  t.after(() => page.close());
  await page.addInitScript((options) => {
    localStorage.clear();
    window.calls = [];
    window.handlers = {};
    window.pendingStates = [];
    window.pendingSafety = [];
    window.options = options;
    window.__TAURI_INTERNALS__ = {
      invoke: async (command, args) => {
        window.calls.push({ command, args });
        if (window.handlers[command]) return window.handlers[command](args);
        switch (command) {
          case "get_entitlement": return options.entitlement ?? "pro";
          case "wireless_connect": return { ok: true };
          case "wireless_status": return { connected: true };
          case "list_devices": return [{
            id: 1,
            serial: "A:5555",
            name: "Living Room",
            model: "Shield",
            status: "device",
            connection: "network",
            device_type: "shield",
            properties: null,
          }];
          case "health_report": return {
            ram: { free_mb: 1024 }, storage: {}, display: {}, top_memory: [],
          };
          case "app_list_for_device": return options.catalog ?? [];
          case "package_states": return options.states ?? {};
          case "prepare_optimize": return options.plans?.[args.mode] ?? { mode: args.mode, items: [] };
          case "safety_info": {
            const verdict = options.safety?.[args.package] ?? {
              kind: "caution", reason: "Review whether you use this app.",
            };
            if (options.deferSafety) {
              return new Promise((resolve) => window.pendingSafety.push({ resolve, verdict }));
            }
            return verdict;
          }
          default: return { ok: true, message: "done", transport: "channel" };
        }
      },
    };
  }, options);
  await page.goto(origin);
  await page.evaluate(async () => {
    const { session } = await import("/src/lib/session.svelte.ts");
    const { router } = await import("/src/lib/router.svelte.ts");
    window.session = session;
    window.router = router;
    await session.connect("A", 5555);
  });
  return page;
}

async function openScreen(page, screen) {
  await page.evaluate((screen) => {
    window.router.reset("dashboard");
    if (screen !== "dashboard") window.router.navigate(screen);
  }, screen);
}

test("Dashboard counts enabled among installed recommended apps", async (t) => {
  const first = entry("Prime Video", { defaultOptimize: true });
  const second = entry("Photos", { defaultOptimize: true });
  const missing = entry("Music", { defaultOptimize: true });
  const optional = entry("Optional Player");
  const page = await createPage(t, {
    entitlement: "free",
    catalog: [first, second, missing, optional],
    states: {
      [first.package]: "enabled",
      [second.package]: "disabled",
      [missing.package]: "missing",
    },
  });
  await openScreen(page, "dashboard");
  await page.getByText("1 of 2 installed recommended apps are enabled.").waitFor();
  assert.equal(await page.getByText("Enabled", { exact: true }).count(), 1);
  assert.equal(await page.getByText("System optimized", { exact: true }).count(), 0);
  const cta = page.getByRole("button", { name: /Review app choices/ });
  assert.equal(await cta.locator(".pro-marker").count(), 0);
  await cta.click();
  await page.getByRole("heading", { name: "Optimize" }).waitFor();
  assert.equal(
    await page.evaluate(() => window.calls.some((call) =>
      ["disable_package", "uninstall_package", "apply_performance_settings"].includes(call.command))),
    false,
  );
});

test("Dashboard treats incomplete package state replies as unavailable", async (t) => {
  const first = entry("Prime Video", { defaultOptimize: true });
  const second = entry("Photos", { defaultOptimize: true });
  const page = await createPage(t, {
    catalog: [first, second],
    states: { [first.package]: "enabled" },
  });
  await openScreen(page, "dashboard");
  await page.getByRole("button", { name: /Retry/ }).waitFor();
  assert.match(await page.locator(".health-card").innerText(), /Couldn't read status for all recommended apps/);
  assert.doesNotMatch(await page.locator(".health-card").innerText(), /0 of 0/);
});

test("a stale same-serial count cannot overwrite a newer generation", async (t) => {
  const recommended = entry("Prime Video", { defaultOptimize: true });
  const page = await createPage(t, { catalog: [recommended], states: {} });
  await page.evaluate(() => {
    window.handlers.package_states = () => new Promise((resolve) => window.pendingStates.push(resolve));
  });
  await openScreen(page, "dashboard");
  await page.waitForFunction(() => window.pendingStates.length === 1);
  await page.evaluate(async () => {
    await window.session.connect("A", 5555);
    void window.session.loadBloat(true);
  });
  await page.waitForFunction(() => window.pendingStates.length === 2);
  await page.evaluate(() => window.pendingStates[1]({ "com.example.prime-video": "disabled" }));
  await page.waitForFunction(() => window.session.bloatLoaded && window.session.bloatTotal === 1);
  await page.evaluate(() => window.pendingStates[0]({ "com.example.prime-video": "enabled" }));
  await page.waitForTimeout(20);
  assert.deepEqual(
    await page.evaluate(() => ({ enabled: window.session.bloatCount, installed: window.session.bloatTotal })),
    { enabled: 0, installed: 1 },
  );
});

test("zero recommended candidates opens Optional apps with Keep selected", async (t) => {
  const prime = item("Prime Video", { category: "streaming" });
  const page = await createPage(t, {
    plans: { optimize: { mode: "optimize", items: [prime] } },
    safety: { [prime.entry.package]: { kind: "safe", reason: "Optional streaming app." } },
  });
  await openScreen(page, "optimize");
  await page.getByRole("button", { name: "Optional apps", exact: true }).waitFor();
  await page.getByText("Prime Video", { exact: true }).waitFor();
  assert.equal(await page.getByRole("button", { name: "Keep", exact: true }).getAttribute("aria-pressed"), "true");
  assert.equal(await page.getByRole("button", { name: "Select all", exact: true }).count(), 0);
  assert.equal(await page.getByRole("button", { name: /Apply optimization/ }).isDisabled(), true);
  assert.equal(await page.getByText(prime.entry.package, { exact: true }).count(), 1);
});

test("Caution defaults are recommended while Unknown defaults move to Optional", async (t) => {
  const cautionDefault = item("Caution Default", { defaultOptimize: true });
  const unknownDefault = item("Unknown Default", { defaultOptimize: true });
  const page = await createPage(t, {
    plans: { optimize: { mode: "optimize", items: [cautionDefault, unknownDefault] } },
    safety: {
      [cautionDefault.entry.package]: { kind: "caution", reason: "Safe to review as a recommendation." },
      [unknownDefault.entry.package]: { kind: "unknown", reason: "No audited rule matched this package." },
    },
  });
  await openScreen(page, "optimize");
  await page.getByText("1 selected · 1 recommended · 0 optional", { exact: false }).waitFor();
  assert.equal(await page.getByText("Caution Default", { exact: true }).count(), 1);
  assert.equal(await page.getByText("Unknown Default", { exact: true }).count(), 0);
  await page.getByRole("button", { name: "Optional apps", exact: true }).click();
  assert.equal(await page.getByText("Caution Default", { exact: true }).count(), 0);
  assert.equal(await page.getByText("Unknown Default", { exact: true }).count(), 1);
  assert.equal(
    await page.getByRole("group", { name: "Choice for Unknown Default" })
      .getByRole("button", { name: "Keep", exact: true }).getAttribute("aria-pressed"),
    "true",
  );
});

test("protected defaults stay visible and blocked in Optional", async (t) => {
  const protectedDefault = item("Protected Default", { defaultOptimize: true });
  const page = await createPage(t, {
    plans: { optimize: { mode: "optimize", items: [protectedDefault] } },
    safety: {
      [protectedDefault.entry.package]: {
        kind: "never_disable",
        reason: "Required for the TV system interface.",
      },
    },
  });
  await openScreen(page, "optimize");
  await page.getByText("Protected Default", { exact: true }).waitFor();
  assert.match(
    await page.getByRole("button", { name: "Optional apps", exact: true }).getAttribute("class"),
    /active/,
  );
  await page.getByRole("button", { name: "Recommended", exact: true }).click();
  assert.equal(await page.getByText("Protected Default", { exact: true }).count(), 0);
  await page.getByRole("button", { name: "Optional apps", exact: true }).click();
  const choices = page.getByRole("group", { name: "Choice for Protected Default" });
  assert.equal(
    await choices.getByRole("button", { name: "Keep", exact: true }).getAttribute("aria-pressed"),
    "true",
  );
  assert.equal(await choices.getByRole("button", { name: "Disable", exact: true }).isDisabled(), true);
  // The reason only lands once the async safety lookup resolves, and every
  // assertion above passes on the fail-closed defaults without waiting for it,
  // so wait for the row's own toggle and then the reason text behind it.
  await page.getByRole("button", { name: "Why it's protected, Protected Default", exact: true }).click();
  await page.getByText("Required for the TV system interface.", { exact: false }).waitFor();
});

test("a plan containing only Unknown defaults opens Optional after safety resolves", async (t) => {
  const unknownDefault = item("Unknown Only", { defaultOptimize: true });
  const page = await createPage(t, {
    plans: { optimize: { mode: "optimize", items: [unknownDefault] } },
    safety: {
      [unknownDefault.entry.package]: { kind: "unknown", reason: "No audited rule matched this package." },
    },
  });
  await openScreen(page, "optimize");
  const optionalTab = page.getByRole("button", { name: "Optional apps", exact: true });
  await page.getByText("Unknown Only", { exact: true }).waitFor();
  assert.match(await optionalTab.getAttribute("class"), /active/);
  assert.equal(
    await page.getByRole("group", { name: "Choice for Unknown Only" })
      .getByRole("button", { name: "Keep", exact: true }).getAttribute("aria-pressed"),
    "true",
  );
});

test("a user's tab choice survives pending safety resolution", async (t) => {
  const cautionDefault = item("Late Caution", { defaultOptimize: true });
  const optional = item("Visible Optional");
  const page = await createPage(t, {
    deferSafety: true,
    plans: { optimize: { mode: "optimize", items: [cautionDefault, optional] } },
  });
  await openScreen(page, "optimize");
  await page.waitForFunction(() => window.pendingSafety.length === 2);
  const optionalTab = page.getByRole("button", { name: "Optional apps", exact: true });
  await optionalTab.click();
  await page.getByText("Visible Optional", { exact: true }).waitFor();
  await page.evaluate(() => {
    for (const pending of window.pendingSafety) pending.resolve(pending.verdict);
  });
  await page.getByRole("button", { name: /^TV features · Caution & High risk/ }).click();
  await page.locator(".optimize-item", { hasText: "Visible Optional" }).locator(".tier-chip.caution").waitFor();
  assert.match(await optionalTab.getAttribute("class"), /active/);
  assert.equal(await page.getByText("Late Caution", { exact: true }).count(), 0);
});

test("optional choices survive tabs and confirmation names every actual action", async (t) => {
  const recommended = item("Recommended One", { defaultOptimize: true, memoryMb: 80 });
  const optionalDisable = item("Optional Disable");
  const optionalUninstall = item("Optional Uninstall", { method: "uninstall" });
  const absent = item("Absent Optional", { action: { kind: "skip", reason: "not_installed" } });
  const page = await createPage(t, {
    plans: { optimize: { mode: "optimize", items: [recommended, optionalDisable, optionalUninstall, absent] } },
  });
  await openScreen(page, "optimize");
  await page.getByText("1 selected · 1 recommended · 0 optional", { exact: false }).waitFor();
  await page.getByRole("button", { name: "Optional apps", exact: true }).click();
  const tvGroup = page.getByRole("button", { name: /^TV features · Caution & High risk/ });
  if ((await tvGroup.count()) > 0 && (await tvGroup.getAttribute("aria-expanded")) !== "true") {
    await tvGroup.click();
  }
  assert.equal(await page.getByText("Absent Optional", { exact: true }).count(), 0);
  await page.getByRole("group", { name: "Choice for Optional Disable" })
    .getByRole("button", { name: "Disable", exact: true }).click();
  await page.getByRole("group", { name: "Choice for Optional Uninstall" })
    .getByRole("button", { name: "Uninstall for this user", exact: true }).click();
  await page.getByRole("button", { name: "Recommended", exact: true }).click();
  await page.getByText("3 selected · 1 recommended · 2 optional", { exact: false }).waitFor();
  await page.getByRole("button", { name: "Apply optimization", exact: false }).click();
  const dialog = page.getByRole("heading", { name: "Apply 3 selected changes?" }).locator("..");
  const text = await dialog.innerText();
  // Every app is one line with its actual verb; each reason is folded behind
  // its line until tapped.
  const section = page.getByRole("region", { name: "Caution" });
  assert.deepEqual(await section.locator(".change-label").allInnerTexts(), [
    "Disable Recommended One",
    "Disable Optional Disable",
    "Uninstall Optional Uninstall",
  ]);
  const reason = section.locator(".change-reason").first();
  assert.equal(await reason.isVisible(), false);
  const toggle = section.getByRole("button", { name: "Disable Recommended One" });
  assert.equal(await toggle.getAttribute("aria-expanded"), "false");
  await toggle.click();
  assert.equal(await toggle.getAttribute("aria-expanded"), "true");
  assert.equal(await reason.innerText(), "Review whether you use this app.");
  await toggle.press("Enter");
  assert.equal(await reason.isVisible(), false, "the keyboard folds it again");
  for (const name of ["Recommended One", "Optional Disable", "Optional Uninstall"]) {
    assert.equal(text.split(name).length - 1, 1, name);
  }
  assert.match(text, /Restore can't bring it back\. Get it back from the Play Store\./);
  assert.match(text, /animation scales are set to 0.5×/);
  await page.getByRole("button", { name: "Cancel", exact: true }).click();
  assert.equal(
    await page.evaluate(() => window.calls.some((call) =>
      ["disable_package", "uninstall_package", "apply_performance_settings"].includes(call.command))),
    false,
  );
});

test("protected and unresolved optional actions remain blocked while Unknown is explicit", async (t) => {
  const protectedItem = item("Protected App");
  const unknownItem = item("Unknown App");
  const page = await createPage(t, {
    plans: { optimize: { mode: "optimize", items: [protectedItem, unknownItem] } },
    safety: {
      [protectedItem.entry.package]: { kind: "never_disable", reason: "Required for the system UI." },
      [unknownItem.entry.package]: { kind: "unknown", reason: "No audited rule matched this package." },
    },
  });
  await openScreen(page, "optimize");
  const protectedAction = page.getByRole("group", { name: "Choice for Protected App" })
    .getByRole("button", { name: "Disable", exact: true });
  const unknownAction = page.getByRole("group", { name: "Choice for Unknown App" })
    .getByRole("button", { name: "Disable", exact: true });
  await protectedAction.waitFor();
  assert.equal(await protectedAction.isDisabled(), true);
  assert.equal(await unknownAction.isDisabled(), false);
  assert.equal(await unknownAction.getAttribute("aria-pressed"), "false");
  await unknownAction.click();
  assert.equal(await unknownAction.getAttribute("aria-pressed"), "true");
  // Each row keeps its own reason behind its own toggle. Choosing to remove an
  // Unknown app unfurls its reason at that moment; the protected one stays folded.
  const unknownRow = page.locator(".optimize-item", { hasText: "Unknown App" });
  const protectedRow = page.locator(".optimize-item", { hasText: "Protected App" });
  assert.equal(await unknownRow.getByRole("button", { name: "If you remove it, Unknown App" }).getAttribute("aria-expanded"), "true");
  assert.match(await unknownRow.innerText(), /No audited rule matched this package\./);
  assert.doesNotMatch(await protectedRow.innerText(), /Required for the system UI/);
  await protectedRow.getByRole("button", { name: "Why it's protected, Protected App" }).click();
  assert.match(await protectedRow.innerText(), /Required for the system UI/);
});

test("Restore keeps Recommended and All curated tabs with its prior defaults", async (t) => {
  const defaultRestore = item("Default Restore", {
    defaultRestore: true,
    action: { kind: "enable" },
  });
  const otherRestore = item("Other Restore", { action: { kind: "enable" } });
  const page = await createPage(t, {
    plans: {
      optimize: { mode: "optimize", items: [] },
      restore: { mode: "restore", items: [defaultRestore, otherRestore] },
    },
  });
  await openScreen(page, "optimize");
  await page.getByRole("button", { name: "Restore", exact: true }).click();
  await page.getByRole("button", { name: "All catalog", exact: true }).waitFor();
  assert.equal(await page.getByText("Default Restore", { exact: true }).count(), 1);
  assert.equal(await page.getByText("Other Restore", { exact: true }).count(), 0);
  await page.getByRole("button", { name: "All catalog", exact: true }).click();
  assert.equal(await page.getByText("Other Restore", { exact: true }).count(), 1);
  assert.match(await page.locator(".optimize-summary-card").innerText(), /1 selected/);
});

test("differing Unknown reasons stay on their own rows", async (t) => {
  const first = item("First Unknown");
  const second = item("Second Unknown");
  const page = await createPage(t, {
    plans: { optimize: { mode: "optimize", items: [first, second] } },
    safety: {
      [first.entry.package]: { kind: "unknown", reason: "Not in the reviewed registry." },
      [second.entry.package]: { kind: "unknown", reason: "Reviewed registry was unreachable." },
    },
  });
  await openScreen(page, "optimize");
  await page.getByText("First Unknown", { exact: true }).waitFor();

  // Each row says its own reason behind its own toggle.
  for (const [name, reason] of [["First Unknown", /Not in the reviewed registry\./], ["Second Unknown", /Reviewed registry was unreachable\./]]) {
    const row = page.locator(".optimize-item", { hasText: name });
    await row.getByRole("button", { name: `If you remove it, ${name}`, exact: true }).click();
    assert.match(await row.innerText(), reason);
  }
});

// `safe` is a reviewed verdict just like `caution`. Treating only
// `kind === "caution"` as "reviewed" excludes the apps the catalog rates
// *safest*: unselectable, and absent from Recommended.
test("Safe defaults are recommended, selected and actionable", async (t) => {
  const safeDefault = item("Safe Default", { defaultOptimize: true });
  const page = await createPage(t, {
    plans: { optimize: { mode: "optimize", items: [safeDefault] } },
    safety: {
      [safeDefault.entry.package]: {
        kind: "safe",
        reason: "Reviewed for Android TV and rated safe to remove.",
        source: "reviewed_catalog",
      },
    },
  });
  await openScreen(page, "optimize");
  await page.getByText("Safe Default", { exact: true }).waitFor();

  // Recommended, not banished to Optional.
  assert.match(
    await page.getByRole("button", { name: "Recommended", exact: true }).getAttribute("class"),
    /active/,
  );
  await page.getByText("1 selected · 1 recommended · 0 optional", { exact: false }).waitFor();

  // Selected by default, and the toggle is actually operable -- `isSelectable`
  // returning false both clears the check and disables the control.
  const toggle = page.getByRole("button", { name: "Toggle Safe Default" });
  assert.match(await toggle.getAttribute("class"), /checked/);
  assert.equal(await toggle.isDisabled(), false);
  assert.equal(await page.getByRole("button", { name: /Apply optimization/ }).isDisabled(), false);
});

test("the confirm summary names the Safe verdict rather than calling it Caution", async (t) => {
  const safeDefault = item("Safe Default", { defaultOptimize: true });
  const page = await createPage(t, {
    plans: { optimize: { mode: "optimize", items: [safeDefault] } },
    safety: {
      [safeDefault.entry.package]: {
        kind: "safe",
        reason: "Reviewed for Android TV and rated safe to remove.",
        source: "reviewed_catalog",
      },
    },
  });
  await openScreen(page, "optimize");
  await page.getByText("Safe Default", { exact: true }).waitFor();
  await page.getByRole("button", { name: /Apply optimization/ }).click();
  const dialog = page.locator(".dialog-card");
  await dialog.waitFor();
  const text = await dialog.innerText();
  // Each app sits under its own tier with its verb, its reason folded.
  const section = page.getByRole("region", { name: "Safe to remove" });
  assert.equal(await section.locator(".change-label").innerText(), "Disable Safe Default");
  assert.doesNotMatch(text, /Reviewed for Android TV/);
  assert.doesNotMatch(text, /Caution/i);
  await section.getByRole("button", { name: "Disable Safe Default" }).click();
  assert.match(await section.locator(".change-reason").innerText(), /^Reviewed for Android TV/);
});

test("Optimize has no Select all; Keep all clears every selection", async (t) => {
  const one = item("Bloat One", { defaultOptimize: true });
  const two = item("Bloat Two", { defaultOptimize: true });
  const page = await createPage(t, {
    plans: { optimize: { mode: "optimize", items: [one, two] } },
  });
  await openScreen(page, "optimize");
  await page.getByText("2 selected", { exact: false }).waitFor();
  assert.equal(await page.getByRole("button", { name: /^Select all/ }).count(), 0);
  assert.equal(await page.getByRole("button", { name: "Re-enable all disabled", exact: true }).count(), 0);
  await page.getByRole("button", { name: "Keep all", exact: true }).click();
  await page.getByText("0 selected", { exact: false }).waitFor();
  assert.equal(await page.getByRole("button", { name: "Keep all", exact: true }).isDisabled(), true);
  assert.equal(await page.getByRole("button", { name: /Apply optimization/ }).isDisabled(), true);
});

test("Restore's Re-enable all disabled selects every disabled curated app", async (t) => {
  const defaultRestore = item("Default Restore", { defaultRestore: true, action: { kind: "enable" } });
  const otherRestore = item("Other Restore", { action: { kind: "enable" } });
  const page = await createPage(t, {
    plans: {
      optimize: { mode: "optimize", items: [] },
      restore: { mode: "restore", items: [defaultRestore, otherRestore] },
    },
  });
  await openScreen(page, "optimize");
  await page.getByRole("button", { name: "Restore", exact: true }).click();
  // Only the recommended one starts selected, as on desktop.
  await page.getByText("1 selected", { exact: false }).waitFor();
  await page.getByRole("button", { name: "Re-enable all disabled", exact: true }).click();
  await page.getByText("2 selected", { exact: false }).waitFor();
  await page.getByRole("button", { name: /Apply restore/ }).click();
  const dialog = page.getByRole("heading", { name: "Re-enable 2 apps?" }).locator("..");
  assert.match(await dialog.innerText(), /Re-enable Default Restore, Other Restore\./);
});

test("a row set to Uninstall says how the app comes back, and only while it is set", async (t) => {
  const uninstall = item("Store App", { defaultOptimize: true, method: "uninstall" });
  const page = await createPage(t, {
    plans: { optimize: { mode: "optimize", items: [uninstall] } },
  });
  await openScreen(page, "optimize");
  await page.getByText("1 selected", { exact: false }).waitFor();
  const line = page.locator(".row-uninstall");
  assert.equal(await line.innerText(), "Get it back from the Play Store");
  await page.getByRole("button", { name: "Toggle Store App", exact: true }).click();
  await line.waitFor({ state: "detached" });
});

test("after a run changes the TV, Optimize offers to save a snapshot", async (t) => {
  const one = item("Bloat One", { defaultOptimize: true });
  const page = await createPage(t, {
    plans: { optimize: { mode: "optimize", items: [one] } },
  });
  await page.evaluate(() => {
    window.handlers.save_snapshot = (args) => ({
      path: "/snap/1.json", filename: "1.json", saved_at: "2026-11-08T00:00:00Z", label: args.label ?? null,
      device_name: args.deviceName, device_serial: args.serial, device_type: "shield",
      disabled_count: 1, settings_count: 3, launcher: null,
    });
  });
  await openScreen(page, "optimize");
  await page.getByText("1 selected", { exact: false }).waitFor();
  const offer = page.getByRole("button", { name: /Save this setup as a snapshot/ });
  assert.equal(await offer.count(), 0, "no offer before a run");
  await page.getByRole("button", { name: /Apply optimization/ }).click();
  await page.locator(".dialog-card").getByRole("button", { name: "Apply", exact: true }).click();
  await offer.waitFor();
  await offer.click();
  await page.getByRole("status").filter({ hasText: "Snapshots screen" }).waitFor();
  assert.match(await page.locator(".snapshot-result").innerText(), /Saved "After Optimize" with 1 disabled app\./);
  assert.equal(await page.getByRole("button", { name: /Snapshot saved/ }).isDisabled(), true);
  const saves = await page.evaluate(() => window.calls.filter((c) => c.command === "save_snapshot").map((c) => c.args));
  assert.deepEqual(saves, [{ serial: "A:5555", deviceName: "Living Room", label: "After Optimize" }]);
  // Switching to Restore drops the offer.
  await page.getByRole("button", { name: "Restore", exact: true }).click();
  await page.getByRole("button", { name: "All catalog", exact: true }).waitFor();
  assert.equal(await page.getByRole("button", { name: /snapshot/i }).count(), 0);
});

test("Apply and the mode switch wait while a snapshot is saving", async (t) => {
  const one = item("Bloat One", { defaultOptimize: true });
  const page = await createPage(t, {
    plans: { optimize: { mode: "optimize", items: [one] } },
  });
  await page.evaluate(() => {
    window.handlers.save_snapshot = () => new Promise((resolve) => { window.finishSave = resolve; });
  });
  await openScreen(page, "optimize");
  await page.getByText("1 selected", { exact: false }).waitFor();
  await page.getByRole("button", { name: /Apply optimization/ }).click();
  await page.locator(".dialog-card").getByRole("button", { name: "Apply", exact: true }).click();
  await page.getByRole("button", { name: /Save this setup as a snapshot/ }).click();
  await page.waitForFunction(() => !!window.finishSave);
  assert.equal(await page.getByRole("button", { name: /Apply optimization/ }).isDisabled(), true);
  assert.equal(await page.getByRole("button", { name: "Restore", exact: true }).isDisabled(), true);
  await page.evaluate(() => window.finishSave({
    path: "/snap/1.json", filename: "1.json", saved_at: "2026-11-08T00:00:00Z", label: "After Optimize",
    device_name: "Living Room", device_serial: "A:5555", device_type: "shield",
    disabled_count: 1, settings_count: 3, launcher: null,
  }));
  await page.locator(".snapshot-result").waitFor();
  assert.equal(await page.getByRole("button", { name: /Apply optimization/ }).isDisabled(), false);
  assert.equal(await page.getByRole("button", { name: "Restore", exact: true }).isDisabled(), false);
});

test("choosing Disable keeps Safe rows folded while Caution unfurls; category groups and lazy No recent use filter respect read state", async (t) => {
  const safeOptional = item("Safe Optional", { category: "streaming" });
  const cautionTv = item("Ambient Mode", { category: "tv_features" });
  const stalePkg = safeOptional.entry.package;
  const recentPkg = "com.example.recentstream";
  const recentOptional = item("Recent Stream", { package: recentPkg, category: "streaming" });
  const page = await createPage(t, {
    plans: {
      optimize: { mode: "optimize", items: [safeOptional, recentOptional, cautionTv] },
      restore: { mode: "restore", items: [] },
    },
    safety: {
      [stalePkg]: {
        kind: "safe",
        reason: "Uninstalling can delete local downloads.",
        source: "reviewed_catalog",
      },
      [recentPkg]: {
        kind: "safe",
        reason: "Optional streaming app.",
        source: "reviewed_catalog",
      },
      [cautionTv.entry.package]: {
        kind: "caution",
        reason: "Ambient Mode screensaver — stops slideshow.",
        source: "reviewed_catalog",
      },
    },
  });
  // Fail app_usage_map first so No recent use stays disabled and unavailable.
  await page.evaluate(() => {
    window.handlers.app_usage_map = () => {
      throw "usage unavailable";
    };
  });
  await openScreen(page, "optimize");
  await page.getByRole("button", { name: "Optional apps", exact: true }).click();
  const unavailableBtn = page.getByRole("button", { name: "Usage unavailable", exact: true });
  await unavailableBtn.waitFor();
  assert.equal(await unavailableBtn.isDisabled(), true);

  // TV features starts collapsed while Streaming & partner apps starts open.
  const tvHeading = page.getByRole("button", { name: /^TV features · Caution & High risk \(1\)/ });
  assert.equal(await tvHeading.getAttribute("aria-expanded"), "false");
  const streamingHeading = page.getByRole("button", { name: /^Streaming & partner apps \(2\)/ });
  assert.equal(await streamingHeading.getAttribute("aria-expanded"), "true");

  // Safe keeps folded on Disable tap; tapping "If you remove it" opens it.
  const toggle = page.getByRole("button", { name: "If you remove it, Safe Optional", exact: true });
  assert.equal(await toggle.getAttribute("aria-expanded"), "false");
  await page.getByRole("group", { name: "Choice for Safe Optional" })
    .getByRole("button", { name: "Disable", exact: true }).click();
  assert.equal(await toggle.getAttribute("aria-expanded"), "false");
  await toggle.click();
  assert.equal(await toggle.getAttribute("aria-expanded"), "true");
  await page.getByText("Uninstalling can delete local downloads.", { exact: true }).first().waitFor();

  // Opening TV features reveals Ambient Mode and Caution unfurls on Disable tap.
  await tvHeading.click();
  assert.equal(await tvHeading.getAttribute("aria-expanded"), "true");
  await page.getByRole("group", { name: "Choice for Ambient Mode" })
    .getByRole("button", { name: "Disable", exact: true }).click();
  assert.equal(
    await page.getByRole("button", { name: "If you remove it, Ambient Mode", exact: true }).getAttribute("aria-expanded"),
    "true",
  );

  // Now return real usage data on reload and test the lazy No recent use chip.
  const nowStr = new Date().toISOString().slice(0, 10) + " 12:00:00";
  await page.evaluate(({ recentPkg, nowStr }) => {
    window.handlers.app_usage_map = () => ({
      [recentPkg]: { last_used: nowStr, launch_count: 12 },
    });
  }, { recentPkg, nowStr });
  await page.getByRole("button", { name: "Restore", exact: true }).click();
  await page.getByRole("button", { name: "Optimize", exact: true }).click();
  await page.getByRole("button", { name: "Optional apps", exact: true }).click();
  const noRecentChip = page.getByRole("button", { name: "No recent use", exact: true });
  await noRecentChip.waitFor();
  assert.equal(await noRecentChip.isDisabled(), false);
  await noRecentChip.click();
  await page.getByText("Safe Optional", { exact: true }).waitFor();
  assert.equal(await page.getByText("Recent Stream", { exact: true }).count(), 0);
});
