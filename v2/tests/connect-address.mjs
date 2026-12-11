// Add by IP accepts IPv6, so the last group of `fd00::1` must never be read
// as a port when the page keys or checks an address.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { stripTypeScriptTypes } from "node:module";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const v2Root = dirname(dirname(fileURLToPath(import.meta.url)));
const source = readFileSync(join(v2Root, "src/lib/connect-address.ts"), "utf8");
const { connectKey, explicitConnectPort } = await import(
  "data:text/javascript," + encodeURIComponent(stripTypeScriptTypes(source, { mode: "strip" }))
);

for (const [typed, key] of [
  ["192.168.1.8", "192.168.1.8:5555"],
  [" 192.168.1.8:41541 ", "192.168.1.8:41541"],
  ["fd00::1", "[fd00::1]:5555"],
  ["fe80::1%17", "[fe80::1%17]:5555"],
  ["[fd00::1]", "[fd00::1]:5555"],
  ["[fd00::1]:41541", "[fd00::1]:41541"],
  ["adb-ABC-xyz._adb-tls-connect._tcp", "adb-ABC-xyz._adb-tls-connect._tcp:5555"],
]) {
  assert.equal(connectKey(typed), key, typed);
}

for (const [typed, hasPort] of [
  ["192.168.1.8:41541", true],
  ["192.168.1.8", false],
  ["fd00::1", false],
  ["fd00::1:5555", false],
  ["[fd00::1]", false],
  ["[fd00::1]:41541", true],
  ["[fe80::1%17]:41541", true],
]) {
  assert.equal(explicitConnectPort(typed), hasPort, typed);
}

console.log("connect-address: ok");
