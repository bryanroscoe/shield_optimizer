// Every committed cassette, played back through the UI. See README → Live runs and cassettes.

import { listCassettes, liveScenarios, playCassette } from "../lib/cassette.mjs";

const byName = new Map((await liveScenarios()).map((s) => [s.name, s]));

export const scenarios = listCassettes().map(({ device, scenario, path }) => ({
  name: `cassette-${device}-${scenario}`,
  run(ctx) {
    ctx.assert.ok(byName.has(scenario), `no live scenario named ${scenario} for ${path}`);
    return playCassette(ctx, byName.get(scenario), path);
  },
}));
