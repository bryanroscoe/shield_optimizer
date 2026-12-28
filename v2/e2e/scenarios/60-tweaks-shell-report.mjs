// Tweaks (the screensaver flow), the expert shell's acknowledgement gate, and
// the Report-a-bug bundle built by the real backend.

import { SHIELD, shieldScenario } from "../lib/worlds.mjs";

const BASIC = "com.android.dreams.basic/com.android.dreams.basic.BasicDream";
const BACKDROP = "com.google.android.backdrop/.Backdrop";

async function secure(ctx) {
  return (await ctx.device(SHIELD.serial)).settings.secure;
}

export const scenarios = [
  {
    name: "tweaks-screensaver",
    async run(ctx) {
      await ctx.reset(shieldScenario());
      await ctx.openDevice(SHIELD.key, "tweaks");
      const page = ctx.page;
      const section = page.locator(".tweak-row").filter({ hasText: "secure.screensaver_components" }).first();
      await section.getByText(`secure.screensaver_components = ${BACKDROP}`, { exact: false }).waitFor();
      const restore = section.getByRole("button", { name: /Restore previous/ });
      ctx.assert.equal(await restore.isDisabled(), true, "nothing to restore while the original screensaver is set");
      await ctx.step("current screensaver read from the device");

      await section.getByRole("button", { name: "Basic Daydream" }).click();
      await ctx.waitFor(async () => (await secure(ctx)).screensaver_components === BASIC, { message: "Basic Daydream written" });
      ctx.assert.equal((await secure(ctx)).screensaver_enabled, "1");
      await section.getByText(`secure.screensaver_components = ${BASIC}`, { exact: false }).waitFor();
      await ctx.step("Basic Daydream");

      await section.getByRole("button", { name: "None" }).click();
      await ctx.waitFor(async () => (await secure(ctx)).screensaver_enabled === "0", { message: "screensaver off" });
      await ctx.step("None");

      await restore.click();
      await ctx.waitFor(async () => {
        const s = await secure(ctx);
        return s.screensaver_components === BACKDROP && s.screensaver_enabled === "1";
      }, { message: "previous screensaver restored" });
      await section.getByText(`secure.screensaver_components = ${BACKDROP}`, { exact: false }).waitFor();
      ctx.assert.equal(await restore.isDisabled(), true, "restored, so there is nothing left to restore");
      await ctx.step("Restore previous");

      // The device refuses the enable flag: neither setting may change.
      await ctx.fault({
        matches: "settings put secure screensaver_enabled",
        effect: { type: "fail", stderr: "java.lang.SecurityException: Permission Denial: writing to settings requires android.permission.WRITE_SECURE_SETTINGS\n", exit_code: 255 },
      });
      await section.getByRole("button", { name: "Basic Daydream" }).click();
      await page.locator(".action-message, .error, [role=status]").filter({ hasText: /screensaver/i }).first().waitFor();
      await ctx.step("refused flag write is reported");
      const s = await secure(ctx);
      ctx.assert.equal(s.screensaver_components, BACKDROP, "component unchanged after a refused flag write");
      ctx.assert.equal(s.screensaver_enabled, "1", "flag unchanged");
      ctx.assert.ok((await ctx.state()).faults[0].fired > 0, "the refusal was exercised");
    },
  },
  {
    // #99: the legacy global.background_process_limit key is ignored, while real
    // device_config + activity_manager_constants + alarm_manager_constants +
    // jobscheduler tuning updates live state and verifies readback.
    name: "tweaks-background-limit",
    async run(ctx) {
      await ctx.reset(shieldScenario());
      await ctx.openDevice(SHIELD.key, "tweaks");
      const page = ctx.page;
      // Default state (experimental flag off): read-only Cached background processes + legacy cleanup.
      await page.getByRole("heading", { name: "Cached background processes", exact: true }).waitFor();
      ctx.assert.equal(await page.locator('[data-tweak="cached-process-cap"]').count(), 0, "performance controls hidden until enabled in Settings");
      await page.getByText("Up to 32 cached apps").waitFor();
      await page.getByText("global.background_process_limit = 2 (old setting, ignored on the tested Shield TV)").waitFor();
      await ctx.step("Android's limit and the leftover key");

      await page.getByRole("button", { name: "Remove old setting" }).click();
      await ctx.waitFor(async () => (await ctx.device(SHIELD.serial)).settings.global.background_process_limit === undefined, {
        message: "leftover key deleted",
      });
      await page.getByRole("button", { name: "Remove old setting" }).waitFor({ state: "detached" });
      await page.getByText("Up to 32 cached apps").waitFor();
      await ctx.step("leftover key removed, limit unchanged");

      // Turn on Beta performance & memory tuning in Settings › Experimental.
      await page.getByRole("link", { name: "Settings" }).click();
      await page.locator("#performance-tuning").check();
      await ctx.openDevice(SHIELD.key, "tweaks");

      // Real background process cap (8 -> 4 -> reset).
      const capRow = page.locator('[data-tweak="cached-process-cap"]');
      await capRow.getByRole("button", { name: "8 apps", exact: true }).click();
      await ctx.waitFor(async () => (await ctx.device(SHIELD.serial)).device_config.activity_manager?.max_cached_processes === "8", {
        message: "max_cached_processes set to 8",
      });
      await capRow.getByText("Up to 8 cached apps").waitFor();

      await capRow.getByRole("button", { name: "4 apps", exact: true }).click();
      await ctx.waitFor(async () => (await ctx.device(SHIELD.serial)).device_config.activity_manager?.max_cached_processes === "4", {
        message: "max_cached_processes set to 4",
      });
      await capRow.getByText("Up to 4 cached apps").waitFor();

      await capRow.getByRole("button", { name: "Reset", exact: true }).click();
      await ctx.waitFor(async () => (await ctx.device(SHIELD.serial)).device_config.activity_manager?.max_cached_processes === undefined, {
        message: "max_cached_processes deleted",
      });
      await capRow.getByText("Up to 32 cached apps").waitFor();

      // App compaction (on -> reset).
      const compactionRow = page.locator('[data-tweak="app-compaction"]');
      await compactionRow.getByText("Disabled", { exact: true }).waitFor();
      await compactionRow.getByRole("button", { name: "On", exact: true }).click();
      await ctx.waitFor(async () => (await ctx.device(SHIELD.serial)).device_config.activity_manager?.use_compaction === "true", {
        message: "use_compaction set to true",
      });
      await compactionRow.getByText("Enabled", { exact: true }).waitFor();

      await compactionRow.getByRole("button", { name: "Reset", exact: true }).click();
      await ctx.waitFor(async () => (await ctx.device(SHIELD.serial)).device_config.activity_manager?.use_compaction === undefined, {
        message: "use_compaction deleted",
      });
      await compactionRow.getByText("Disabled", { exact: true }).waitFor();

      // Slow service restarts & BG CPU limit share activity_manager_constants cleanly.
      const restartsRow = page.locator('[data-tweak="slow-service-restarts"]');
      const cpuRow = page.locator('[data-tweak="bg-cpu-limit"]');
      await restartsRow.getByRole("button", { name: "On", exact: true }).click();
      await ctx.waitFor(async () => {
        const val = (await ctx.device(SHIELD.serial)).settings.global.activity_manager_constants ?? "";
        return val.includes("service_restart_duration=30000") && val.includes("service_min_restart_time_between=60000");
      }, { message: "slow service restarts written" });

      await cpuRow.getByRole("button", { name: "On", exact: true }).click();
      await ctx.waitFor(async () => {
        const val = (await ctx.device(SHIELD.serial)).settings.global.activity_manager_constants ?? "";
        return val.includes("service_restart_duration=30000") && val.includes("power_check_interval=60000") && val.includes("power_check_max_cpu_4=2");
      }, { message: "bg cpu limit composed alongside slow restarts" });

      await restartsRow.getByRole("button", { name: "Reset", exact: true }).click();
      await ctx.waitFor(async () => {
        const val = (await ctx.device(SHIELD.serial)).settings.global.activity_manager_constants ?? "";
        return !val.includes("service_restart_duration") && val.includes("power_check_interval=60000");
      }, { message: "slow restarts removed while keeping bg cpu limit" });

      await cpuRow.getByRole("button", { name: "Reset", exact: true }).click();
      await ctx.waitFor(async () => (await ctx.device(SHIELD.serial)).settings.global.activity_manager_constants === undefined, {
        message: "activity_manager_constants deleted when empty",
      });

      // Fewer background wake-ups on SHIELD (SDK 30 / Android 11): writes
      // global.alarm_manager_constants + global.job_scheduler_constants (never device_config.jobscheduler).
      const wakeupsRow = page.locator('[data-tweak="fewer-wakeups"]');
      await wakeupsRow.getByRole("button", { name: "On", exact: true }).click();
      await ctx.waitFor(async () => {
        const dev = await ctx.device(SHIELD.serial);
        const alarm = dev.settings.global.alarm_manager_constants ?? "";
        const js = dev.settings.global.job_scheduler_constants ?? "";
        const dcJs = dev.device_config.jobscheduler ?? {};
        return alarm.includes("min_interval=900000")
          && alarm.includes("allow_while_idle_long_time=1800000")
          && js.includes("max_job_max_bg_on_normal=2")
          && js.includes("max_job_max_bg_off_normal=2")
          && js.includes("min_ready_non_active_jobs_count=10")
          && Object.keys(dcJs).length === 0;
      }, { message: "fewer wake-ups applied via Android 11 global constants and verified" });

      await wakeupsRow.getByRole("button", { name: "Reset", exact: true }).click();
      await ctx.waitFor(async () => {
        const dev = await ctx.device(SHIELD.serial);
        return dev.settings.global.alarm_manager_constants === undefined
          && dev.settings.global.job_scheduler_constants === undefined;
      }, { message: "fewer wake-ups deleted" });
      await ctx.step("real performance and memory tuning applied and reset");
    },
  },
  {
    name: "shell-acknowledgement-gate",
    async run(ctx) {
      await ctx.reset(shieldScenario());
      await ctx.openDevice(SHIELD.key, "shell");
      const page = ctx.page;
      const input = page.getByPlaceholder("pm list packages -d");
      await input.fill("getprop ro.serialno");
      const run = page.getByRole("button", { name: /^Run/ }).first();
      ctx.assert.equal(await run.isDisabled(), true, "Run is disabled until acknowledged");
      await ctx.step("run gated on the acknowledgement");
      const before = (await ctx.log()).filter((i) => i.args.join(" ").includes("getprop ro.serialno") && i.args.length === 4).length;
      await page.getByText("I understand these risks", { exact: false }).click();
      await run.click();
      await page.getByText(SHIELD.serial).last().waitFor();
      await ctx.step("acknowledged, the command ran on the device");
      const after = (await ctx.log()).filter((i) => i.args.join(" ").includes("getprop ro.serialno") && i.args.length === 4).length;
      ctx.assert.ok(after > before, "the shell command reached adb only after acknowledgement");
    },
  },
  {
    name: "report-bug-diagnostics",
    async run(ctx) {
      await ctx.reset(shieldScenario());
      await ctx.openDevice(SHIELD.key, "overview");
      await ctx.page.getByRole("button", { name: "Report a bug" }).click();
      const bundle = ctx.page.getByLabel("Diagnostics");
      await ctx.waitFor(async () => (await bundle.inputValue()).includes("### Device"), { message: "diagnostics collected" });
      const text = await bundle.inputValue();
      ctx.assert.match(text, /## ATV Optimizer diagnostics/);
      ctx.assert.match(text, new RegExp(SHIELD.key.replace(/\./g, "\\.")));
      ctx.assert.match(text, /1324619053514/, "device identity from the real profile");
      ctx.assert.match(text, /com\.spocky\.projengmenu/, "HOME handlers from the real query");
      ctx.assert.match(text, /adb version: Android Debug Bridge/, "adb version from the driver");
      ctx.assert.doesNotMatch(text, /package:com\./, "no package inventory in the bundle");
      await ctx.step("bundle built from the backend");
    },
  },
];
