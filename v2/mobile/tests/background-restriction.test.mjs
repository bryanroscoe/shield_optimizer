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

test("appsList activity filter handles boot and background filters cleanly", async () => {
  const mod = await server.ssrLoadModule("/src/lib/appsList.ts");
  const items = [
    { package: "com.boot.app", name: "Boot App", system: false, state: "enabled", entry: null, description: null },
    { package: "com.bg.app", name: "Bg App", system: false, state: "enabled", entry: null, description: null },
    { package: "com.idle.app", name: "Idle App", system: false, state: "enabled", entry: null, description: null },
  ];
  const base = {
    query: "",
    status: "all",
    showSystem: false,
    hideNotInstalled: true,
    bootPackages: new Set(["com.boot.app"]),
    recentBackgroundPackages: new Set(["com.bg.app"]),
  };
  assert.deepEqual(mod.filterOthers(items, { ...base, activity: "boot" }).map((i) => i.package), ["com.boot.app"]);
  assert.deepEqual(mod.filterOthers(items, { ...base, activity: "background" }).map((i) => i.package), ["com.bg.app"]);
  assert.deepEqual(mod.filterOthers(items, { ...base, activity: "all" }).map((i) => i.package), ["com.boot.app", "com.bg.app", "com.idle.app"]);
});

async function openApps(t, { entitlement = "pro", failDiscovery = false } = {}) {
  const context = await browser.newContext({ viewport: { width: 384, height: 812 } });
  const page = await context.newPage();
  t.after(() => context.close());

  await page.addInitScript(({ entitlement, failDiscovery }) => {
    const bgModes = new Map();
    const ops = ["RUN_ANY_IN_BACKGROUND", "RUN_IN_BACKGROUND", "WAKE_LOCK", "START_FOREGROUND"];
    const mkState = (pkg) => {
      const level = bgModes.get(pkg) ?? "default";
      return {
        package: pkg,
        supported: true,
        level,
        ops: ops.map((op) => ({
          op,
          mode: level === "strict" ? "ignore" : level === "keep_asleep" && op === "RUN_ANY_IN_BACKGROUND" ? "ignore" : "default",
        })),
        note: null,
      };
    };
    window.__TAURI_INTERNALS__ = {
      invoke: async (command, args) => {
        if (command === "get_entitlement") return entitlement;
        if (command === "wireless_connect") return { ok: true, message: "" };
        if (command === "wireless_status") return { connected: true, serial: "TV:5555", host: "TV" };
        if (command === "list_devices") {
          return [{
            id: 1,
            serial: "TV:5555",
            name: "TV",
            model: "Shield",
            status: "device",
            connection: "network",
            device_type: "shield",
            properties: null,
          }];
        }
        if (command === "list_other_packages") {
          return [
            { package: "com.example.streambox", name: "StreamBox", system: false, enabled: true },
            { package: "com.android.protected", name: "Android Protected", system: true, enabled: true },
          ];
        }
        if (command === "app_list_for_device") return [];
        if (command === "package_states") return {};
        if (command === "app_memory_map" || command === "app_usage_map" || command === "app_storage_map") return {};
        if (command === "boot_packages") {
          if (failDiscovery) return { ok: true, message: "" };
          return ["com.example.streambox"];
        }
        if (command === "recent_background_packages") {
          if (failDiscovery) throw new Error("procstats unavailable");
          return [{ package: "com.example.streambox", process_count: 1, background_percent: 6.5, cached_percent: null, summary: "Bg 6.5%" }];
        }
        if (command === "safety_info") {
          return args.package === "com.android.protected"
            ? { kind: "never_disable", reason: "Required by Android" }
            : { kind: "safe", reason: "Safe to remove", source: "reviewed_catalog" };
        }
        if (command === "app_background_state") return mkState(args.package);
        if (command === "set_app_background_restriction") {
          if (args.package === "com.android.protected" && args.mode !== "reset") {
            return { ok: false, message: "Refusing to restrict com.android.protected", state: null, unsupported_ops: [] };
          }
          if (entitlement !== "pro") throw "LOCKED:app_permission_write";
          const next = args.mode === "keep_asleep" ? "keep_asleep" : args.mode === "strict" ? "strict" : "default";
          bgModes.set(args.package, next);
          const st = mkState(args.package);
          return { ok: true, message: `Updated ${args.package}`, state: st, unsupported_ops: [] };
        }
        if (command === "billing_status") {
          return {
            entitlement,
            sources: entitlement === "pro" ? ["play"] : [],
            distribution: "play",
            license_key_entry: false,
            available: true,
            play: { state: entitlement === "pro" ? "owned" : "not_owned" },
            offer: { product_id: "atvopt_pro", formatted_price: "$4.99", title: "Pro", name: "Pro", description: "Pro" },
            ack_pending: false,
            product_id: "atvopt_pro",
          };
        }
        return { ok: true, message: "" };
      },
    };
  }, { entitlement, failDiscovery });

  await page.goto(origin);
  await page.evaluate(async (entitlement) => {
    const { session } = await import("/src/lib/session.svelte.ts");
    const { router } = await import("/src/lib/router.svelte.ts");
    session.entitlement = entitlement;
    await session.connect("TV", 5555);
    router.reset("dashboard");
    router.navigate("apps");
  }, entitlement);
  await page.getByRole("switch", { name: /Show system apps/ }).waitFor();
  return page;
}

test("mobile Apps filters Boot/Background, shows badges, and toggles Keep asleep / Strict block / Wake up", async (t) => {
  const page = await openApps(t, { entitlement: "pro" });

  const streamRow = page.locator('.app-row[data-package="com.example.streambox"]');
  await streamRow.waitFor();
  await streamRow.locator(".chip", { hasText: "Boot" }).waitFor();
  await streamRow.locator(".chip", { hasText: "Background" }).waitFor();

  await page.getByRole("button", { name: "Starts at boot", exact: true }).click();
  assert.equal(await streamRow.count(), 1);
  await page.getByRole("button", { name: "Starts at boot", exact: true }).click();

  await streamRow.click();
  const sheet = page.getByRole("dialog", { name: "App details for StreamBox" });
  const bg = sheet.getByRole("region", { name: "Background restriction" });
  const bgState = bg.locator(".bg-state");
  await bg.waitFor();
  await bgState.getByText("Default", { exact: true }).waitFor();
  await bg.getByText(/Starts at boot · Ran recently/).waitFor();

  // Unfurl disclosure
  await bg.getByRole("button", { name: /What these restrictions do/ }).click();
  await bg.getByText(/RUN_ANY_IN_BACKGROUND/).waitFor();

  await bg.getByRole("button", { name: "Keep asleep", exact: true }).click();
  await bgState.getByText("Kept asleep", { exact: true }).waitFor();

  await bg.getByRole("button", { name: "Strict block", exact: true }).click();
  await bgState.getByText("Strict block", { exact: true }).waitFor();

  await bg.getByRole("button", { name: "Wake up", exact: true }).click();
  await bgState.getByText("Default", { exact: true }).waitFor();
  await sheet.getByRole("button", { name: "Close", exact: true }).click();

  // Protected system package disables Keep asleep & Strict block.
  await page.getByRole("switch", { name: /Show system apps/ }).click();
  const sysRow = page.locator('.app-row[data-package="com.android.protected"]');
  await sysRow.click();
  const sysSheet = page.getByRole("dialog", { name: "App details for Android Protected" });
  const sysBg = sysSheet.getByRole("region", { name: "Background restriction" });
  await sysBg.getByText(/Protected app — Keep asleep and Strict block are disabled/).waitFor();
  assert.equal(await sysBg.getByRole("button", { name: "Keep asleep", exact: true }).isDisabled(), true);
  assert.equal(await sysBg.getByRole("button", { name: "Strict block", exact: true }).isDisabled(), true);
});

test("Free user sees PRO badge and reaches paywall on Keep asleep, while failed discovery reads degrade honestly", async (t) => {
  const page = await openApps(t, { entitlement: "free", failDiscovery: true });

  await page.getByRole("button", { name: "Background", exact: true }).click();
  await page.getByText(/Couldn't read recent background process stats/).waitFor();
  await page.getByRole("button", { name: "Show all activity", exact: true }).click();

  const streamRow = page.locator('.app-row[data-package="com.example.streambox"]');
  await streamRow.click();
  const sheet = page.getByRole("dialog", { name: "App details for StreamBox" });
  const keepBtn = sheet.getByRole("button", { name: /Keep asleep/ });
  assert.match(await keepBtn.innerText(), /PRO/);
  await keepBtn.click();
  await page.getByRole("dialog", { name: /Unlock Pro|ATV Optimizer Pro/i }).waitFor();
});
