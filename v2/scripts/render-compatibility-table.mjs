#!/usr/bin/env node
// Deterministically renders docs/COMPATIBILITY.md from
// v2/crates/core/data/device-support.json.
//
// Usage:
//   node v2/scripts/render-compatibility-table.mjs --write [--input <json>] [--output <md>]
//   node v2/scripts/render-compatibility-table.mjs --check [--input <json>] [--output <md>]

import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const HERE = dirname(fileURLToPath(import.meta.url));
export const REPO_ROOT = resolve(HERE, "..", "..");
export const DEFAULT_INPUT = resolve(REPO_ROOT, "v2", "crates", "core", "data", "device-support.json");
export const DEFAULT_OUTPUT = resolve(REPO_ROOT, "docs", "COMPATIBILITY.md");

const TIER_SECTIONS = [
  {
    key: "fully_supported",
    heading: "Fully Supported",
    alwaysShow: true,
    summary:
      "Hardware-tested directly by the developer using [`DEVICE-TEST-SCRIPT.md`](DEVICE-TEST-SCRIPT.md). Never assigned from telemetry alone.",
  },
  {
    key: "supported",
    heading: "Supported",
    alwaysShow: false,
    summary:
      "Assigned after sustained community telemetry with high success rates and no unexplained error patterns (see [`DEVICE-SUPPORT.md`](DEVICE-SUPPORT.md)).",
  },
  {
    key: "beta",
    heading: "Beta",
    alwaysShow: true,
    summary:
      "Assigned from community reports where actions mostly work, though firmware behavior varies by model and Android TV build.",
  },
  {
    key: "not_supported",
    heading: "Not Supported",
    alwaysShow: true,
    summary:
      "Owner-confirmed platform restrictions that block or limit what ATV Optimizer can change.",
  },
];

const VALID_TIERS = new Set(TIER_SECTIONS.map((t) => t.key));

function asciiLower(value) {
  return String(value ?? "").replace(/[A-Z]/g, (c) => c.toLowerCase());
}

function cmpStr(a, b) {
  if (a < b) return -1;
  if (a > b) return 1;
  return 0;
}

function cmpOptional(a, b, presentFirst = true) {
  const hasA = typeof a === "string" && a.length > 0;
  const hasB = typeof b === "string" && b.length > 0;
  if (hasA !== hasB) return hasA ? (presentFirst ? -1 : 1) : (presentFirst ? 1 : -1);
  if (!hasA) return 0;
  return cmpStr(asciiLower(a), asciiLower(b)) || cmpStr(a, b);
}

function compareRules(a, b) {
  return (
    cmpOptional(a.match.manufacturer, b.match.manufacturer, true) ||
    cmpOptional(a.match.brand, b.match.brand, true) ||
    cmpOptional(a.match.model_prefix, b.match.model_prefix, true) ||
    cmpOptional(a.match.device, b.match.device, true) ||
    cmpStr(asciiLower(a.note), asciiLower(b.note)) ||
    cmpStr(a.note, b.note)
  );
}

function escapeTableText(value) {
  return String(value)
    .replace(/\r?\n+/g, " ")
    .replace(/\|/g, "\\|")
    .trim();
}

function formatCode(value) {
  const escaped = escapeTableText(value);
  if (!escaped.includes("`")) return `\`${escaped}\``;
  const fence = "``";
  const padded = escaped.startsWith("`") || escaped.endsWith("`") ? ` ${escaped} ` : escaped;
  return `${fence}${padded}${fence}`;
}

function formatManufacturerCell(match) {
  const parts = [];
  if (match.manufacturer) parts.push(escapeTableText(match.manufacturer));
  if (match.brand) parts.push(`brand: ${formatCode(match.brand)}`);
  return parts.length > 0 ? parts.join(" · ") : "—";
}

function validateDoc(doc) {
  if (!doc || typeof doc !== "object" || Array.isArray(doc)) {
    throw new Error("device-support.json must be a JSON object");
  }
  if (doc.schema !== 1) {
    throw new Error(`Unsupported device-support.json schema: ${JSON.stringify(doc.schema)}`);
  }
  if (typeof doc.updated !== "string" || !/^\d{4}-\d{2}-\d{2}$/.test(doc.updated)) {
    throw new Error(`Invalid updated date in device-support.json: ${JSON.stringify(doc.updated)}`);
  }
  if (!Array.isArray(doc.rules)) {
    throw new Error("device-support.json rules must be an array");
  }
  doc.rules.forEach((rule, index) => {
    if (!rule || typeof rule !== "object" || Array.isArray(rule)) {
      throw new Error(`Rule ${index} must be an object`);
    }
    if (!VALID_TIERS.has(rule.tier)) {
      throw new Error(`Rule ${index} has unsupported tier ${JSON.stringify(rule.tier)}`);
    }
    if (typeof rule.note !== "string" || rule.note.trim() === "") {
      throw new Error(`Rule ${index} is missing a non-empty note`);
    }
    if (!rule.match || typeof rule.match !== "object" || Array.isArray(rule.match)) {
      throw new Error(`Rule ${index} is missing a match object`);
    }
    const hasMatchKey = ["manufacturer", "brand", "model_prefix", "device"].some(
      (k) => typeof rule.match[k] === "string" && rule.match[k].trim() !== "",
    );
    if (!hasMatchKey) {
      throw new Error(`Rule ${index} must specify at least one match key`);
    }
  });
}

export function renderCompatibilityTable(doc) {
  validateDoc(doc);

  const grouped = new Map(TIER_SECTIONS.map((t) => [t.key, []]));
  for (const rule of doc.rules) {
    grouped.get(rule.tier).push(rule);
  }
  for (const rules of grouped.values()) {
    rules.sort(compareRules);
  }

  const countParts = TIER_SECTIONS.filter((t) => t.alwaysShow || grouped.get(t.key).length > 0).map(
    (t) => `**${grouped.get(t.key).length}** ${t.heading}`,
  );

  const lines = [
    "<!-- Generated by v2/scripts/render-compatibility-table.mjs from v2/crates/core/data/device-support.json. Do not edit by hand. -->",
    "",
    "# Device compatibility",
    "",
    `Generated directly from [\`v2/crates/core/data/device-support.json\`](../v2/crates/core/data/device-support.json) (schema \`${doc.schema}\`, last updated **${doc.updated}**, **${doc.rules.length}** rules: ${countParts.join(", ")}).`,
    "",
    "Support tiers are **informational only** — they never weaken the do-not-disable list, Home-screen guard, or safety checks, and re-enabling apps and **Emergency recovery** stay available on every device. Each rule matches the exact properties the TV itself reports (`ro.product.manufacturer`, `ro.product.model` prefix, `ro.product.device`, and optionally `ro.product.brand`). Notes below are reproduced verbatim from `device-support.json` without claiming more certainty than the evidence behind each rule.",
    "",
  ];

  if (grouped.get("supported").length === 0) {
    lines.push(
      "_No models are currently assigned to the intermediate **Supported** tier; models move from Beta to Supported through the criteria in [`DEVICE-SUPPORT.md`](DEVICE-SUPPORT.md)._",
      "",
    );
  }

  for (const section of TIER_SECTIONS) {
    const rows = grouped.get(section.key);
    if (!section.alwaysShow && rows.length === 0) continue;

    lines.push(`## ${section.heading} (${rows.length})`, "", section.summary, "");

    if (rows.length === 0) {
      lines.push("_No rules in this tier._", "");
      continue;
    }

    lines.push(
      "| Manufacturer | Model prefix | Codename (`ro.product.device`) | Notes |",
      "| --- | --- | --- | --- |",
    );

    for (const rule of rows) {
      const mfr = formatManufacturerCell(rule.match);
      const model = rule.match.model_prefix ? formatCode(rule.match.model_prefix) : "_Any model_";
      const device = rule.match.device ? formatCode(rule.match.device) : "—";
      const note = escapeTableText(rule.note);
      lines.push(`| ${mfr} | ${model} | ${device} | ${note} |`);
    }

    lines.push("");
  }

  lines.push(
    "## Not verified (unlisted devices)",
    "",
    "Any Android TV or Google TV device that does not match a rule above — or whose properties cannot be read (for example, before debugging is authorized) — shows **Not verified** (`unknown`). **Not verified** claims nothing either way: the device may still connect and work over compatible Wi-Fi ADB.",
    "",
    "- **How tiers are assigned and updated:** [`docs/DEVICE-SUPPORT.md`](DEVICE-SUPPORT.md)",
    "- **Point-in-time telemetry snapshot (install counts and under-review models):** [`docs/SUPPORTED-DEVICES.md`](SUPPORTED-DEVICES.md)",
    "- **Help rate more TVs:** keeping [pseudonymous device & error reports](../README.md#privacy) enabled sends your TV's make, model, codename, Android version, and action outcomes (never serial numbers, IP addresses, TV names, or app lists).",
    "",
    "## Updating this table",
    "",
    "Edit [`v2/crates/core/data/device-support.json`](../v2/crates/core/data/device-support.json) and regenerate this file:",
    "",
    "```sh",
    "cd v2 && npm run compatibility:write",
    "```",
    "",
    "CI checks that this file matches `device-support.json` via `cd v2 && npm run compatibility:check`.",
    "",
  );

  return lines.join("\n");
}

function parseArgs(argv) {
  let mode = null;
  let input = DEFAULT_INPUT;
  let output = DEFAULT_OUTPUT;

  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i];
    if (arg === "--write") {
      if (mode && mode !== "write") throw new Error("Choose either --write or --check, not both.");
      mode = "write";
    } else if (arg === "--check") {
      if (mode && mode !== "check") throw new Error("Choose either --write or --check, not both.");
      mode = "check";
    } else if (arg === "--input") {
      const next = argv[++i];
      if (!next) throw new Error("--input requires a path");
      input = resolve(next);
    } else if (arg === "--output") {
      const next = argv[++i];
      if (!next) throw new Error("--output requires a path");
      output = resolve(next);
    } else {
      throw new Error(`Unknown argument: ${arg}`);
    }
  }

  if (!mode) {
    throw new Error("Specify --write or --check.");
  }

  return { mode, input, output };
}

export function runCli(argv = process.argv.slice(2)) {
  const { mode, input, output } = parseArgs(argv);
  const raw = readFileSync(input, "utf8");
  const doc = JSON.parse(raw);
  const rendered = renderCompatibilityTable(doc);

  if (mode === "write") {
    mkdirSync(dirname(output), { recursive: true });
    writeFileSync(output, rendered, "utf8");
    console.log(`Wrote ${output} (${doc.rules.length} rules, updated ${doc.updated}).`);
    return 0;
  }

  if (!existsSync(output)) {
    console.error(`Missing ${output}. Run 'cd v2 && npm run compatibility:write' to generate it.`);
    return 1;
  }

  const current = readFileSync(output, "utf8");
  if (current !== rendered) {
    console.error(
      `${output} is out of date with ${input}. Run 'cd v2 && npm run compatibility:write' and commit the result.`,
    );
    return 1;
  }

  console.log(`Compatibility table is up to date (${doc.rules.length} rules, updated ${doc.updated}).`);
  return 0;
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  try {
    process.exit(runCli());
  } catch (err) {
    console.error(`render-compatibility-table: ${err instanceof Error ? err.message : String(err)}`);
    process.exit(1);
  }
}
