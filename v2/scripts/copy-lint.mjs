#!/usr/bin/env node
// Lints the user-visible text of both apps against the rules in
// .claude/skills/ui-copy/SKILL.md that a machine can judge. Svelte files are
// parsed with the Svelte compiler; .ts files are parsed the same way, wrapped
// in a <script lang="ts"> block. Existing violations live in a baseline that
// may only shrink: a new violation fails, and so does a baseline entry that no
// longer occurs.
//
//   npm run copy:lint                     check
//   npm run copy:lint -- --prune          drop fixed entries from the baseline
//   npm run copy:baseline                 rewrite the baseline from the code (after a rebase)
//   npm run copy:lint -- --dump           print every extracted string (TSV)

import { readFileSync, writeFileSync, readdirSync, statSync, existsSync } from "node:fs";
import { dirname, join, relative, sep } from "node:path";
import { fileURLToPath } from "node:url";
import { parse } from "svelte/compiler";

const V2 = join(dirname(fileURLToPath(import.meta.url)), "..");
const REPO = join(V2, "..");
export const DEFAULT_ROOTS = ["v2/src", "v2/mobile/src", "v2/shared"];
const BASELINE = join(V2, "scripts", "copy-lint-baseline.json");

// Files that hold no UI text, or text the app only shows to developers.
const SKIP_FILES = [
  /\.d\.ts$/,
  /demo-mock\.ts$/,
  /e2e-bridge\.ts$/,
  /\.generated\.ts$/,
  /cleanyourtv-data\.ts$/,
  /webview-compat\.ts$/,
];

// Attributes and component props that reach the screen or a screen reader.
const VISIBLE_ATTR = /^(title|alt|placeholder|aria-label|aria-description|aria-valuetext|label)$/;
const VISIBLE_PROP =
  /(label|title|text|message|description|hint|help|heading|summary|detail|caption|body|placeholder|tooltip|note|subtitle|empty|confirm|cancel|action)$/i;
const VISIBLE_DIRECTIVE = /^tip$/;

const INLINE = new Set(["a", "abbr", "b", "strong", "em", "i", "span", "small", "mark", "u", "s", "sub", "sup", "time", "br", "wbr", "bdi"]);
const CODE = new Set(["code", "kbd", "samp", "pre", "script", "style", "svg", "path"]);
const HEADING = /^(h[1-6]|legend|summary|th|dt|caption)$/;
const TITLE_CLASS = /(^|\s)[\w-]*(title|label|heading)(\s|$)/;
// Text inside these is help shown on request or a confirmation, where a longer
// explanation belongs.
const HELP_CONTAINER = /^(HelpSheet|HelpTip|HelpDetails|details|ConfirmDialog|RemovalHelp|AppColumnHelp|BrandSetupHelp|BrandSetupGuide|dialog)$/;

// Calls whose string arguments are data, keys or developer text, never UI.
const NON_UI_CALLS =
  /^(console\.\w+|invoke|call|callNative|logDebug|logInfo|logWarn|logError|debugLog|log|debug|trace|track|record\w*|emit|dispatch|send\w*|fetch|import|require|querySelector(All)?|getElementById|closest|matches|addEventListener|removeEventListener|setAttribute|getAttribute|removeAttribute|hasAttribute|toggleAttribute|getItem|setItem|removeItem|matchMedia|postMessage|goto|navigate|push|replaceState|pushState|createElement|getPropertyValue|setProperty|scrollIntoView|focus|includes|startsWith|endsWith|indexOf|lastIndexOf|split|replace|replaceAll|match|matchAll|test|search|padStart|padEnd|toLocaleString|toLocaleDateString|toLocaleTimeString|localeCompare|Intl\.\w+|URL|URLSearchParams|RegExp|Error|TypeError|RangeError|CustomEvent|Event|Set|Map|has|get|delete|add|Symbol|JSON\.parse|encodeURIComponent|decodeURIComponent|atob|btoa|join|listen|once|on|off|tauriInvoke|plugin\w*|classList\.\w+|toggle|bump|cmd|ensure|key|storageKey|prefKey|t)$/;

const CODE_SHAPE =
  /^[\s]*$|^[\w.\-/:#@?&=%+~*,[\]]+$|^[a-z][\w-]*( [a-z][\w-]*)*$|[{};<>]|=>|^\s*[.#]?[a-z-]+\s*[:(]|\bvar\(--|\d+(px|rem|em|ms|vh|vw|%)\b|^https?:|^\/|^\.\.?\//;

function isProse(text) {
  const t = text.trim();
  if (!/[A-Za-z]{2}/.test(t)) return false;
  if (/^[A-Z][a-z']+[.…]?$/.test(t)) return true;
  if (CODE_SHAPE.test(t)) return false;
  return /^[A-Z"'“(¿…0-9{]/.test(t) || /\s/.test(t);
}

function collapse(text) {
  return text.replace(/\s+/g, " ").trim();
}

function lineOf(source, offset) {
  let line = 1;
  for (let i = 0; i < offset && i < source.length; i++) if (source.charCodeAt(i) === 10) line++;
  return line;
}

function calleeName(node) {
  if (!node) return "";
  if (node.type === "Identifier") return node.name;
  if (node.type === "MemberExpression") {
    const object = calleeName(node.object);
    const property = node.property.type === "Identifier" ? node.property.name : "";
    if (object === "console" || object === "classList" || object === "JSON" || object === "Intl") return `${object}.${property}`;
    if (/^plugin/.test(object)) return object;
    return property;
  }
  return "";
}

function templateText(node, source) {
  let out = "";
  node.quasis.forEach((quasi, i) => {
    out += quasi.value.cooked ?? quasi.value.raw;
    if (i < node.expressions.length) out += "{…}";
  });
  return out;
}

// Walk an ESTree subtree and report string literals that read like UI text.
function scriptStrings(root, report, context = {}) {
  const visit = (node, parent, key) => {
    if (!node || typeof node.type !== "string") return;
    if (/^TS/.test(node.type) && node.type !== "TSAsExpression" && node.type !== "TSNonNullExpression" && node.type !== "TSSatisfiesExpression") return;
    switch (node.type) {
      case "ImportDeclaration":
      case "ExportAllDeclaration":
      case "ImportExpression":
        return;
      case "CallExpression":
      case "NewExpression": {
        const name = calleeName(node.callee);
        visit(node.callee, node, "callee");
        if (NON_UI_CALLS.test(name)) {
          // Only callbacks passed to a data call can still produce UI text.
          for (const arg of node.arguments) if (/Function/.test(arg.type)) visit(arg, node, "arguments");
          return;
        }
        for (const arg of node.arguments) visit(arg, node, "arguments");
        return;
      }
      case "BinaryExpression":
        if (/^[!=]==?$/.test(node.operator) || node.operator === "in" || node.operator === "instanceof") return;
        break;
      case "SwitchCase":
        for (const s of node.consequent) visit(s, node, "consequent");
        return;
      case "Property":
        if (node.computed) visit(node.key, node, "key");
        visit(node.value, node, "value");
        return;
      case "MemberExpression":
        visit(node.object, node, "object");
        if (node.computed && node.property.type !== "Literal") visit(node.property, node, "property");
        return;
      case "TaggedTemplateExpression":
        return;
      case "Literal":
        if (typeof node.value === "string" && isProse(node.value)) {
          report({ text: collapse(node.value), start: node.start, kind: context.kind ?? "script", name: context.name });
        }
        return;
      case "TemplateLiteral": {
        const text = templateText(node, "");
        if (isProse(text.replace(/\{…\}/g, "x"))) report({ text: collapse(text), start: node.start, kind: context.kind ?? "script", name: context.name });
        for (const e of node.expressions) visit(e, node, "expressions");
        return;
      }
    }
    for (const k of Object.keys(node)) {
      if (k === "type" || k === "start" || k === "end" || k === "loc" || k === "range" || k === "typeAnnotation" || k === "returnType" || k === "typeParameters" || k === "leadingComments" || k === "trailingComments") continue;
      const child = node[k];
      if (Array.isArray(child)) child.forEach((c) => c && typeof c === "object" && visit(c, node, k));
      else if (child && typeof child === "object" && typeof child.type === "string") visit(child, node, k);
    }
  };
  visit(root, null, null);
}

function staticClass(attributes) {
  const cls = attributes.find((a) => a.type === "Attribute" && a.name === "class");
  if (!cls || !Array.isArray(cls.value)) return "";
  return cls.value.filter((v) => v.type === "Text").map((v) => v.data).join(" ").trim();
}

// Icon ligatures (`<span class="msr">star</span>`) and aria-hidden marks aren't words.
function isHidden(node) {
  if (/(^|\s)msr(\s|$)/.test(staticClass(node.attributes))) return true;
  return node.attributes.some((a) => a.type === "Attribute" && a.name === "aria-hidden" && Array.isArray(a.value) && attrStatic(a) === "true");
}

function attrStatic(attr) {
  if (!Array.isArray(attr.value)) return null;
  return attr.value.map((v) => (v.type === "Text" ? v.data : "{…}")).join("");
}

// Extract every user-visible string from a Svelte (or wrapped .ts) source.
export function extractStrings(source, file, offsetBase = 0) {
  const ast = parse(source, { modern: true });
  const items = [];
  // Components and elements the current node sits inside, outermost first.
  const ancestors = [];
  const push = (item) =>
    items.push({ file, line: lineOf(source, item.start) - offsetBase, inHelp: ancestors.some((a) => HELP_CONTAINER.test(a)), ...item });

  for (const script of [ast.module, ast.instance]) {
    if (script) scriptStrings(script.content, push);
  }

  const visitAttributes = (node, tag) => {
    const label = node.attributes.find((a) => a.type === "Attribute" && /^(label|title|heading)$/i.test(a.name));
    const labelText = label ? attrStatic(label) : null;
    for (const attr of node.attributes) {
      const isComponent = node.type === "Component";
      if (attr.type === "Attribute") {
        const visible = VISIBLE_ATTR.test(attr.name) || (isComponent && VISIBLE_PROP.test(attr.name));
        if (/^on/.test(attr.name)) {
          if (attr.value && !Array.isArray(attr.value) && attr.value.type === "ExpressionTag") scriptStrings(attr.value.expression, push);
          continue;
        }
        if (!visible || attr.value === true) continue;
        const context = { kind: "attr", name: attr.name, tag, label: attr === label ? null : labelText };
        if (Array.isArray(attr.value)) {
          const text = attrStatic(attr);
          if (attr.value.some((v) => v.type === "Text") && isProse(text.replace(/\{…\}/g, "x"))) {
            push({ text: collapse(text), start: attr.start, ...context });
          }
          for (const v of attr.value) if (v.type === "ExpressionTag") scriptStrings(v.expression, (i) => push({ ...i, ...context }), context);
        } else if (attr.value.type === "ExpressionTag") {
          scriptStrings(attr.value.expression, (i) => push({ ...i, ...context }), context);
        }
      } else if (attr.type === "UseDirective" && VISIBLE_DIRECTIVE.test(attr.name) && attr.expression) {
        scriptStrings(attr.expression, (i) => push({ ...i, kind: "attr", name: attr.name, tag }), { kind: "attr", name: attr.name });
      }
    }
  };

  // Gather inline text into one message per block element, so a sentence
  // split by <strong> or {expr} is judged whole.
  const visitFragment = (fragment, parentTag, parentClass) => {
    let message = "";
    let start = null;
    let heading = null;
    const flush = () => {
      const text = collapse(message);
      if (text && isProse(text.replace(/\{…\}/g, "x"))) push({ text, start, kind: "text", tag: parentTag, cls: parentClass });
      message = "";
      start = null;
    };
    const inlineInto = (nodes) => {
      for (const node of nodes) {
        if (node.type === "Text") {
          if (start === null && node.data.trim()) start = node.start;
          message += node.data;
        } else if (node.type === "ExpressionTag") {
          if (start === null) start = node.start;
          const e = node.expression;
          if (e.type === "Literal" && typeof e.value === "string") message += e.value;
          else {
            message += "{…}";
            scriptStrings(e, push, { kind: "text" });
          }
        } else if (node.type === "RegularElement" && INLINE.has(node.name)) {
          visitAttributes(node, node.name);
          if (isHidden(node)) continue;
          if (node.name === "br") message += " ";
          else inlineInto(node.fragment.nodes);
        } else if (node.type === "RegularElement" && CODE.has(node.name)) {
          if (start === null) start = node.start;
          message += "{…}";
        } else if (node.type === "Comment") {
          continue;
        } else {
          if (node.type === "Component" || node.type === "RenderTag") message += "{…}";
          const before = items.length;
          visitNode(node);
          const first = items.slice(before).find((i) => i.kind === "text");
          if (node.type !== "RegularElement" || !first) continue;
          if (HEADING.test(node.name) || TITLE_CLASS.test(staticClass(node.attributes))) {
            heading = first.text;
          } else if (heading) {
            first.heading = heading;
            heading = null;
          }
        }
      }
    };
    inlineInto(fragment.nodes);
    flush();
  };

  const visitNode = (node) => {
    switch (node.type) {
      case "RegularElement":
      case "SvelteElement":
      case "Component":
      case "SvelteComponent":
      case "SvelteSelf":
      case "SvelteFragment":
      case "SlotElement":
      case "TitleElement": {
        if (node.type === "RegularElement" && CODE.has(node.name)) return;
        visitAttributes(node, node.name);
        if (node.type === "RegularElement" && isHidden(node)) return;
        if (node.fragment) {
          ancestors.push(node.name);
          visitFragment(node.fragment, node.name, node.attributes ? staticClass(node.attributes) : "");
          ancestors.pop();
        }
        return;
      }
      case "IfBlock":
        if (node.test) scriptStrings(node.test, () => {});
        visitFragment(node.consequent, "if", "");
        if (node.alternate) visitFragment(node.alternate, "if", "");
        return;
      case "EachBlock":
        visitFragment(node.body, "each", "");
        if (node.fallback) visitFragment(node.fallback, "each", "");
        return;
      case "AwaitBlock":
        for (const f of [node.pending, node.then, node.catch]) if (f) visitFragment(f, "await", "");
        return;
      case "KeyBlock":
        visitFragment(node.fragment, "key", "");
        return;
      case "SnippetBlock":
        visitFragment(node.body, "snippet", "");
        return;
      case "ExpressionTag":
      case "HtmlTag":
        scriptStrings(node.expression, push);
        return;
      case "RenderTag":
        scriptStrings(node.expression, push);
        return;
      case "ConstTag":
        scriptStrings(node.declaration, push);
        return;
      default:
        if (node.fragment) visitFragment(node.fragment, node.type, "");
    }
  };

  visitFragment(ast.fragment, "root", "");
  return items;
}

const TS_PREFIX = '<script lang="ts">\n';

export function extractFile(path, base = REPO) {
  const source = readFileSync(path, "utf8");
  const file = relative(base, path).split(sep).join("/");
  if (path.endsWith(".svelte")) return extractStrings(source, file);
  // Svelte refuses `</script>` inside a script block, which a .ts file never needs as text.
  return extractStrings(TS_PREFIX + source.replaceAll("</script>", "<\\/script>") + "\n</script>", file, 1);
}

function walk(dir, out = []) {
  for (const name of readdirSync(dir)) {
    if (name === "node_modules" || name.startsWith(".")) continue;
    const path = join(dir, name);
    if (statSync(path).isDirectory()) walk(path, out);
    else if (/\.(svelte|ts)$/.test(name) && !SKIP_FILES.some((re) => re.test(name))) out.push(path);
  }
  return out;
}

export function collect(roots = DEFAULT_ROOTS, base = REPO) {
  const items = [];
  for (const root of roots) for (const path of walk(join(base, root)).sort()) items.push(...extractFile(path, base));
  return items;
}

// ---- rules -------------------------------------------------------------

// Each `pattern` was seen in this repo's UI text; see the skill for the why.
const FILLER = /\b(simply|please|successfully|easily|seamlessly|effortlessly|basically|actually)\b|(?<!not )\bjust\b/i;
const AI_PHRASES = /\b(make sure|note:|tip:|feel free|don't worry|oops|in order to|allows you to|helps you|here's|here is|rest assured)/i;
const STATUS_NOTE = /(^|[.:]\s)New:|\b(coming soon|not built yet|this is experimental|work in progress)\b/i;
const NARRATES_UI = /\b(this (screen|page|view|tab|section|dialog) (shows|lets|tells|is where)|here you can|below you can)\b/i;
const FIRST_PERSON = /\b(we|we're|we've|we'll|our|ours|us)\b/i;
const EM_DASH_JOIN = /[\p{L}\p{N})}…'"’”]\s*—\s*[\p{L}\p{N}({]/u;
const HELPER_CLASS = /(^|[\s-])(muted|small|desc|lede|note|hint|help|subtle|sub|intro|info|prose|fine|detail)(\s|$|-)/;
export const HELPER_MAX = 140;
const STOP = new Set("a an the and or but of to in on at for from with by is are be it its this that your you can will not no".split(" "));

export const GLOSSARY = [
  { pattern: /\bGoogle Play Store\b/, use: "Play Store" },
  { pattern: /\b(at any time|any time)\b/i, use: "anytime" },
  { pattern: /\bhome app\b/, use: "Home app" },
  { pattern: /\b(could not|unable to|failed to)\b/i, use: "Couldn't" },
  { pattern: /\b(wifi|wi fi)\b|\bwi-fi\b(?<!Wi-Fi)/i, use: "Wi-Fi" },
  { pattern: /\b(Network|Wireless|USB) Debugging\b/, use: "sentence case, as Android writes it: Network debugging" },
  { pattern: /\be-mail\b/i, use: "email" },
  { pattern: /\bokay\b/i, use: "OK" },
  { pattern: /\.\.\./, use: "…" },
  { pattern: /[’‘“”]/, use: "straight quotes and apostrophes" },
  { pattern: /\b(tap|taps|tapping|tapped)\b/i, use: "click", scope: /^v2\/src\// },
  { pattern: /\b(click|clicks|clicking|clicked)\b/i, use: "tap", scope: /^v2\/mobile\// },
];

function contentWords(text) {
  return text
    .toLowerCase()
    .replace(/\{…\}/g, " ")
    .split(/[^a-z0-9']+/)
    .filter((w) => w.length > 2 && !STOP.has(w))
    .map((w) => w.slice(0, 6));
}

// A description that only restates its label: every content word of a label
// of two or more words reappears in the description's first sentence.
export function repeatsLabel(label, text) {
  const words = contentWords(label);
  if (words.length < 2) return false;
  const first = new Set(contentWords(text.split(/(?<=[.?!:])\s/)[0]));
  return words.every((w) => first.has(w));
}

export const RULES = [
  { id: "filler", check: (i) => FILLER.test(i.text) && `cut "${i.text.match(FILLER)[0]}"` },
  { id: "ai-phrase", check: (i) => AI_PHRASES.test(i.text) && `cut or rephrase "${i.text.match(AI_PHRASES)[0]}"` },
  { id: "exclamation", check: (i) => /[\p{L}\p{N})]!(\s|$)/u.test(i.text) && "no exclamation marks" },
  { id: "em-dash", check: (i) => EM_DASH_JOIN.test(i.text) && "an em dash joining clauses: use a period, colon or comma" },
  { id: "status-note", check: (i) => STATUS_NOTE.test(i.text) && "a status note: a badge already says it, or it isn't the reader's business" },
  { id: "narrates-ui", check: (i) => NARRATES_UI.test(i.text) && "a sentence about how the screen works" },
  { id: "first-person", check: (i) => FIRST_PERSON.test(i.text) && `"${i.text.match(FIRST_PERSON)[0]}": the app doesn't speak as "we"; name the app or say what happens` },
  {
    id: "glossary",
    check: (i) => {
      const hit = GLOSSARY.find((g) => (!g.scope || g.scope.test(i.file)) && g.pattern.test(i.text));
      return hit && `"${i.text.match(hit.pattern)[0]}": use ${hit.use}`;
    },
  },
  {
    id: "helper-length",
    check: (i) =>
      i.kind === "text" && !i.inHelp && /^(p|span|small|div)$/.test(i.tag ?? "") && HELPER_CLASS.test(i.cls ?? "") &&
      i.text.length > HELPER_MAX &&
      `helper text over ${HELPER_MAX} characters (${i.text.length}): cut it, or move the explanation behind help`,
  },
  {
    id: "repeats-label",
    check: (i) => {
      const label = i.heading ?? (/^(desc|description|hint|help|detail|subtitle|message|body)/i.test(i.name ?? "") ? i.label : null);
      return label && repeatsLabel(label, i.text) && `restates its label "${label}"`;
    },
  },
];

export function lint(items) {
  const findings = [];
  for (const item of items) {
    for (const rule of RULES) {
      const message = rule.check(item);
      if (message) findings.push({ rule: rule.id, file: item.file, line: item.line, text: item.text, message });
    }
  }
  return findings;
}

function baselineKey(f) {
  return `${f.file}\t${f.rule}\t${f.text}`;
}

export function compareBaseline(findings, baseline) {
  const counts = new Map();
  for (const f of findings) counts.set(baselineKey(f), (counts.get(baselineKey(f)) ?? 0) + 1);
  const added = [];
  const seen = new Map();
  for (const f of findings) {
    const key = baselineKey(f);
    const n = (seen.get(key) ?? 0) + 1;
    seen.set(key, n);
    if (n > (baseline[key] ?? 0)) added.push(f);
  }
  const fixed = Object.entries(baseline)
    .filter(([key, n]) => (counts.get(key) ?? 0) < n)
    .map(([key]) => key);
  return { added, fixed, counts };
}

function main(argv) {
  const items = collect();
  if (argv.includes("--dump")) {
    for (const i of items) console.log([i.file, i.line, i.kind, i.tag ?? "", i.name ?? "", i.cls ?? "", i.text].join("\t"));
    return 0;
  }
  const findings = lint(items);
  const baseline = existsSync(BASELINE) ? JSON.parse(readFileSync(BASELINE, "utf8")) : {};
  const { added, fixed, counts } = compareBaseline(findings, baseline);

  // Rewrites the baseline from what the code says now. Use it after rebasing
  // over someone else's copy changes; growth shows up in the diff for review.
  if (argv.includes("--write-baseline")) {
    writeFileSync(BASELINE, JSON.stringify(Object.fromEntries([...counts].sort()), null, 2) + "\n");
    console.log(`copy-lint: wrote ${findings.length} findings to the baseline.`);
    return 0;
  }
  if (argv.includes("--prune")) {
    const next = Object.fromEntries(
      Object.entries(baseline)
        .map(([key, n]) => [key, Math.min(n, counts.get(key) ?? 0)])
        .filter(([, n]) => n > 0),
    );
    writeFileSync(BASELINE, JSON.stringify(next, null, 2) + "\n");
    console.log(`copy-lint: pruned ${fixed.length} fixed entries.`);
    fixed.length = 0;
  }

  for (const f of added) console.error(`${f.file}:${f.line}  [${f.rule}] ${f.message}\n    "${f.text}"`);
  for (const key of fixed) {
    const [file, rule, text] = key.split("\t");
    console.error(`${file}  [${rule}] fixed, but still in the baseline: "${text}"`);
  }
  if (fixed.length) console.error("\nRun `npm run copy:lint -- --prune` to drop fixed entries from the baseline.");
  if (added.length) console.error(`\n${added.length} new copy finding(s). Rules: .claude/skills/ui-copy/SKILL.md`);
  if (added.length || fixed.length) return 1;
  const baselined = Object.values(baseline).reduce((a, b) => a + b, 0);
  console.log(`copy-lint: ${items.length} strings checked, no new findings (${baselined} baselined).`);
  return 0;
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) {
  process.exitCode = main(process.argv.slice(2));
}
