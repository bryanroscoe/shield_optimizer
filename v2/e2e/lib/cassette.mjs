// Cassettes: a live scenario's adb traffic, recorded from a real TV and played
// back in CI. The scenario is the same code both times; only the TV changes.
//
// A cassette is JSONL: a `cassette` header, the session's `adb` lines, and a
// `truth` line for each command the scenario itself ran to check the TV.

import { execFileSync } from "node:child_process";
import { mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { basename, join } from "node:path";
import { pathToFileURL } from "node:url";

import { E2E } from "./harness.mjs";

export const CASSETTES = join(E2E, "cassettes");

export async function liveScenarios(filters = []) {
  const found = [];
  for (const file of readdirSync(join(E2E, "live")).filter((f) => f.endsWith(".mjs")).sort()) {
    const module = await import(pathToFileURL(join(E2E, "live", file)).href);
    found.push(...module.scenarios);
  }
  return filters.length ? found.filter((s) => filters.some((f) => s.name.includes(f))) : found;
}

export function readLines(path, from = 0) {
  return readFileSync(path, "utf8").split("\n").slice(from).filter(Boolean).map((line) => JSON.parse(line));
}

/// Scrub and write one cassette. `raw` is the unscrubbed text's folder, outside the repo.
export function saveCassette({ header, identity, calls, truths, raw }) {
  const lines = [header, { kind: "identity", text: identity }, ...calls, ...truths];
  mkdirSync(raw, { recursive: true });
  mkdirSync(join(CASSETTES, header.device), { recursive: true });
  const rawFile = join(raw, `${header.scenario}.jsonl`);
  const file = join(CASSETTES, header.device, `${header.scenario}.jsonl`);
  writeFileSync(rawFile, lines.map((line) => JSON.stringify(line)).join("\n") + "\n", { mode: 0o600 });
  try {
    execFileSync("python3", [join(E2E, "lib", "scrub.py"), "--cassette", rawFile, file], { stdio: "inherit" });
  } finally {
    rmSync(rawFile);
  }
  return file;
}

export function listCassettes() {
  return readdirSync(CASSETTES, { withFileTypes: true })
    .filter((entry) => entry.isDirectory())
    .flatMap((device) =>
      readdirSync(join(CASSETTES, device.name))
        .filter((f) => f.endsWith(".jsonl"))
        .map((f) => ({ device: device.name, scenario: basename(f, ".jsonl"), path: join(CASSETTES, device.name, f) })),
    );
}

/// The `tv` a scenario gets on playback: truth commands answer from the tape, in order.
export function tapedTv(path) {
  const lines = readLines(path);
  const [header] = lines;
  const truths = lines.filter((line) => line.kind === "truth");
  return {
    key: header.address,
    serial: header.serial,
    model: header.model,
    async shell(command) {
      const next = truths.shift();
      if (next?.command !== command) throw new Error(`the cassette has no answer for \`${command}\`; record it again`);
      return next.stdout;
    },
  };
}

export async function playCassette(ctx, scenario, path) {
  await ctx.reset({ devices: [] });
  await ctx.replay(path);
  await scenario.run(ctx, tapedTv(path));
  const { divergences } = await ctx.replayReport();
  // Reads run side by side and polls vary in number, so their order and any left
  // over don't count. Every recorded change must happen, in order.
  const different = divergences
    .filter((d) => d.kind === "unrecorded" || d.write)
    .map((d) => `${d.kind}: ${d.args.join(" ")}`);
  ctx.assert.deepEqual(different, [], "the app and this cassette disagree; if the change is intended, record it again");
}
