// Health: every card comes from the real parsers reading the captured
// Shield's dumpsys output, and the memory table names whole processes with
// their PIDs and the same suggestion the App List gives.

import { SHIELD, shieldScenario } from "../lib/worlds.mjs";

export const scenarios = [
  {
    name: "health-cards-and-memory",
    async run(ctx) {
      await ctx.reset(shieldScenario());
      const healthWarnings = [];
      const onConsole = (msg) => {
        const text = msg.text();
        if (text.includes("[health] listInstalledPackages")) healthWarnings.push(text);
      };
      ctx.page.on("console", onConsole);
      try {
        await ctx.openDevice(SHIELD.key, "health");
        const page = ctx.page;
        // RAM comes from the captured `dumpsys meminfo` summary.
        await page.getByText("2946", { exact: false }).first().waitFor();
        for (const card of ["RAM", "Storage", "Swap", "CPU", "Temperature"]) {
          await page.getByText(card, { exact: true }).first().waitFor();
        }
        await page.getByText("3840x2160").first().waitFor();
        await ctx.step("health cards");

        const table = page.locator("table").filter({ hasText: "SUGGESTION" }).or(page.locator("table").filter({ hasText: "Suggestion" })).first();
        await table.waitFor();
        const rowFor = (process) => table.locator("tr").filter({ hasText: process }).first();

        // A process with a `:service` suffix keeps its full name, and its PID.
        const katniss = rowFor("com.google.android.katniss:interactor");
        await katniss.waitFor();
        // Each row reads "Checking…" until its safety lookup lands, and those
        // lookups share the bridge with the App List's, so wait for every row
        // to settle before reading any suggestion.
        await ctx.waitFor(async () => (await table.locator('td.suggestion-cell[data-verdict="checking"]').count()) === 0, {
          message: "every memory row's suggestion settled",
        });
        ctx.assert.match(await katniss.innerText(), /pid\s+15826/);
        // Installed/reviewed is not installer provenance: keep the suggestion reversible.
        const plexText = await rowFor("com.plexapp.android").innerText();
        ctx.assert.match(
          plexText,
          /Review: disable if unused/,
          healthWarnings.length
            ? `healthWarnings=${JSON.stringify(healthWarnings)}`
            : undefined,
        );
        ctx.assert.match(await rowFor("com.google.android.gms").innerText(), /PROTECTED/);
        ctx.assert.match(await rowFor("surfaceflinger").innerText(), /Not an app/);
        ctx.assert.match(await rowFor("surfaceflinger").innerText(), /not a package/);
        await ctx.step("memory rows: full names, pids, suggestions");

        // A disabled app has no process: disable Plex on the device and the
        // refreshed report drops it.
        await ctx.shell(SHIELD.serial, "pm disable-user --user 0 com.plexapp.android");
        await page.getByRole("button", { name: "Refresh" }).first().click();
        await ctx.waitFor(async () => (await table.locator("tr").filter({ hasText: "com.plexapp.android" }).count()) === 0, {
          message: "Plex gone from the memory table",
        });
        await ctx.step("a disabled app leaves the memory table");
      } finally {
        ctx.page.off("console", onConsole);
      }
    },
  },
  {
    name: "health-diagnostics-and-maintenance",
    async run(ctx) {
      await ctx.reset(shieldScenario());
      await ctx.openDevice(SHIELD.key, "health");
      const page = ctx.page;

      // Wait for initial health cards to finish loading.
      await page.getByRole("button", { name: "Trim RAM" }).waitFor();

      // 1. Non-destructive RAM trim
      await page.getByRole("button", { name: "Trim RAM" }).click();
      const feedback = page.locator(".diag-feedback");
      await feedback.waitFor();
      await ctx.waitFor(
        async () => /Asked \d+ background process(?:es)? to free up RAM\. [\d.]+ MB more RAM is available\./i.test(await feedback.innerText()),
        { message: "RAM trim feedback landed" },
      );

      // 2. Cache trim
      await page.getByRole("button", { name: "Clear caches" }).click();
      await ctx.waitFor(
        async () => /Caches cleared\. [\d.]+ MB freed\./i.test(await feedback.innerText()),
        { message: "Clear caches feedback landed" },
      );

      // 3. Why is it buffering? network check
      await page.getByRole("button", { name: "Run check" }).click();
      await page.getByText("No connection problems found", { exact: false }).waitFor();
      await page.getByText("192.0.2.254", { exact: false }).first().waitFor();

      // 4. Crashes & freezes digest
      await page.getByRole("button", { name: "Scan crashes" }).click();
      await page.getByText("Uptime:", { exact: false }).first().waitFor();
      await page.getByText("No recent app crashes or freezes recorded.", { exact: false }).waitFor();

      // 5. Reclaim disabled app updates scan
      await page.getByRole("button", { name: "Scan updates" }).click();
      await page.getByText("No updates found for disabled preinstalled apps.", { exact: false }).waitFor();

      await ctx.step("health diagnostics and maintenance");
    },
  },
];
