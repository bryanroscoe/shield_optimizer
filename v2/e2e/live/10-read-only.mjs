// Reads only: safe on any enrolled TV, including one somebody is watching.
// Each check compares the screen with what the TV says when asked directly.

import { openTab, settle } from "../lib/live-page.mjs";

const READ_ONLY_TABS = ["overview", "health", "optimize", "apps", "launcher", "tweaks", "snapshot", "sideload"];
const RESOLVE_HOME =
  "cmd package resolve-activity --brief -a android.intent.action.MAIN -c android.intent.category.HOME --user 0";

export const scenarios = [
  {
    name: "screens-load",
    async run(ctx, tv) {
      await ctx.page.goto(`${ctx.base}/`);
      await ctx.page.getByText(tv.key, { exact: false }).first().waitFor();
      await settle(ctx);
      await ctx.step("devices");
      for (const tab of READ_ONLY_TABS) {
        await openTab(ctx, tv, tab);
        await ctx.step(`tab ${tab}`);
      }
      ctx.assert.deepEqual(ctx.consoleErrors.filter((e) => !e.includes("favicon")), [], "no page errors");
    },
  },
  {
    name: "health-matches-the-tv",
    async run(ctx, tv) {
      const meminfo = await tv.shell("cat /proc/meminfo");
      const totalMb = Math.floor(Number(meminfo.match(/MemTotal:\s+(\d+)/)[1]) / 1024);
      await openTab(ctx, tv, "health");
      await ctx.page.getByText(String(totalMb), { exact: false }).first().waitFor();
      await ctx.step("health");
    },
  },
  {
    name: "launcher-matches-the-tv",
    async run(ctx, tv) {
      const resolved = await tv.shell(RESOLVE_HOME);
      const home = resolved.split("\n").find((line) => line.includes("/")).split("/")[0].trim();
      await openTab(ctx, tv, "launcher");
      const row = ctx.page.locator("ul.launcher-list li").filter({ hasText: home });
      ctx.assert.match(await row.innerText(), /current default/i, `${home} is marked as the TV's Home`);
      await ctx.step("launcher");
    },
  },
  {
    name: "volume-note-matches-the-tv",
    async run(ctx, tv) {
      const read = async (command) => (await tv.shell(command)).trim();
      const streamer = (await read("getprop ro.hdmi.device_type")).split(",").some((type) => type.trim() === "4");
      const cec = await read("settings get global hdmi_control_enabled");
      const volume = await read("settings get global hdmi_control_volume_control_enabled");
      await openTab(ctx, tv, "remote");
      const shown = await ctx.page.getByTestId("volume-route-note").count();
      ctx.assert.equal(shown, streamer && (cec === "0" || volume === "0") ? 1 : 0, `streamer: ${streamer}, CEC ${cec}, volume ${volume}`);
      await ctx.step("remote");
    },
  },
];
