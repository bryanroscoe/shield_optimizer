import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { test } from "node:test";

// The LogView classifier: every shape the app shows gets its colors, and the
// parts always join back into the line they came from.

const typescriptModule = process.env.TYPESCRIPT_MODULE || "typescript";
const ts = (await import(typescriptModule)).default;
const source = await readFile(new URL("../src/lib/log-view.ts", import.meta.url), "utf8");
const compiled = ts.transpileModule(source, {
  compilerOptions: { module: ts.ModuleKind.ES2022, target: ts.ScriptTarget.ES2022 },
}).outputText;
const { classifyLog, classifyLogLine } = await import(
  `data:text/javascript;base64,${Buffer.from(compiled).toString("base64")}`
);

const kinds = (line) => line.parts.filter((p) => p.kind).map((p) => [p.kind, p.text]);
const joined = (line) => line.parts.map((p) => p.text).join("");

const SAMPLES = [
  "[12:00:01.204] OK  wireless_connect host=192.168.1.42 port=5555",
  "[12:00:02.000] ERR list_apps serial=A:5555 — device offline",
  "2026-11-08T12:00:01.204512Z  INFO atv_optimizer_mobile: wireless_connect ok",
  "2026-11-08T12:00:03.442310Z  WARN atv_optimizer_core::adb: slow reply (2.4 s)",
  "2026-11-08T12:00:03.442310Z ERROR atv_optimizer_core::adb: connect failed",
  "2026-11-08T12:00:03.442310Z DEBUG atv_optimizer_core::adb: frame 12",
  "11-08 12:00:01.204  1234  1234 I ActivityManager: Start proc com.example",
  "11-08 12:00:03.442  1234  1250 E MediaCodec: Codec reported err 0xffffffed",
  "11-08 12:00:03.442  1234  1250 W PackageManager: no signatures",
  "11-08 12:00:03.442  1234  1250 V Choreographer: frame",
  "E/AndroidRuntime( 1234): FATAL EXCEPTION: main",
  "--------- beginning of main",
  "# Frontend calls",
  "## ATV Optimizer diagnostics",
  "### Device `A:5555`",
  "- App version: 0.1.7",
  "- wireless_connect: failed",
  "- wireless_discover: ok",
  '  "reason": "uncatalogued_package",',
  "```",
  "plain text line",
  "Connection refused by the TV",
  "",
];

test("parts are lossless for every shape", () => {
  for (const sample of SAMPLES) assert.equal(joined(classifyLogLine(sample)), sample, sample);
  assert.equal(classifyLog(SAMPLES.join("\n")).map(joined).join("\n"), SAMPLES.join("\n"));
});

test("frontend calls mark OK and ERR", () => {
  const ok = classifyLogLine(SAMPLES[0]);
  assert.equal(ok.tone, "plain");
  assert.deepEqual(kinds(ok).slice(0, 3), [["time", "[12:00:01.204]"], ["ok", "OK "], ["tag", "wireless_connect"]]);
  const err = classifyLogLine(SAMPLES[1]);
  assert.equal(err.tone, "error");
  assert.deepEqual(kinds(err)[1], ["fail", "ERR"]);
});

test("native tracing lines take their level's color", () => {
  assert.equal(classifyLogLine(SAMPLES[2]).tone, "info");
  assert.equal(classifyLogLine(SAMPLES[3]).tone, "warn");
  assert.equal(classifyLogLine(SAMPLES[4]).tone, "error");
  assert.equal(classifyLogLine(SAMPLES[5]).tone, "debug");
  assert.deepEqual(kinds(classifyLogLine(SAMPLES[3])), [
    ["time", "2026-11-08T12:00:03.442310Z"],
    ["warn", "WARN"],
    ["meta", "atv_optimizer_core::adb: "],
  ]);
});

test("logcat threadtime and brief lines take their priority's color", () => {
  assert.equal(classifyLogLine(SAMPLES[6]).tone, "info");
  assert.equal(classifyLogLine(SAMPLES[7]).tone, "error");
  assert.equal(classifyLogLine(SAMPLES[8]).tone, "warn");
  assert.equal(classifyLogLine(SAMPLES[9]).tone, "debug");
  assert.deepEqual(kinds(classifyLogLine(SAMPLES[7])).map(([k]) => k), ["time", "meta", "error", "tag"]);
  assert.equal(classifyLogLine(SAMPLES[10]).tone, "error");
  assert.equal(classifyLogLine(SAMPLES[11]).tone, "debug");
});

test("report structure: sections, headings, keys, outcomes and fences", () => {
  assert.equal(classifyLogLine(SAMPLES[12]).tone, "section");
  assert.equal(classifyLogLine(SAMPLES[13]).tone, "section");
  assert.equal(classifyLogLine(SAMPLES[14]).tone, "heading");
  assert.deepEqual(kinds(classifyLogLine(SAMPLES[15])), [["meta", "- "], ["key", "App version:"]]);
  assert.deepEqual(kinds(classifyLogLine(SAMPLES[16])).at(-1), ["fail", " failed"]);
  assert.deepEqual(kinds(classifyLogLine(SAMPLES[17])).at(-1), ["ok", " ok"]);
  assert.deepEqual(kinds(classifyLogLine(SAMPLES[18])), [["key", '"reason"'], ["meta", ":"]]);
  assert.equal(classifyLogLine(SAMPLES[19]).tone, "debug");
});

test("unstructured lines fall back to plain, or error when they say so", () => {
  assert.equal(classifyLogLine(SAMPLES[20]).tone, "plain");
  assert.equal(classifyLogLine(SAMPLES[21]).tone, "error");
  assert.equal(classifyLogLine("Something went wrong (warning only)").tone, "warn");
  // A list item is structured: a key that names errors isn't one.
  assert.equal(classifyLogLine("- Error reports: on").tone, "plain");
});

test("empty text has no lines, and a CRLF line loses only its CR", () => {
  assert.deepEqual(classifyLog(""), []);
  const lines = classifyLog("a\r\nb");
  assert.deepEqual(lines.map(joined), ["a", "b"]);
});

test("a few thousand lines classify quickly", () => {
  const big = Array.from({ length: 5000 }, (_, i) => SAMPLES[i % SAMPLES.length]).join("\n");
  const start = performance.now();
  assert.equal(classifyLog(big).length, 5000);
  assert.ok(performance.now() - start < 500);
});
