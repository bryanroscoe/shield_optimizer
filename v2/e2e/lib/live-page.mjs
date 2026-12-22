// Page helpers for live scenarios. A real TV answers in seconds, not
// milliseconds, so these wait for the app's own calls instead of the network.

const SLOW_TV = 90_000;

/// Resolves once no app command has been in flight for half a second.
export async function settle(ctx) {
  let quietSince = Date.now();
  await ctx.waitFor(
    async () => {
      if ((await ctx.page.evaluate(() => window.__E2E__.pending)) > 0) quietSince = Date.now();
      return Date.now() - quietSince > 500;
    },
    { timeout: SLOW_TV, interval: 100, message: "the screen to finish loading" },
  );
}

/// Runs `body`, then puts the TV back even when it failed. The first error wins.
export async function thenRestore(body, restore) {
  const errors = [];
  for (const part of [body, restore]) await part().catch((e) => errors.push(e));
  if (errors.length) throw errors[0];
}

export async function openTab(ctx, tv, tab) {
  await ctx.page.goto(`${ctx.base}/devices/${encodeURIComponent(tv.key)}`, { waitUntil: "domcontentloaded" });
  await ctx.page.locator(`#tab-${tab}`).click({ timeout: SLOW_TV });
  await settle(ctx);
}
