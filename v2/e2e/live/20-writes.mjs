// Changes the TV and puts it back: runs only on a TV enrolled with --writes.
// The TV's own answer decides each check, never the app's message.

import { openTab, settle, thenRestore } from "../lib/live-page.mjs";

const SCALE = "settings get global window_animation_scale";

async function isDisabled(tv, pkg) {
  const out = await tv.shell("pm list packages -d --user 0");
  return out.split("\n").some((line) => line.trim() === `package:${pkg}`);
}

export const scenarios = [
  {
    name: "disable-and-enable-an-app",
    writes: true,
    async run(ctx, tv) {
      const pkg = "com.android.printspooler";
      const run = (cmd) => ctx.invoke(cmd, { serial: tv.key, package: pkg });
      const wasDisabled = await isDisabled(tv, pkg);
      await thenRestore(
        async () => {
          await tv.shell(`pm enable --user 0 ${pkg}`);
          ctx.assert.equal((await run("disable_package")).ok, true);
          ctx.assert.equal(await isDisabled(tv, pkg), true, "the TV reports it disabled");
          ctx.assert.equal((await run("enable_package")).ok, true);
          ctx.assert.equal(await isDisabled(tv, pkg), false, "the TV reports it enabled");
        },
        () => tv.shell(`pm ${wasDisabled ? "disable-user" : "enable"} --user 0 ${pkg}`),
      );
    },
  },
  {
    name: "a-protected-app-is-never-disabled",
    writes: true,
    async run(ctx, tv) {
      const pkg = "com.google.android.gms";
      const result = await ctx.invoke("disable_package", { serial: tv.key, package: pkg });
      ctx.assert.equal(await isDisabled(tv, pkg), false, "the TV still has it enabled");
      ctx.assert.notEqual(result.value?.ok, true, "the app refused");
    },
  },
  {
    name: "snapshot-restores-a-setting",
    writes: true,
    async run(ctx, tv) {
      const original = (await tv.shell(SCALE)).trim();
      await thenRestore(
        async () => {
          await tv.shell("settings put global window_animation_scale 0.5");
          await openTab(ctx, tv, "snapshot");
          await ctx.page.getByRole("button", { name: "Save snapshot" }).first().click();
          await ctx.nameSnapshot();
          await settle(ctx);
          await ctx.step("saved");
          await tv.shell("settings put global window_animation_scale 1.0");

          await openTab(ctx, tv, "snapshot");
          await ctx.page.getByRole("button", { name: "Preview restore" }).first().click();
          await ctx.page.locator(".plan-table").waitFor();
          await settle(ctx);
          await ctx.step("preview");
          await ctx.page.getByRole("button", { name: "Restore this snapshot" }).click();
          await ctx.page.getByRole("button", { name: "Restored" }).waitFor({ timeout: 90_000 });
          await ctx.step("restored");
          ctx.assert.equal((await tv.shell(SCALE)).trim(), "0.5", "the TV has the snapshot's value back");
        },
        () => tv.shell(original === "null" ? "settings delete global window_animation_scale" : `settings put global window_animation_scale ${original}`),
      );
    },
  },
];
