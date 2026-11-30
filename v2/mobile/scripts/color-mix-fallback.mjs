// PostCSS plugin: gives every color-mix() declaration a precomputed fallback
// for WebViews without color-mix() (before Chromium 111).
//
// A fallback written before the declaration does not work: these values use
// var(), so old engines accept them at parse time and only reject them at
// computed-value time, when the property falls back to its initial value
// (transparent backgrounds, missing borders). Instead, each rule is followed by
//
//   @supports not (color: color-mix(in srgb, red, red)) { <same selector> { prop: rgba(...) } }
//
// which has the same specificity, comes later, and applies only where
// color-mix() is missing. Modern engines keep the original declaration.
//
// The design tokens are static (src/app.css :root), so the mix is computed
// exactly. The build fails on a color-mix() it cannot compute, or on a rule
// that redefines a token, since a precomputed fallback would then be wrong.

const SUPPORTS = "not (color: color-mix(in srgb, red, red))";

/// `--name: color;` pairs from a stylesheet's :root blocks.
export function readTokens(css) {
  const tokens = {};
  for (const block of css.matchAll(/:root\s*\{([^}]*)\}/g)) {
    for (const [, name, value] of block[1].matchAll(/(--[\w-]+)\s*:\s*([^;]+);/g)) {
      const color = parseColor(value.trim(), {});
      if (color) tokens[name] = color;
    }
  }
  return tokens;
}

/// [r, g, b, a] with r/g/b 0-255 and a 0-1, or null.
function parseColor(text, tokens) {
  const value = text.trim().toLowerCase();
  if (value === "transparent") return [0, 0, 0, 0];
  if (value === "black") return [0, 0, 0, 1];
  if (value === "white") return [255, 255, 255, 1];
  const hex = /^#([0-9a-f]{3,8})$/.exec(value);
  if (hex) {
    let h = hex[1];
    if (h.length === 3 || h.length === 4) h = [...h].map((c) => c + c).join("");
    if (h.length !== 6 && h.length !== 8) return null;
    const n = (i) => parseInt(h.slice(i, i + 2), 16);
    return [n(0), n(2), n(4), h.length === 8 ? n(6) / 255 : 1];
  }
  const rgb = /^rgba?\(([^)]*)\)$/.exec(value);
  if (rgb) {
    const parts = rgb[1].split(/[\s,/]+/).filter(Boolean);
    if (parts.length < 3 || parts.length > 4) return null;
    const channel = (p) => (p.endsWith("%") ? (parseFloat(p) * 255) / 100 : parseFloat(p));
    const alpha = parts[3] === undefined ? 1 : parts[3].endsWith("%") ? parseFloat(parts[3]) / 100 : parseFloat(parts[3]);
    const color = [channel(parts[0]), channel(parts[1]), channel(parts[2]), alpha];
    return color.every(Number.isFinite) ? color : null;
  }
  const variable = /^var\(\s*(--[\w-]+)\s*(?:,(.*))?\)$/.exec(text.trim());
  if (variable) return tokens[variable[1]] ?? (variable[2] ? parseColor(variable[2], tokens) : null);
  if (value.startsWith("color-mix(")) {
    const mixed = mix(text.trim(), tokens);
    return mixed && parseColor(mixed, tokens);
  }
  return null;
}

/// Split on commas outside parentheses.
function splitArgs(text) {
  const args = [];
  let depth = 0;
  let start = 0;
  for (let i = 0; i < text.length; i++) {
    if (text[i] === "(") depth++;
    else if (text[i] === ")") depth--;
    else if (text[i] === "," && depth === 0) {
      args.push(text.slice(start, i).trim());
      start = i + 1;
    }
  }
  args.push(text.slice(start).trim());
  return args;
}

/// End index (exclusive) of the parenthesized group opening at `open`.
function closing(text, open) {
  let depth = 0;
  for (let i = open; i < text.length; i++) {
    if (text[i] === "(") depth++;
    else if (text[i] === ")" && --depth === 0) return i + 1;
  }
  return -1;
}

function colorAndWeight(arg, tokens) {
  const pct = /(?:^|\s)(-?[\d.]+)%(?=\s|$)/.exec(arg);
  const color = parseColor(pct ? (arg.slice(0, pct.index) + arg.slice(pct.index + pct[0].length)).trim() : arg, tokens);
  return color && { color, weight: pct ? parseFloat(pct[1]) / 100 : null };
}

const round = (n, places) => Number(n.toFixed(places));

/// `color-mix(in srgb, …)` as an rgba() string, per CSS Color 5, or null.
export function mix(expression, tokens) {
  const inner = /^color-mix\(([\s\S]*)\)$/i.exec(expression.trim());
  if (!inner) return null;
  const [space, first, second, ...rest] = splitArgs(inner[1]);
  if (!/^in\s+srgb$/i.test(space ?? "") || !first || !second || rest.length) return null;
  const a = colorAndWeight(first, tokens);
  const b = colorAndWeight(second, tokens);
  if (!a || !b) return null;
  let p1 = a.weight;
  let p2 = b.weight;
  if (p1 === null && p2 === null) p1 = p2 = 0.5;
  else if (p1 === null) p1 = 1 - p2;
  else if (p2 === null) p2 = 1 - p1;
  const sum = p1 + p2;
  if (!(sum > 0)) return null;
  const alphaScale = Math.min(sum, 1);
  p1 /= sum;
  p2 /= sum;
  const alpha = a.color[3] * p1 + b.color[3] * p2;
  if (alpha === 0) return "rgba(0, 0, 0, 0)";
  const channel = (i) => Math.round((a.color[i] * a.color[3] * p1 + b.color[i] * b.color[3] * p2) / alpha);
  return `rgba(${channel(0)}, ${channel(1)}, ${channel(2)}, ${round(alpha * alphaScale, 4)})`;
}

/// `value` with every color-mix() replaced, or null if one can't be computed.
export function resolveValue(value, tokens) {
  let out = "";
  let i = 0;
  const pattern = /color-mix\(/gi;
  let match;
  while ((match = pattern.exec(value))) {
    if (match.index < i) continue;
    const end = closing(value, match.index + match[0].length - 1);
    if (end < 0) return null;
    const mixed = mix(value.slice(match.index, end), tokens);
    if (!mixed) return null;
    out += value.slice(i, match.index) + mixed;
    i = end;
    pattern.lastIndex = end;
  }
  return out + value.slice(i);
}

export function colorMixFallback({ tokens }) {
  return {
    postcssPlugin: "atv-color-mix-fallback",
    Once(root, { AtRule }) {
      const fail = (node, message) => {
        throw node.error(`${message} (scripts/color-mix-fallback.mjs gives old WebViews a precomputed color)`);
      };
      root.walkDecls((decl) => {
        if (decl.prop in tokens && decl.parent?.selector !== ":root") {
          fail(decl, `${decl.prop} is redefined outside :root, so color-mix() fallbacks built from it would be wrong`);
        }
      });
      root.walkRules((rule) => {
        if (rule.parent?.type === "atrule" && /keyframes$/i.test(rule.parent.name)) return;
        const fallbacks = [];
        rule.each((node) => {
          if (node.type !== "decl" || !/color-mix\(/i.test(node.value)) return;
          const value = resolveValue(node.value, tokens);
          if (value === null) fail(node, `Can't compute a fallback for "${node.value}"`);
          fallbacks.push(node.clone({ value }));
        });
        if (!fallbacks.length) return;
        const supports = new AtRule({ name: "supports", params: SUPPORTS });
        supports.append(rule.clone({ nodes: [] }).append(fallbacks));
        rule.after(supports);
      });
    },
  };
}
colorMixFallback.postcss = true;
