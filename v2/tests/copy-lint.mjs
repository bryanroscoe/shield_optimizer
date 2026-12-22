// The copy lint (scripts/copy-lint.mjs) reads UI text out of Svelte and TS the
// way the app shows it, applies the rules from .claude/skills/ui-copy/SKILL.md,
// and holds existing findings in a baseline that may only shrink.

import assert from "node:assert/strict";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { collect, lint, compareBaseline, repeatsLabel } from "../scripts/copy-lint.mjs";

const FIXTURES = join(dirname(fileURLToPath(import.meta.url)), "fixtures", "copy-lint");
const items = collect(["v2/src", "v2/mobile/src"], FIXTURES);
const texts = items.map((i) => i.text);
const findings = lint(items);
const rulesFor = (file, text) =>
  findings.filter((f) => f.file.endsWith(file) && f.text.startsWith(text)).map((f) => f.rule).sort();

// Extraction: a sentence split by markup is one message; icons, code, classes,
// storage keys, debug logs and invoke() arguments aren't UI text.
assert.ok(texts.some((t) => t.startsWith("Simply tap Disable on a row.")), "inline <strong> stays in its sentence");
assert.ok(texts.includes("Unlock"), "an icon ligature isn't part of the button label");
assert.ok(texts.includes("Run {…} to list them."), "code is a placeholder, not words");
assert.ok(texts.includes("Turn on WiFi first"), "a title attribute is UI text");
assert.ok(texts.includes("Saving…") && texts.includes("Saved."), "both branches of a status expression are read");
for (const hidden of ["Please ignore this debug line, it is not UI.", "Some Value With Spaces", "Restore mode", "flex items-center gap-2", "shieldopt.notesSeenVersion", "primary just-wide", "star"]) {
  assert.ok(!texts.includes(hidden), `"${hidden}" isn't UI text`);
}
assert.ok(items.find((i) => i.text.startsWith("This long explanation")).inHelp, "help content is marked as help");

// Every rule fires on the bad fixture.
assert.deepEqual(rulesFor("Bad.svelte", "Saved successfully"), ["exclamation", "filler"]);
assert.deepEqual(rulesFor("Bad.svelte", "Could not reach"), ["em-dash", "glossary"]);
assert.deepEqual(rulesFor("Bad.svelte", "Restore plan lets you"), ["repeats-label"]);
assert.deepEqual(rulesFor("Bad.svelte", "Simply tap"), ["ai-phrase", "filler", "first-person", "glossary", "helper-length", "narrates-ui"]);
assert.deepEqual(rulesFor("Bad.svelte", "New: code pairing"), ["narrates-ui", "status-note"]);
assert.deepEqual(rulesFor("Bad.svelte", "Turn on WiFi"), ["glossary"]);
assert.deepEqual(rulesFor("Bad.svelte", "This long explanation"), [], "length is not judged inside help");
// Click on desktop, tap on the phone.
assert.deepEqual(rulesFor("strings.ts", "Click a row"), ["glossary"]);
assert.deepEqual(rulesFor("strings.ts", "Tap a row"), []);
// And nothing fires on the good one.
assert.deepEqual(findings.filter((f) => f.file.endsWith("Good.svelte")), []);

assert.equal(repeatsLabel("Disable the stock launcher?", "Disable the stock launcher and hand Home to Monet?"), true);
assert.equal(repeatsLabel("Optimize is a Pro feature", "Pro unlocks the full plan."), false);
assert.equal(repeatsLabel("Snapshots", "Snapshots record your setup."), false, "a one-word label can't be restated");

// The baseline: a known finding passes, a new one fails, and a fixed one left
// in the baseline fails too.
const one = findings.find((f) => f.rule === "status-note");
const key = `${one.file}\t${one.rule}\t${one.text}`;
const all = Object.fromEntries(findings.map((f) => [`${f.file}\t${f.rule}\t${f.text}`, 0]));
for (const f of findings) all[`${f.file}\t${f.rule}\t${f.text}`] += 1;
assert.deepEqual(compareBaseline(findings, all), { added: [], fixed: [], counts: compareBaseline(findings, all).counts });
const withoutOne = { ...all };
delete withoutOne[key];
assert.deepEqual(compareBaseline(findings, withoutOne).added.map((f) => f.rule), ["status-note"]);
assert.deepEqual(compareBaseline(findings.filter((f) => f !== one), all).fixed, [key]);

console.log(`Copy lint passed: ${items.length} fixture strings, ${findings.length} findings, baseline only shrinks.`);
