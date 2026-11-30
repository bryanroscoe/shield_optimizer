#!/usr/bin/env node
// Fails when the built app calls a JavaScript builtin that the oldest
// supported Android System WebView (src/lib/webview-support.json) lacks and
// src/lib/webview-compat.ts does not shim. Such a call throws
// "x.foo is not a function" on those phones, as `.replaceAll` did at startup
// and `.at` did in every sheet before the shims.
//
// It matches call sites in the minified output, so it is a tripwire for the
// builtins listed below, not a parser. Add a row when you start using a newer
// builtin, together with its shim or a higher minimum.
//
// Usage: node scripts/check-webview-compat.mjs [build-dir]

import { readFile, readdir } from "node:fs/promises";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const mobile = fileURLToPath(new URL("../", import.meta.url));

/// [first Chromium with it, name, pattern over minified code]
export const BUILTINS = [
  [84, "WeakRef", /\bnew WeakRef\(/],
  [84, "FinalizationRegistry", /\bnew FinalizationRegistry\(/],
  [85, "String.prototype.replaceAll", /\.replaceAll\(/],
  [85, "Promise.any", /\bPromise\.any\(/],
  [86, "Element.prototype.replaceChildren", /\.replaceChildren\(/],
  [87, "Intl.Segmenter", /\bIntl\.Segmenter\b/],
  // esbuild turns a regex literal with a flag above the target into new RegExp(…, flags).
  [90, "RegExp d flag", /\bnew RegExp\([^;]{0,400}?,\s*["'`][gimsuyv]*d[gimsuyv]*["'`]\)/],
  [92, "Array/String.prototype.at", /\.at\(/],
  [92, "crypto.randomUUID", /\.randomUUID\(/],
  [93, "Object.hasOwn", /\bObject\.hasOwn\(/],
  [97, "Array.prototype.findLast", /\.findLast(Index)?\(/],
  [98, "structuredClone", /\bstructuredClone\(/],
  [99, "Intl.supportedValuesOf", /\bIntl\.supportedValuesOf\(/],
  [99, "HTMLInputElement.prototype.showPicker", /\.showPicker\(/],
  [100, "AbortSignal.prototype.throwIfAborted", /\.throwIfAborted\(/],
  [103, "AbortSignal.timeout", /\bAbortSignal\.timeout\(/],
  [105, "Element.prototype.checkVisibility", /\.checkVisibility\(/],
  [106, "Intl.NumberFormat.prototype.formatRange", /\.formatRange(ToParts)?\(/],
  [110, "Array.prototype.toSorted/toReversed/toSpliced", /\.to(Sorted|Reversed|Spliced)\(/],
  [110, "Array.prototype.with", /\.with\(/],
  [111, "String.prototype.isWellFormed/toWellFormed", /\.(isWellFormed|toWellFormed)\(/],
  [111, "document.startViewTransition", /\.startViewTransition\(/],
  [112, "RegExp v flag", /\bnew RegExp\([^;]{0,400}?,\s*["'`][dgimsuy]*v[dgimsuy]*["'`]\)/],
  [114, "HTMLElement.prototype.showPopover", /\.(showPopover|hidePopover|togglePopover)\(/],
  [116, "AbortSignal.any", /\bAbortSignal\.any\(/],
  [117, "Object.groupBy/Map.groupBy", /\b(Object|Map)\.groupBy\(/],
  [119, "Promise.withResolvers", /\bPromise\.withResolvers\(/],
  [120, "URL.canParse", /\bURL\.canParse\(/],
  [121, "Array.fromAsync", /\bArray\.fromAsync\(/],
  [122, "Set methods", /\.(union|intersection|difference|symmetricDifference|isSubsetOf|isSupersetOf|isDisjointFrom)\(/],
  [122, "Iterator helpers", /\bIterator\.from\(|\.(values|keys|entries)\(\)\.(map|filter|take|drop|flatMap|reduce|toArray|forEach|some|every|find)\(/],
  [126, "URL.parse", /\bURL\.parse\(/],
  [128, "Promise.try", /\bPromise\.try\(/],
  [136, "RegExp.escape", /\bRegExp\.escape\(/],
];

/// Names src/lib/webview-compat.ts provides on every supported WebView.
export const SHIMMED = new Set(["Array/String.prototype.at", "crypto.randomUUID"]);

/// Every builtin in `code` newer than `minimum` without a shim.
export function unsupportedBuiltins(code, minimum) {
  return BUILTINS.filter(([since, name, pattern]) => since > minimum && !SHIMMED.has(name) && pattern.test(code)).map(
    ([since, name, pattern]) => {
      const match = pattern.exec(code);
      const excerpt = code.slice(Math.max(0, match.index - 60), match.index + 40).replace(/\s+/g, " ");
      return { name, since, excerpt };
    },
  );
}

const FALLBACK = /@supports not \(color: ?color-mix\(in srgb, ?red, ?red\)\) ?\{[^{}]*\{([^{}]*)\}\s*\}/g;

/// color-mix() declarations in built CSS without the fallback that
/// scripts/color-mix-fallback.mjs adds for WebViews before Chromium 111.
export function colorMixWithoutFallback(css) {
  const fallbacks = [...css.matchAll(FALLBACK)];
  const covered = fallbacks.reduce((n, m) => n + m[1].split(";").filter((d) => d.trim()).length, 0);
  const all = (css.replace(FALLBACK, "").match(/[\w-]+\s*:[^;{}]*color-mix\(/g) ?? []).length;
  return all - covered;
}

export async function minimumChromium() {
  const support = JSON.parse(await readFile(join(mobile, "src/lib/webview-support.json"), "utf8"));
  return support.minimumChromium;
}

async function main() {
  const dir = process.argv[2] ?? join(mobile, "build");
  const minimum = await minimumChromium();
  const assets = join(dir, "assets");
  const all = await readdir(assets);
  const files = all.filter((f) => f.endsWith(".js"));
  let failed = false;
  for (const file of all.filter((f) => f.endsWith(".css"))) {
    const missing = colorMixWithoutFallback(await readFile(join(assets, file), "utf8"));
    if (missing > 0) {
      failed = true;
      console.error(`${file}: ${missing} color-mix() declarations have no fallback for WebViews before Chromium 111.`);
    }
  }
  for (const file of files) {
    for (const { name, since, excerpt } of unsupportedBuiltins(await readFile(join(assets, file), "utf8"), minimum)) {
      failed = true;
      console.error(`${file}: ${name} needs Chromium ${since}, above the supported ${minimum}: …${excerpt}…`);
    }
  }
  if (failed) {
    console.error("Shim it in src/lib/webview-compat.ts (and list it in SHIMMED), avoid it, or raise the minimum.");
    console.error("color-mix() fallbacks come from scripts/color-mix-fallback.mjs in vite.config.ts.");
    process.exit(1);
  }
  console.log(`WebView check: ${files.length} scripts use nothing above Chromium ${minimum} without a shim; every color-mix() has a fallback.`);
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) await main();
