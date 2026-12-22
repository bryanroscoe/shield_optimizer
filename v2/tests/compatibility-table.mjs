import assert from "node:assert/strict";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import {
  DEFAULT_INPUT,
  DEFAULT_OUTPUT,
  renderCompatibilityTable,
  runCli,
} from "../scripts/render-compatibility-table.mjs";

const realDoc = JSON.parse(readFileSync(DEFAULT_INPUT, "utf8"));
const committedMd = readFileSync(DEFAULT_OUTPUT, "utf8");

// 1. Committed docs/COMPATIBILITY.md matches device-support.json byte-for-byte.
assert.equal(runCli(["--check"]), 0, "docs/COMPATIBILITY.md must be up to date");
assert.equal(committedMd, renderCompatibilityTable(realDoc));

// 2. Deterministic across input rule orderings.
const reversedDoc = { ...realDoc, rules: [...realDoc.rules].reverse() };
assert.equal(
  renderCompatibilityTable(reversedDoc),
  committedMd,
  "rendered table must be independent of rule order in device-support.json",
);

// 3. Every rule appears in its exact tier section with its verbatim note.
const sectionOf = (md, headingPrefix) => {
  const start = md.indexOf(`\n## ${headingPrefix}`);
  assert.notEqual(start, -1, `missing section ## ${headingPrefix}`);
  const next = md.indexOf("\n## ", start + 4);
  return md.slice(start, next === -1 ? md.length : next);
};

const fullySection = sectionOf(committedMd, "Fully Supported (");
const betaSection = sectionOf(committedMd, "Beta (");
const notSupportedSection = sectionOf(committedMd, "Not Supported (");
assert.equal(committedMd.includes("\n## Supported ("), false, "empty Supported tier is omitted");

for (const rule of realDoc.rules) {
  const bucket =
    rule.tier === "fully_supported"
      ? fullySection
      : rule.tier === "beta"
        ? betaSection
        : notSupportedSection;
  assert.ok(
    bucket.includes(`| ${rule.note} |`),
    `expected verbatim note in ${rule.tier} section: ${rule.note}`,
  );
}

// 4. Synthetic doc: Supported tier rendered when present, escaping and brand rules work.
const synthetic = {
  schema: 1,
  updated: "2026-12-17",
  rules: [
    {
      match: { manufacturer: "Acme", model_prefix: "TV`One", device: "dev|1" },
      tier: "supported",
      note: "Works | tested\nacross builds.",
    },
    {
      match: { brand: "OnlyBrand" },
      tier: "beta",
      note: "Brand-only rule.",
    },
  ],
};
const syntheticMd = renderCompatibilityTable(synthetic);
assert.ok(syntheticMd.includes("## Supported (1)"), "Supported tier appears when populated");
assert.equal(
  syntheticMd.includes("No models are currently assigned to the intermediate **Supported** tier"),
  false,
);
assert.ok(syntheticMd.includes("| Acme | ``TV`One`` | `dev\\|1` | Works \\| tested across builds. |"));
assert.ok(syntheticMd.includes("| brand: `OnlyBrand` | _Any model_ | — | Brand-only rule. |"));

// 5. The hand-written pages never call a rated TV "Not verified".
// Codenames match in any case and model rules match by prefix, as in engine/support.rs.
const isRated = (code) =>
  realDoc.rules.some(({ match }) => {
    const reported = code.toLowerCase();
    if (match.device) return reported === match.device.toLowerCase();
    return !!match.model_prefix && reported.startsWith(match.model_prefix.toLowerCase());
  });
assert.ok(isRated("BOREAL") && isRated("TPM191E") && !isRated("river"));
for (const page of ["README.md", "docs/SUPPORTED-DEVICES.md"]) {
  let section = "";
  for (const line of readFileSync(new URL(`../../${page}`, import.meta.url), "utf8").split("\n")) {
    if (line.startsWith("#")) section = line;
    if (!line.startsWith("|") || !/Not verified/.test(section + line)) continue;
    for (const [, code] of line.matchAll(/`([^`]+)`/g)) {
      assert.ok(!isRated(code), `${page} calls ${code} Not verified, but device-support.json rates it`);
    }
  }
}

// 6. Validation errors for malformed input.
assert.throws(
  () => renderCompatibilityTable({ schema: 2, updated: "2026-12-17", rules: [] }),
  /Unsupported device-support\.json schema/,
);
assert.throws(
  () =>
    renderCompatibilityTable({
      schema: 1,
      updated: "2026-12-17",
      rules: [{ match: { manufacturer: "X" }, tier: "unknown", note: "nope" }],
    }),
  /unsupported tier/,
);
assert.throws(
  () =>
    renderCompatibilityTable({
      schema: 1,
      updated: "2026-12-17",
      rules: [{ match: {}, tier: "beta", note: "empty match" }],
    }),
  /at least one match key/,
);

// 7. CLI --write and --check drift detection in an isolated temp directory.
const dir = mkdtempSync(join(tmpdir(), "atvopt-compat-"));
try {
  const inputPath = join(dir, "device-support.json");
  const outputPath = join(dir, "COMPATIBILITY.md");
  writeFileSync(inputPath, JSON.stringify(synthetic, null, 2), "utf8");

  assert.equal(runCli(["--check", "--input", inputPath, "--output", outputPath]), 1, "missing output fails --check");
  assert.equal(runCli(["--write", "--input", inputPath, "--output", outputPath]), 0, "--write succeeds");
  assert.equal(runCli(["--check", "--input", inputPath, "--output", outputPath]), 0, "--check passes after --write");

  writeFileSync(outputPath, `${readFileSync(outputPath, "utf8")}\nextra drift\n`, "utf8");
  assert.equal(runCli(["--check", "--input", inputPath, "--output", outputPath]), 1, "drifted output fails --check");
} finally {
  rmSync(dir, { recursive: true, force: true });
}

console.log(
  `Compatibility table tests passed: ${realDoc.rules.length} committed rules verified, determinism, escaping, validation, and --write/--check drift detection.`,
);
