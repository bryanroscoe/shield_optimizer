// `npm run testadb -- <command>`: the app's UI and command layer against a real TV.
//
//   enroll <name> <ip[:port]> [--ask] [--writes]
//                      remember a TV. --ask shows the "Allow debugging?" prompt on it;
//                      --writes marks a TV you can afford to break.
//   list
//   run <name> [filter…] [--record] [--video]
//                      run e2e/live on it; --record saves cassettes, --video films the app
//   emulator install|start|stop
//                      a disposable Google TV on this computer, enrolled as "emulator"

import { spawnSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";
import { chromium } from "playwright";

import { liveScenarios, readLines, saveCassette } from "./lib/cassette.mjs";
import { auditFailure } from "./lib/audit.mjs";
import { ARTIFACTS, E2E, buildServer, control, scenarioContext, serverBinary, startServer, startVite } from "./lib/harness.mjs";
import { writeContactSheet, writeReport } from "./lib/report.mjs";

const HOME = process.env.TESTADB_HOME || join(homedir(), ".config", "atvopt-testadb");
const KEY = join(HOME, "identity.pem");
const TVS = join(HOME, "tvs.json");
const IDENTITY = "getprop; settings list global; settings list secure; settings list system";

const args = process.argv.slice(2);
const flags = new Set(args.filter((a) => a.startsWith("--")));
const [command, ...rest] = args.filter((a) => !a.startsWith("--"));

function fail(message) {
  console.error(message);
  process.exit(1);
}

function enrolled() {
  return existsSync(TVS) ? JSON.parse(readFileSync(TVS, "utf8")) : {};
}

async function enroll(name, target, { ask, writes }) {
  await buildServer();
  mkdirSync(HOME, { recursive: true, mode: 0o700 });
  const address = target.includes(":") ? target : `${target}:5555`;
  const result = spawnSync(serverBinary(), ["enroll", address, "--key", KEY, ...(ask ? ["--ask"] : [])], {
    encoding: "utf8",
    stdio: ["ignore", "pipe", "inherit"],
  });
  if (result.status !== 0) fail(ask ? "Not enrolled." : "Not enrolled. If the TV hasn't allowed the test key yet, add --ask.");
  const tv = { ...JSON.parse(result.stdout.trim().split("\n").at(-1)), writes };
  writeFileSync(TVS, JSON.stringify({ ...enrolled(), [name]: tv }, null, 2), { mode: 0o600 });
  console.log(`${name}: ${tv.model} at ${tv.address}${writes ? ", writes allowed" : ", read-only"}`);
}

/// Truth commands go to the TV directly, past the app, and are kept for the cassette.
function realTv(server, tv, truths) {
  return {
    key: tv.address,
    serial: tv.serial,
    model: tv.model,
    async shell(line) {
      const stdout = await server.shell(tv.serial, line);
      truths.push({ kind: "truth", command: line, stdout });
      return stdout;
    },
  };
}

async function runScenario({ browser, ui, url, name, tv, scenario, record }) {
  const server = control(url);
  await server.clearLive();
  const ctx = await scenarioContext({ browser, base: ui, serverUrl: url, name: `live-${name}-${scenario.name}`, video: flags.has("--video") });
  const report = { name: scenario.name, dir: ctx.dir, consoleErrors: ctx.consoleErrors };
  const truths = [];
  const session = (await server.live()).session;
  const from = existsSync(session) ? readFileSync(session, "utf8").split("\n").length - 1 : 0;
  try {
    await scenario.run(ctx, realTv(server, tv, truths));
    const { refused } = await server.live();
    if (refused.length) throw new Error(`the live guard refused: ${[...new Set(refused)].join(" | ")}`);
    const faults = auditFailure(ctx.findings());
    if (faults) throw new Error(faults);
    if (!record) return { ...report, ok: true };
    // Leaving the page stops its polls, so the tape ends here.
    await ctx.page.goto("about:blank");
    const header = {
      kind: "cassette",
      scenario: scenario.name,
      device: name,
      model: tv.model,
      serial: tv.serial,
      address: tv.address,
      android: (await server.shell(tv.serial, "getprop ro.build.version.release")).trim(),
      recorded: new Date().toISOString().slice(0, 10),
    };
    const calls = readLines(session, from).filter((line) => line.kind === "adb");
    const identity = await server.shell(tv.serial, IDENTITY);
    console.log(`    saved ${saveCassette({ header, identity, calls, truths, raw: join(HOME, "raw") })}`);
    return { ...report, ok: true };
  } catch (error) {
    await ctx.step("FAILED").catch(() => {});
    return { ...report, ok: false, error: String(error?.stack ?? error) };
  } finally {
    await ctx.close();
    await writeContactSheet(browser, ctx.dir, ctx.steps, { title: `${scenario.name} on ${name}` });
  }
}

async function run(name, filters) {
  const tv = enrolled()[name] ?? fail(`No TV named ${name}. Enrolled: ${Object.keys(enrolled()).join(", ") || "none"}`);
  const scenarios = (await liveScenarios(filters)).filter((s) => tv.writes || !s.writes);
  if (!scenarios.length) fail("No live scenario matches.");
  await buildServer();
  const server = await startServer([
    "--live", tv.address, "--live-serial", tv.serial, "--live-key", KEY, ...(tv.writes ? ["--live-writes"] : []),
  ]);
  let vite;
  let browser;
  const results = [];
  try {
    vite = await startVite();
    browser = await chromium.launch();
    for (const scenario of scenarios) {
      const started = Date.now();
      console.log(`\n▶ ${scenario.name} on ${name}`);
      const result = await runScenario({ browser, ui: vite.url, url: server.url, name, tv, scenario, record: flags.has("--record") });
      results.push({ ...result, ms: Date.now() - started });
      if (result.ok) console.log(`  ✓ ${scenario.name} (${((Date.now() - started) / 1000).toFixed(1)}s)`);
      else console.log(`  ✗ ${scenario.name}: ${result.error}`);
    }
  } finally {
    await browser?.close().catch(() => {});
    await vite?.vite.close().catch(() => {});
    server.child.kill("SIGKILL");
    // The session file in here is what the TV said, unscrubbed.
    rmSync(server.dataDir, { recursive: true, force: true });
  }
  const failed = results.filter((r) => !r.ok).length;
  console.log(`\nReport: ${writeReport(ARTIFACTS, results, { title: `ATV Optimizer on ${name}` })}`);
  console.log(`${scenarios.length - failed}/${scenarios.length} live scenarios passed on ${name}`);
  process.exit(failed ? 1 : 0);
}

async function emulator(action) {
  const script = (verb) => spawnSync(join(E2E, "emulator.sh"), [verb], { encoding: "utf8", stdio: ["ignore", "pipe", "inherit"], env: { ...process.env, TESTADB_HOME: HOME } });
  if (action === "start" && !existsSync(KEY)) {
    await buildServer();
    mkdirSync(HOME, { recursive: true, mode: 0o700 });
    spawnSync(serverBinary(), ["enroll", "127.0.0.1:1", "--key", KEY], { stdio: "ignore" });
  }
  const result = script(action ?? "");
  if (result.status !== 0) process.exit(1);
  if (action === "start") await enroll("emulator", result.stdout.trim().split("\n").at(-1), { ask: false, writes: true });
}

if (command === "enroll" && rest.length === 2) await enroll(rest[0], rest[1], { ask: flags.has("--ask"), writes: flags.has("--writes") });
else if (command === "list") for (const [name, tv] of Object.entries(enrolled())) console.log(`${name}\t${tv.address}\t${tv.model}\t${tv.writes ? "writes" : "read-only"}`);
else if (command === "run" && rest.length) await run(rest[0], rest.slice(1));
else if (command === "emulator") await emulator(rest[0]);
else fail(readFileSync(new URL(import.meta.url), "utf8").split("\n").filter((l) => l.startsWith("//")).map((l) => l.slice(3)).join("\n"));
