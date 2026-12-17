// Snapshot: save, preview against an unchanged device (no launcher change,
// real Now values), change the device, preview again, restore, and compare.

import { SHIELD, shieldScenario } from "../lib/worlds.mjs";

const PRINTSPOOLER = "com.android.printspooler";

async function previewNewest(ctx) {
  const page = ctx.page;
  // A previewed snapshot stays selected; reopen the tab for a fresh read.
  await ctx.openDevice(SHIELD.key, "snapshot");
  await page.getByRole("button", { name: "Preview restore" }).first().click();
  await page.locator(".plan-table").waitFor();
  await page.waitForLoadState("networkidle");
}

async function planRow(ctx, item) {
  return ctx.page.locator(".plan-table tr").filter({ hasText: item }).first();
}

export const scenarios = [
  {
    name: "snapshot-save-preview-restore",
    async run(ctx) {
      await ctx.reset(shieldScenario());
      const original = await ctx.device(SHIELD.serial);
      ctx.assert.ok(original.packages.disabled.includes(PRINTSPOOLER));
      ctx.assert.equal(original.settings.global.window_animation_scale, "0.5");

      await ctx.openDevice(SHIELD.key, "snapshot");
      const page = ctx.page;
      await page.getByRole("button", { name: "Save snapshot" }).first().click();
      await ctx.nameSnapshot();
      await page.getByRole("button", { name: "Preview restore" }).first().waitFor();
      await ctx.step("snapshot saved");

      await previewNewest(ctx);
      const willChange = page.locator(".plan-totals .foot-card").filter({ hasText: "Will change" });
      ctx.assert.match(await willChange.innerText(), /\b0 items\b/, "an unchanged device has nothing to change");
      const home = page.locator('tr[data-plan-item="launcher"]');
      ctx.assert.equal(await home.count(), 1);
      ctx.assert.match(await home.getAttribute("class"), /plan-noop/, "no launcher change proposed");
      ctx.assert.match(await home.innerText(), /com\.spocky\.projengmenu[\s\S]*no change/);
      const scale = await planRow(ctx, "global.window_animation_scale");
      ctx.assert.match(await scale.innerText(), /0\.5/, "Now shows the device's real value");
      await ctx.step("preview of an unchanged device: no launcher change, real Now values");

      // Change the device behind the app's back.
      await ctx.shell(SHIELD.serial, `pm enable ${PRINTSPOOLER}`);
      await ctx.shell(SHIELD.serial, "settings put global window_animation_scale 1.0");
      await ctx.shell(SHIELD.serial, "pm enable com.google.android.tvlauncher; cmd package set-home-activity --user 0 com.google.android.tvlauncher/.MainActivity");
      ctx.assert.match((await ctx.device(SHIELD.serial)).home.resolved, /tvlauncher/);

      await previewNewest(ctx);
      ctx.assert.match(await (await planRow(ctx, PRINTSPOOLER)).innerText(), /ENABLED[\s\S]*DISABLED/);
      ctx.assert.match(await (await planRow(ctx, "global.window_animation_scale")).innerText(), /1\.0[\s\S]*0\.5/);
      const homeChange = page.locator('tr[data-plan-item="launcher"]');
      ctx.assert.doesNotMatch((await homeChange.getAttribute("class")) ?? "", /plan-noop/);
      ctx.assert.match(await homeChange.innerText(), /tvlauncher[\s\S]*com\.spocky\.projengmenu/);
      await ctx.step("preview after changes");

      await page.getByRole("button", { name: "Restore this snapshot" }).click();
      await page.getByRole("button", { name: "Restored" }).waitFor({ timeout: 60_000 });
      await ctx.step("restored");

      const after = await ctx.device(SHIELD.serial);
      ctx.assert.ok(after.packages.disabled.includes(PRINTSPOOLER), "recorded app disabled again");
      ctx.assert.equal(after.settings.global.window_animation_scale, "0.5", "setting written back");
      ctx.assert.match(after.home.resolved, /com\.spocky\.projengmenu/, "Home is back on the snapshot's launcher");
      for (const pkg of original.packages.disabled) {
        ctx.assert.ok(after.packages.disabled.includes(pkg), `${pkg} disabled as in the snapshot`);
      }
    },
  },
  {
    name: "snapshot-drift-and-editable-restore",
    async run(ctx) {
      await ctx.reset(shieldScenario());
      const original = await ctx.device(SHIELD.serial);
      ctx.assert.ok(original.packages.disabled.includes(PRINTSPOOLER));
      ctx.assert.equal(original.settings.global.window_animation_scale, "0.5");

      await ctx.openDevice(SHIELD.key, "snapshot");
      const page = ctx.page;
      await page.getByRole("button", { name: "Save snapshot" }).first().click();
      await ctx.nameSnapshot("Before OTA update");
      await page.getByRole("button", { name: /Check for drift/i }).first().waitFor();

      // Clean match right after saving.
      await page.getByRole("button", { name: /Check for drift/i }).first().click();
      const clean = page.locator('[data-drift-status="clean"]');
      await clean.waitFor();
      ctx.assert.match(await clean.innerText(), /matches 'Before OTA update'\./);
      await ctx.step("drift check clean match");

      // Simulate post-update drift: re-enable printspooler and revert animation scale.
      await ctx.shell(SHIELD.serial, `pm enable ${PRINTSPOOLER}`);
      await ctx.shell(SHIELD.serial, "settings put global window_animation_scale 1.0");

      await page.getByRole("button", { name: /Check for drift/i }).first().click();
      const drifted = page.locator('[data-drift-status="drifted"]');
      await drifted.waitFor();
      const driftText = (await drifted.innerText()).replace(/\s+/g, " ");
      ctx.assert.match(driftText, /2 changes since this snapshot/);
      ctx.assert.match(driftText, /re-enabled · disabled → enabled/);
      ctx.assert.match(driftText, /Window animation scale · 0\.5× → 1×/);
      await ctx.step("drift check detected post-update drift");

      // Open Preview restore… from drift panel and skip the setting write.
      await drifted.getByRole("button", { name: /Preview restore…/i }).click();
      await page.locator(".plan-table").waitFor();
      await page.getByRole("checkbox", { name: "Apply setting global.window_animation_scale" }).uncheck();
      const restoreBtn = page.getByRole("button", { name: "Restore selected (1 of 2)", exact: true });
      await restoreBtn.waitFor();
      await ctx.step("editable restore preview with setting skipped");

      await restoreBtn.click();
      await page.getByRole("button", { name: "Restored" }).waitFor({ timeout: 60_000 });
      await ctx.step("partial restore applied");

      const after = await ctx.device(SHIELD.serial);
      ctx.assert.ok(after.packages.disabled.includes(PRINTSPOOLER), "selected app was disabled");
      ctx.assert.equal(
        after.settings.global.window_animation_scale,
        "1.0",
        "unchecked setting was skipped and left at 1.0",
      );
    },
  },
];
