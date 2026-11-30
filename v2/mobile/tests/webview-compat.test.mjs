import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { after, before, test } from "node:test";
import { chromium } from "playwright";
import { startViteServer } from "./helpers/vite-harness.mjs";
import postcss from "postcss";
import { colorMixWithoutFallback, minimumChromium, unsupportedBuiltins } from "../scripts/check-webview-compat.mjs";
import { colorMixFallback, mix, readTokens } from "../scripts/color-mix-fallback.mjs";

// Phones on Android 11 with the WebView they shipped with (83) crashed at
// startup on Svelte's `.replaceAll`, and WebView 85-91 threw on `.at` in every
// sheet. These cover the floor, the shims and the message below the floor.

const PLAY_WEBVIEW = "https://play.google.com/store/apps/details?id=com.google.android.webview";
const webviewUa = (android, chrome) =>
  `Mozilla/5.0 (Linux; Android ${android}; Pixel) AppleWebKit/537.36 (KHTML, like Gecko) ` +
  `Version/4.0 Chrome/${chrome}.0.4103.106 Mobile Safari/537.36; wv`;

let server;
let browser;
let origin;
let minimum;

before(async () => {
  ({ server, origin } = await startViteServer());
  browser = await chromium.launch({ headless: true });
  minimum = await minimumChromium();
});

after(async () => {
  await browser?.close();
  await server?.close();
});

async function openApp(t, { userAgent, removeBuiltins = false } = {}) {
  const page = await browser.newPage({ viewport: { width: 384, height: 812 }, ...(userAgent ? { userAgent } : {}) });
  t.after(() => page.close());
  const errors = [];
  page.on("pageerror", (e) => errors.push(String(e)));
  await page.addInitScript((removeBuiltins) => {
    localStorage.clear();
    window.calls = [];
    window.__TAURI_INTERNALS__ = {
      invoke: async (command, args) => {
        window.calls.push({ command, args });
        switch (command) {
          case "telemetry_settings": return { enabled: true, available: true, notice_seen: true };
          case "list_devices": return [];
          case "telemetry_action":
          case "telemetry_error":
          case "plugin:opener|open_url":
            return null;
          default: return null;
        }
      },
    };
    if (removeBuiltins) {
      delete Array.prototype.at;
      delete String.prototype.at;
      delete Object.getPrototypeOf(Int8Array.prototype).at;
      delete Object.getPrototypeOf(crypto).randomUUID;
    }
  }, removeBuiltins);
  await page.goto(origin);
  return { page, errors };
}

const calls = (page, command) =>
  page.evaluate((command) => window.calls.filter((c) => c.command === command).map((c) => c.args), command);

test("a WebView below the minimum gets the update message, a report, and no app", async (t) => {
  const { page, errors } = await openApp(t, { userAgent: webviewUa(11, 83) });
  const alert = page.getByRole("alert");
  await alert.getByRole("heading", { name: "Update Android System WebView" }).waitFor();
  const text = await alert.innerText();
  assert.match(text, new RegExp(`WebView ${minimum} or newer`));
  assert.match(text, /This phone has version 83\./);
  assert.doesNotMatch(text, /Google Chrome/, "Android 10+ phones update the WebView alone");
  await page.waitForFunction(() => window.calls.some((c) => c.command === "telemetry_error"));
  assert.deepEqual(await calls(page, "telemetry_error"), [
    { errorCode: "unsupported_webview", message: `WebView 83 is older than the minimum ${minimum}`, action: "other", serial: null },
  ]);
  assert.equal(await page.locator("#app > *").count(), 1, "the app must not mount over the message");
  assert.equal(await calls(page, "telemetry_settings").then((c) => c.length), 0, "the app did not start");

  await alert.getByRole("button", { name: "Open in Google Play" }).click();
  await page.waitForFunction(() => window.calls.some((c) => c.command === "plugin:opener|open_url"));
  assert.deepEqual(await calls(page, "plugin:opener|open_url"), [{ url: PLAY_WEBVIEW }]);
  assert.deepEqual(errors, []);
});

test("on Android 9 and older the message also names Google Chrome, which supplies the WebView there", async (t) => {
  const { page } = await openApp(t, { userAgent: webviewUa(9, 70) });
  await page.getByRole("alert").getByText("update Google Chrome too").waitFor();
});

test("the oldest supported WebView, without the newer builtins, runs the app and still reports errors", async (t) => {
  const { page, errors } = await openApp(t, { userAgent: webviewUa(11, minimum), removeBuiltins: true });
  await page.getByText("Find your TV").waitFor();
  assert.equal(await page.getByRole("alert").filter({ hasText: "Update Android System WebView" }).count(), 0);
  const shims = await page.evaluate(() => ({
    old: window.__atvOldWebView ?? null,
    array: [1, 2, 3].at(-1),
    missing: [1].at(5),
    string: "abc".at(-2),
    typed: new Uint8Array([4, 5]).at(-1),
    uuid: crypto.randomUUID(),
  }));
  assert.equal(shims.old, null);
  assert.equal(shims.array, 3);
  assert.equal(shims.missing, undefined);
  assert.equal(shims.string, "b");
  assert.equal(shims.typed, 5);
  assert.match(shims.uuid, /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/);

  await page.evaluate(() =>
    window.dispatchEvent(new ErrorEvent("error", { message: "boom", filename: "http://tauri.localhost/assets/index.js", lineno: 2 })),
  );
  await page.waitForFunction(() => window.calls.some((c) => c.command === "telemetry_error"));
  const [report] = await calls(page, "telemetry_error");
  assert.equal(report.errorCode, "uncaught_error");
  assert.equal(report.message, "boom (index.js:2)");
  assert.deepEqual(errors, []);
});

test("a current WebView gets the app with its own builtins", async (t) => {
  const { page } = await openApp(t);
  await page.getByText("Find your TV").waitFor();
  assert.equal(await page.evaluate(() => window.__atvOldWebView ?? null), null);
  assert.equal(await page.evaluate(() => Array.prototype.at.toString().includes("[native code]")), true);
});

test("the bundle check flags builtins above the minimum unless they are shimmed", () => {
  const startupCrash = 'return t.innerHTML=Qf(a.replaceAll("<!>","<!---->")),t.content';
  assert.deepEqual(unsupportedBuiltins(startupCrash, 83).map((f) => f.name), ["String.prototype.replaceAll"]);
  assert.deepEqual(unsupportedBuiltins(startupCrash, 88), []);
  assert.deepEqual(unsupportedBuiltins("const a=os.at(-1),b=crypto.randomUUID()", 88), [], "shimmed");
  assert.deepEqual(
    unsupportedBuiltins("x.findLast(f);structuredClone(v);Object.groupBy(l,k)", 88).map((f) => f.name),
    ["Array.prototype.findLast", "structuredClone", "Object.groupBy/Map.groupBy"],
  );
});

test("the bundle check covers regex flags, Array.with, Intl and showPicker", () => {
  const code = [
    'const r=new RegExp("a(?<x>b)","d")',
    'const s=new RegExp("[\\p{L}--[a-z]]","v")',
    "l.with(0,1)",
    'Intl.supportedValuesOf("currency")',
    "f.formatRange(1,2)",
    "i.showPicker()",
  ].join(";");
  assert.deepEqual(unsupportedBuiltins(code, 88).map((f) => f.name).sort(), [
    "Array.prototype.with",
    "HTMLInputElement.prototype.showPicker",
    "Intl.NumberFormat.prototype.formatRange",
    "Intl.supportedValuesOf",
    "RegExp d flag",
    "RegExp v flag",
  ]);
  assert.deepEqual(unsupportedBuiltins('new RegExp(`(^|[^A-Za-z0-9])${b}`,"gi");x.get(k,"g")', 88), [], "ordinary flags");
});

const TOKENS = readTokens(await readFile(new URL("../src/app.css", import.meta.url), "utf8"));
const fallbackCss = async (css) =>
  (await postcss([colorMixFallback({ tokens: TOKENS })]).process(css, { from: undefined })).css;

test("color-mix() fallbacks match what a current engine computes", async (t) => {
  const page = await browser.newPage();
  t.after(() => page.close());
  const cases = [
    "color-mix(in srgb, var(--accent) 12%, transparent)",
    "color-mix(in srgb, var(--danger) 30%, var(--surface))",
    "color-mix(in srgb, var(--teal), var(--canvas))",
    "color-mix(in srgb, var(--amber) 40%, var(--line) 30%)",
    "color-mix(in srgb, transparent 80%, var(--text))",
  ];
  for (const expression of cases) {
    const expected = await page.evaluate(
      ([expression, tokens]) => {
        const el = document.createElement("div");
        for (const [name, [r, g, b, a]] of Object.entries(tokens)) el.style.setProperty(name, `rgba(${r}, ${g}, ${b}, ${a})`);
        el.style.color = expression;
        document.body.append(el);
        const value = getComputedStyle(el).color;
        const m = /color\(srgb ([\d.e-]+) ([\d.e-]+) ([\d.e-]+)(?: \/ ([\d.e-]+))?\)|rgba?\((\d+), (\d+), (\d+)(?:, ([\d.]+))?\)/.exec(value);
        return m[1] !== undefined
          ? [m[1] * 255, m[2] * 255, m[3] * 255, m[4] === undefined ? 1 : Number(m[4])]
          : [Number(m[5]), Number(m[6]), Number(m[7]), m[8] === undefined ? 1 : Number(m[8])];
      },
      [expression, TOKENS],
    );
    const [, r, g, b, a] = /rgba\((\d+), (\d+), (\d+), ([\d.]+)\)/.exec(mix(expression, TOKENS)).map(Number);
    for (const [i, got] of [r, g, b].entries()) assert.ok(Math.abs(got - expected[i]) <= 1, `${expression}: channel ${i} ${got} vs ${expected[i]}`);
    assert.ok(Math.abs(a - expected[3]) < 0.002, `${expression}: alpha ${a} vs ${expected[3]}`);
  }
});

test("each color-mix() rule is followed by a same-selector fallback that only engines without it apply", async () => {
  const css = await fallbackCss(
    ".toast.success.svelte-x{color:var(--text);background:color-mix(in srgb, var(--teal) 14%, var(--surface));" +
      "border:1px solid color-mix(in srgb, var(--teal) 30%, transparent)}" +
      "@media (min-width: 600px){.error{box-shadow:0 0 0 1px color-mix(in srgb, var(--danger) 20%, transparent) !important}}",
  );
  assert.match(
    css,
    /\.toast\.success\.svelte-x\{[^}]*\}@supports not \(color: color-mix\(in srgb, red, red\)\) ?\{\s*\.toast\.success\.svelte-x\{background:rgba\(26, 51, 49, 1\);border:1px solid rgba\(53, 214, 165, 0\.3\)\}\s*\}/,
  );
  assert.match(css, /@media \(min-width: 600px\)\{\.error\{[^}]*\}@supports not [^{]*\{\s*\.error\{box-shadow:0 0 0 1px rgba\(251, 107, 95, 0\.2\) !important\}/);
  assert.equal(colorMixWithoutFallback(css), 0);
  assert.equal(colorMixWithoutFallback(".a{background:color-mix(in srgb, var(--teal) 14%, transparent)}"), 1);
});

test("a color-mix() the build can't precompute, or a redefined token, fails the build", async () => {
  await assert.rejects(fallbackCss(".a{background:color-mix(in srgb, var(--local-tone) 14%, transparent)}"), /Can't compute a fallback/);
  await assert.rejects(fallbackCss(".a{--accent:red}"), /--accent is redefined outside :root/);
});

test("every production build runs the bundle check", async () => {
  const pkg = JSON.parse(await readFile(new URL("../package.json", import.meta.url), "utf8"));
  assert.match(pkg.scripts.build, /^vite build && node scripts\/check-webview-compat\.mjs$/);
});
