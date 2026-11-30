// Builtins newer than the oldest supported WebView (webview-support.json),
// added only where missing. `npm run build` fails if the bundle starts using
// another builtin above that version without a shim here
// (scripts/check-webview-compat.mjs).

function define(target: object, name: string, value: unknown): void {
  if (name in target) return;
  Object.defineProperty(target, name, { value, writable: true, configurable: true, enumerable: false });
}

// Array/String/TypedArray.prototype.at: Chrome 92.
function at(this: ArrayLike<unknown>, index: number): unknown {
  const length = this.length >>> 0;
  let i = Math.trunc(Number(index)) || 0;
  if (i < 0) i += length;
  return i < 0 || i >= length ? undefined : this[i];
}
define(Array.prototype, "at", at);
define(String.prototype, "at", function (this: string, index: number) {
  return at.call(String(this), index);
});
define(Object.getPrototypeOf(Int8Array.prototype) as object, "at", at);

// crypto.randomUUID: Chrome 92.
if (typeof crypto !== "undefined" && typeof crypto.getRandomValues === "function") {
  define(crypto, "randomUUID", function randomUUID(): string {
    const bytes = crypto.getRandomValues(new Uint8Array(16));
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    const hex = Array.from(bytes, (b) => b.toString(16).padStart(2, "0")).join("");
    return `${hex.slice(0, 8)}-${hex.slice(8, 12)}-${hex.slice(12, 16)}-${hex.slice(16, 20)}-${hex.slice(20)}`;
  });
}

export {};
