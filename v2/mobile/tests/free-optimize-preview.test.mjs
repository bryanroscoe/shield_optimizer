import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { chromium } from "playwright";
import { startViteServer } from "./helpers/vite-harness.mjs";

// Real Dashboard / Optimize / Apps / AppDetailSheet / PaywallSheet against a
// mocked Free-tier backend matching core's real rules:
// - prepare_optimize is Free (both Optimize preview and Restore)
// - disable_package allows 1 Safe non-launcher disable on Free, counted only
//   on confirmed TV success
// - Caution / Unknown / Uninstall / apply_performance_settings stay Pro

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

const SAFE_A = {
  package: "com.example.safe_a",
  name: "Safe Bloat A",
  method: "disable",
  risk: "safe",
  optimize_description: "Safe preinstalled promo app.",
  restore_description: "Restore promo app.",
  default_optimize: true,
  default_restore: false,
  uninstall_recommended: false,
  play_store: true,
};

const SAFE_B = {
  package: "com.example.safe_b",
  name: "Safe Bloat B",
  method: "disable",
  risk: "safe",
  optimize_description: "Another safe preinstalled app.",
  restore_description: "Restore safe app B.",
  default_optimize: true,
  default_restore: false,
  uninstall_recommended: false,
  play_store: true,
};

const CAUTION_APP = {
  package: "com.example.caution",
  name: "Voice Helper",
  method: "disable",
  risk: "medium",
  optimize_description: "Voice search helper.",
  restore_description: "Restore voice helper.",
  default_optimize: false,
  default_restore: true,
  uninstall_recommended: false,
  play_store: false,
};

const CATALOG = [SAFE_A, SAFE_B, CAUTION_APP];

const VERDICTS = {
  [SAFE_A.package]: { kind: "safe", reason: SAFE_A.optimize_description, source: "reviewed_catalog" },
  [SAFE_B.package]: { kind: "safe", reason: SAFE_B.optimize_description, source: "reviewed_catalog" },
  [CAUTION_APP.package]: {
    kind: "caution",
    reason: "Reviewed and rated medium risk — removable, but you may notice it go. Voice search helper.",
    source: "reviewed_catalog",
  },
};

const BILLING_FREE = {
  entitlement: "free",
  sources: [],
  distribution: "play",
  license_key_entry: false,
  available: true,
  play: { state: "not_owned" },
  offer: { product_id: "atvopt_pro", formatted_price: "$4.99", title: "ATV Optimizer Pro", name: "ATV Optimizer Pro", description: "" },
  tips_available: true,
  tip_offers: [],
  tip_pending: false,
  ack_pending: false,
  product_id: "atvopt_pro",
};

async function openFree(t, { screen = "optimize", freeRemaining = 1, states = null, disableResult = null } = {}) {
  const page = await browser.newPage({ viewport: { width: 390, height: 1200 } });
  t.after(() => page.close());
  const initialStates = states ?? {
    [SAFE_A.package]: "enabled",
    [SAFE_B.package]: "enabled",
    [CAUTION_APP.package]: "enabled",
  };
  await page.addInitScript(({ catalog, verdicts, billing, freeRemaining, initialStates, disableResult }) => {
    window.calls = [];
    window.freeRemaining = freeRemaining;
    window.states = { ...initialStates };
    window.nextDisableResult = disableResult;
    window.__TAURI_INTERNALS__ = {
      transformCallback: () => 0,
      invoke: async (command, args) => {
        window.calls.push({ command, args });
        switch (command) {
          case "get_entitlement": return "free";
          case "free_disable_status": return { remaining: window.freeRemaining, limit: 1 };
          case "billing_status":
          case "billing_refresh": return billing;
          case "license_info": return null;
          case "list_devices":
            return [{
              id: 1, serial: "A:5555", name: "Living Room TV", model: "Shield", status: "device",
              connection: "network", device_type: "shield", properties: { serial_number: "SHIELD-1" },
            }];
          case "wireless_status": return { connected: true, serial: "A:5555", host: "A" };
          case "wireless_connect": return { ok: true, message: "connected" };
          case "health_report":
            return {
              ram: { total_mb: 3000, used_mb: 2000, free_mb: 1000, swap_mb: 0 },
              storage: { total: "16G", used: "8G", available: "8G", used_percent: 50 },
              display: { resolution: "3840x2160", refresh_hz: 60, hdr_types: [] },
              top_memory: [],
              temperature_c: 50,
              audio_device: null,
            };
          case "app_list_for_device": return catalog;
          case "package_states": return { ...window.states };
          case "list_other_packages": return [];
          case "user_installed_packages": return [];
          case "list_installed_packages": return [];
          case "app_memory_map": return { [catalog[0].package]: 48, [catalog[1].package]: 32 };
          case "app_storage_map": return {};
          case "app_usage_map": return {};
          case "safety_info":
            return verdicts[args.package] ?? { kind: "unknown", reason: "Not in catalog.", source: "no_record" };
          case "prepare_optimize": {
            const mode = args.mode;
            return {
              mode,
              items: catalog.map((entry) => {
                const st = window.states[entry.package] ?? "missing";
                if (mode === "optimize") {
                  return st === "enabled"
                    ? { entry, action: { kind: "disable" }, memory_mb: entry.package === catalog[0].package ? 48 : 32, install_source: "preinstalled" }
                    : { entry, action: { kind: "skip", reason: "already_disabled" }, memory_mb: null, install_source: "preinstalled" };
                }
                return st === "disabled"
                  ? { entry, action: { kind: "enable" }, memory_mb: null, install_source: "preinstalled" }
                  : { entry, action: { kind: "skip", reason: "already_enabled" }, memory_mb: null, install_source: "preinstalled" };
              }),
            };
          }
          case "disable_package": {
            const v = verdicts[args.package];
            if (!v || v.kind !== "safe" || window.freeRemaining <= 0) {
              throw "LOCKED:curated_debloat";
            }
            if (window.nextDisableResult) {
              const out = window.nextDisableResult;
              window.nextDisableResult = null;
              if (out.ok) {
                window.states[args.package] = "disabled";
                window.freeRemaining -= 1;
              }
              return out;
            }
            window.states[args.package] = "disabled";
            window.freeRemaining -= 1;
            return { ok: true, message: "disabled" };
          }
          case "enable_package":
            window.states[args.package] = "enabled";
            return { ok: true, message: "enabled" };
          case "uninstall_package":
            throw "LOCKED:curated_debloat";
          case "apply_performance_settings":
            throw "LOCKED:tweaks_write";
          case "list_launchers": return [];
          case "current_launcher": return { package: null, component: null };
          default: return { ok: true, message: "done" };
        }
      },
    };
  }, { catalog: CATALOG, verdicts: VERDICTS, billing: BILLING_FREE, freeRemaining, initialStates, disableResult });

  await page.goto(origin);
  await page.evaluate(async (target) => {
    const { session } = await import("/src/lib/session.svelte.ts");
    const { router } = await import("/src/lib/router.svelte.ts");
    await session.loadEntitlement();
    await session.connect("A", 5555);
    router.reset("dashboard");
    if (target !== "dashboard") router.navigate(target);
  }, screen);
  return page;
}

test("Free user previews Optimize plan from Dashboard and multi-select Apply opens Paywall", async (t) => {
  const page = await openFree(t, { screen: "dashboard" });
  const cta = page.getByRole("button", { name: /Review app choices/ });
  await cta.waitFor();
  assert.equal(await cta.locator(".pro-marker").count(), 0, "Review app choices should not wear a PRO wall badge");
  await cta.click();

  await page.getByRole("region", { name: "Free preview" }).waitFor();
  await page.getByText("Plan preview · 1 free disable").waitFor();
  await page.getByRole("button", { name: "Details for Safe Bloat A" }).waitFor();
  await page.getByRole("button", { name: "Details for Safe Bloat B" }).waitFor();

  // Both recommended Safe apps start selected -> Apply requires Pro and opens Paywall.
  await page.getByRole("button", { name: "Apply optimization (Pro)" }).click();
  await page.getByRole("dialog", { name: "ATV Optimizer Pro" }).waitFor();
  const writes = await page.evaluate(() =>
    window.calls.filter((c) => ["disable_package", "uninstall_package", "apply_performance_settings"].includes(c.command)),
  );
  assert.deepEqual(writes, [], "opening paywall must not write to the TV");
});

test("Free user can run 1 free Safe disable from Optimize without animation tweaks, then Restore for free", async (t) => {
  const page = await openFree(t, { screen: "optimize" });
  await page.getByRole("button", { name: "Details for Safe Bloat A" }).waitFor();
  await page.getByRole("button", { name: "Details for Safe Bloat B" }).waitFor();

  // Deselect Safe Bloat B so only 1 Safe app remains selected.
  await page.getByRole("button", { name: "Toggle Safe Bloat B" }).click();

  const applyBtn = page.getByRole("button", { name: "Disable 1 app (1 free)" });
  await applyBtn.waitFor();
  await applyBtn.click();

  // Confirmation clearly states it uses the 1 free disable and won't touch animations.
  const dialog = page.getByRole("dialog");
  await dialog.getByText(/Uses your 1 free disable\. Re-enabling is always free\./).waitFor();
  await dialog.getByText(/Animation scales aren't changed without Pro\./).waitFor();
  await dialog.getByRole("button", { name: "Disable (1 free)" }).click();

  // Reloads plan with Safe Bloat A now gone and remaining free disables at 0.
  await page.getByText("Plan preview · 1 free disable").waitFor({ state: "detached" });
  await page.getByRole("button", { name: "Details for Safe Bloat A" }).waitFor({ state: "detached" });
  await page.getByRole("button", { name: "Apply optimization (Pro)" }).waitFor();

  const applied = await page.evaluate(() =>
    window.calls.filter((c) => ["disable_package", "apply_performance_settings"].includes(c.command)),
  );
  assert.deepEqual(
    applied.map((c) => [c.command, c.args.package]),
    [["disable_package", SAFE_A.package]],
    "only the 1 free disable should run, never apply_performance_settings",
  );

  // Switch to Restore: Free user can re-enable Safe Bloat A with no Pro gate or animation tweak.
  await page.getByRole("button", { name: "Restore" }).click();
  await page.getByRole("button", { name: "Re-enable all disabled" }).click();
  const restoreBtn = page.getByRole("button", { name: "Apply restore" });
  await restoreBtn.waitFor();
  assert.equal(await page.getByRole("button", { name: /Apply restore \(Pro\)/ }).count(), 0);
  await restoreBtn.click();

  const restoreDialog = page.getByRole("dialog");
  await restoreDialog.getByText(/Animation scales aren't changed without Pro\./).waitFor();
  await restoreDialog.getByRole("button", { name: "Restore" }).click();

  await page.getByText(/Nothing to restore/).waitFor();
  const restoreWrites = await page.evaluate(() =>
    window.calls.filter((c) => ["enable_package", "apply_performance_settings"].includes(c.command)),
  );
  assert.deepEqual(
    restoreWrites.map((c) => [c.command, c.args.package]),
    [["enable_package", SAFE_A.package]],
  );
});

test("Free preview Try free button opens Safe app detail sheet with 1 FREE badge", async (t) => {
  const page = await openFree(t, { screen: "optimize" });
  await page.getByRole("button", { name: /Try free: Safe Bloat A/ }).click();
  const sheet = page.getByRole("dialog", { name: "App details for Safe Bloat A" });
  await sheet.waitFor();
  await sheet.getByRole("button", { name: /Disable\s*1 FREE/ }).waitFor();
  await sheet.getByRole("button", { name: /Uninstall\s*PRO/ }).waitFor();
});

test("Apps screen scopes 1 free disable to Safe apps, preserves credit on TV refusal, and locks after use", async (t) => {
  const page = await openFree(t, {
    screen: "apps",
    disableResult: { ok: false, message: "SecurityException: refused by firmware" },
  });
  await page.getByText("Voice Helper").waitFor();

  // Caution app shows PRO even while 1 free disable remains; confirming opens Paywall.
  await page.getByText("Voice Helper").click();
  const cautionSheet = page.getByRole("dialog", { name: "App details for Voice Helper" });
  await cautionSheet.getByRole("button", { name: /Disable\s*PRO/ }).click();
  await page.getByRole("dialog", { name: "Disable Voice Helper?" }).getByRole("button", { name: "Disable" }).click();
  await page.getByRole("dialog", { name: "ATV Optimizer Pro" }).waitFor();
  await page.getByRole("dialog", { name: "ATV Optimizer Pro" }).getByRole("button", { name: "Not now" }).click();
  assert.equal(await page.evaluate(() => window.freeRemaining), 1);

  // Safe app shows 1 FREE; first attempt returns ok:false -> credit stays at 1.
  await page.getByText("Safe Bloat A").click();
  const safeSheet = page.getByRole("dialog", { name: "App details for Safe Bloat A" });
  await safeSheet.getByRole("button", { name: /Disable\s*1 FREE/ }).click();
  const confirm1 = page.getByRole("dialog", { name: "Disable Safe Bloat A?" });
  await confirm1.getByText(/Uses your 1 free disable/).waitFor();
  await confirm1.getByRole("button", { name: "Disable" }).click();
  await page.getByText(/Couldn't disable Safe Bloat A/).waitFor();
  assert.equal(await page.evaluate(() => window.freeRemaining), 1);

  // Second attempt on Safe Bloat A succeeds -> consumes the 1 free disable.
  await page.getByText("Safe Bloat A", { exact: true }).click();
  const safeSheet2 = page.getByRole("dialog", { name: "App details for Safe Bloat A" });
  await safeSheet2.getByRole("button", { name: /Disable\s*1 FREE/ }).click();
  await page.getByRole("dialog", { name: "Disable Safe Bloat A?" }).getByRole("button", { name: "Disable" }).click();
  await page.getByText(/Disabled Safe Bloat A using your free disable\./).waitFor();
  assert.equal(await page.evaluate(() => window.freeRemaining), 0);

  // Opening Safe Bloat B now shows PRO and opens Paywall.
  await page.getByText("Safe Bloat B", { exact: true }).click();
  const safeBSheet = page.getByRole("dialog", { name: "App details for Safe Bloat B" });
  await safeBSheet.getByRole("button", { name: /Disable\s*PRO/ }).click();
  await page.getByRole("dialog", { name: "Disable Safe Bloat B?" }).getByRole("button", { name: "Disable" }).click();
  await page.getByRole("dialog", { name: "ATV Optimizer Pro" }).waitFor();
});
