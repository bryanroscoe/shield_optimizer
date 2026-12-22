// Authoritative routing rules between Remote v2 and linked ADB (SIMULATED: TS unit tests).
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { test } from "node:test";

const ts = (await import(process.env.TYPESCRIPT_MODULE || "typescript")).default;
const compilerOptions = { module: ts.ModuleKind.ES2022, target: ts.ScriptTarget.ES2022 };

const identitySrc = await readFile(new URL("../src/lib/identity.ts", import.meta.url), "utf8");
const identityJs = ts.transpileModule(identitySrc, { compilerOptions }).outputText;
const identityUrl = `data:text/javascript;base64,${Buffer.from(identityJs).toString("base64")}`;

const typesSrc = await readFile(new URL("../src/lib/types.ts", import.meta.url), "utf8");
const typesJs = ts.transpileModule(typesSrc, { compilerOptions }).outputText;
const typesUrl = `data:text/javascript;base64,${Buffer.from(typesJs).toString("base64")}`;

const remote2TypesSrc = await readFile(new URL("../src/lib/remote2Types.ts", import.meta.url), "utf8");
const remote2TypesJs = ts.transpileModule(remote2TypesSrc, { compilerOptions }).outputText;
const remote2TypesUrl = `data:text/javascript;base64,${Buffer.from(remote2TypesJs).toString("base64")}`;

const routeSrc = await readFile(new URL("../src/lib/remoteRoute.ts", import.meta.url), "utf8");
const routeJs = ts.transpileModule(
  routeSrc
    .replace('"./identity"', `"${identityUrl}"`)
    .replace('"./types"', `"${typesUrl}"`)
    .replace('"./remote2Types"', `"${remote2TypesUrl}"`),
  { compilerOptions },
).outputText;
const route = await import(`data:text/javascript;base64,${Buffer.from(routeJs).toString("base64")}`);

const SAVED = [
  {
    id: "r2:shield",
    short: "AAA111",
    name: "Living Room Shield",
    lastHost: "192.168.1.42",
    lastPort: 6466,
    model: null,
    vendor: null,
    pairedAt: "2026-12-10T00:00:00Z",
    lastUsed: "2026-12-10T00:00:00Z",
    adbLink: { hardwareId: "HW-SHIELD-1", verifiedAt: "2026-12-10T00:00:00Z" },
  },
  {
    id: "r2:unlinked",
    short: "BBB222",
    name: "Bedroom TV",
    lastHost: "192.168.1.42",
    lastPort: 6466,
    model: null,
    vendor: null,
    pairedAt: "2026-12-10T00:00:00Z",
    lastUsed: "2026-12-10T00:00:00Z",
    adbLink: null,
  },
];

const SESSION_LIVE = {
  isConnected: true,
  liveness: "live",
  serial: "192.168.1.42:5555",
  generation: 3,
  hardwareId: "HW-SHIELD-1",
};

const REMOTE2_LIVE = {
  status: {
    tvId: "r2:shield",
    generation: 7,
    liveness: "live",
    power: "on",
    volume: null,
    textField: null,
    currentApp: null,
  },
  saved: SAVED,
};

test("linkedAdb and adbFeaturesAvailable require verified hardwareId match, never IP", () => {
  assert.equal(route.linkedAdb({ kind: "remote2", id: "r2:shield" }, SESSION_LIVE, SAVED), true);
  assert.equal(
    route.linkedAdb({ kind: "remote2", id: "r2:shield" }, { ...SESSION_LIVE, hardwareId: "hw-shield-1" }, SAVED),
    false,
  );
  assert.equal(route.linkedAdb({ kind: "remote2", id: "r2:unlinked" }, SESSION_LIVE, SAVED), false);
  assert.equal(route.adbFeaturesAvailable({ kind: "remote2", id: "r2:unlinked" }, SESSION_LIVE, SAVED), false);
  assert.equal(route.adbFeaturesAvailable({ kind: "remote2", id: "r2:shield" }, SESSION_LIVE, SAVED), true);
});

test("routeFor respects auto, adb, and remote2 preferences for linked and unlinked targets", () => {
  // auto picks remote2 when both live
  assert.deepEqual(
    route.routeFor({ kind: "remote2", id: "r2:shield" }, SESSION_LIVE, REMOTE2_LIVE, "auto", false),
    { via: "remote2", tvId: "r2:shield", generation: 7 },
  );
  // pref=adb picks linked ADB when live
  assert.deepEqual(
    route.routeFor({ kind: "remote2", id: "r2:shield" }, SESSION_LIVE, REMOTE2_LIVE, "adb", true),
    { via: "adb", serial: "192.168.1.42:5555", generation: 3, forceShell: true },
  );
  // pref=adb ignores unlinked session even at the same IP
  assert.deepEqual(
    route.routeFor({ kind: "remote2", id: "r2:unlinked" }, SESSION_LIVE, REMOTE2_LIVE, "adb", false),
    { via: "none", reason: "lost" },
  );
  // auto falls back to linked ADB when Remote v2 is lost
  assert.deepEqual(
    route.routeFor(
      { kind: "remote2", id: "r2:shield" },
      SESSION_LIVE,
      { ...REMOTE2_LIVE, status: { ...REMOTE2_LIVE.status, liveness: "lost" } },
      "auto",
      false,
    ),
    { via: "adb", serial: "192.168.1.42:5555", generation: 3, forceShell: false },
  );
  // pref=remote2 cannot strand an ADB TV that has no Remote pairing
  assert.deepEqual(
    route.routeFor({ kind: "adb" }, { ...SESSION_LIVE, hardwareId: "HW-OTHER" }, REMOTE2_LIVE, "remote2", false),
    { via: "adb", serial: "192.168.1.42:5555", generation: 3, forceShell: false },
  );
  // target=adb picks linked remote2 when pref=auto and remote2 is live
  assert.deepEqual(
    route.routeFor({ kind: "adb" }, SESSION_LIVE, REMOTE2_LIVE, "auto", false),
    { via: "remote2", tvId: "r2:shield", generation: 7 },
  );
});

test("canFallbackAfterRemote2Error never replays after wire write or unknown delivery", () => {
  assert.equal(
    route.canFallbackAfterRemote2Error("not-sent", { kind: "remote2", id: "r2:shield" }, SESSION_LIVE, SAVED, "auto"),
    true,
  );
  assert.equal(
    route.canFallbackAfterRemote2Error("written", { kind: "remote2", id: "r2:shield" }, SESSION_LIVE, SAVED, "auto"),
    false,
  );
  assert.equal(
    route.canFallbackAfterRemote2Error("unknown", { kind: "remote2", id: "r2:shield" }, SESSION_LIVE, SAVED, "auto"),
    false,
  );
  assert.equal(
    route.canFallbackAfterRemote2Error("not-sent", { kind: "remote2", id: "r2:shield" }, SESSION_LIVE, SAVED, "remote2"),
    false,
  );
  assert.equal(
    route.canFallbackAfterRemote2Error("not-sent", { kind: "remote2", id: "r2:unlinked" }, SESSION_LIVE, SAVED, "auto"),
    false,
  );
});
