// Remote › the note under the volume buttons, through the real command layer: the
// simulated Shield was captured with HDMI-CEC volume control off (its remote uses
// infrared), so the note shows, opens the Shield's setup, and clears once CEC is on.

import { SHIELD, shieldScenario } from "../lib/worlds.mjs";

const CEC_VOLUME = "settings put global hdmi_control_volume_control_enabled";
const SETUP = "com.nvidia.irtuner/.ui.activity.AvSystemControlSetupActivity";

export const scenarios = [
  {
    name: "remote-volume-route-ipc",
    async run(ctx) {
      await ctx.reset(shieldScenario());
      const read = async () => (await ctx.invoke("volume_route", { serial: SHIELD.key })).value;
      ctx.assert.deepEqual(await read(), { cec_volume_off: true, shield_setup: true });
      await ctx.shell(SHIELD.serial, `${CEC_VOLUME} 1`);
      ctx.assert.deepEqual(await read(), { cec_volume_off: false, shield_setup: true });
      await ctx.shell(SHIELD.serial, "settings delete global hdmi_control_volume_control_enabled");
      ctx.assert.equal((await read()).cec_volume_off, false, "an unset value claims nothing");
      ctx.assert.equal((await ctx.state()).gaps.length, 0, "no simulator gaps");
    },
  },
  {
    name: "remote-volume-route-ui",
    async run(ctx) {
      await ctx.reset(shieldScenario());
      await ctx.openDevice(SHIELD.key, "remote");
      const note = ctx.page.getByTestId("volume-route-note");
      await note.getByText("Volume can't reach your TV").waitFor();
      await ctx.step("volume note on the simulated Shield");
      await note.getByRole("button", { name: "Volume setup" }).click();
      await ctx.waitFor(async () => (await ctx.device(SHIELD.serial)).started.some((s) => s.includes(SETUP)), { message: "Volume setup opened on the TV" });
      await ctx.shell(SHIELD.serial, `${CEC_VOLUME} 1`);
      await note.waitFor({ state: "detached" });
      await ctx.step("note cleared after HDMI-CEC is on");
      ctx.assert.equal((await ctx.state()).gaps.length, 0, "no simulator gaps");
    },
  },
];
