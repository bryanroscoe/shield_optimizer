import assert from "node:assert/strict";
import { execFile } from "node:child_process";
import { cp, mkdtemp, mkdir, readFile, readdir, rm, symlink, access } from "node:fs/promises";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { promisify } from "node:util";
import { test } from "node:test";

const mobile = fileURLToPath(new URL("../", import.meta.url));
const desktop = dirname(mobile.replace(/\/$/, ""));
const execute = promisify(execFile);
async function bundleText(path) {
  const files = await readdir(join(path, "assets"));
  return (await Promise.all(files.filter(f => f.endsWith(".js")).map(f => readFile(join(path, "assets", f), "utf8")))).join("\n");
}

test("mobile type check, production and demo builds need no desktop generated files or dependencies", { timeout: 120000 }, async (t) => {
  const root = await mkdtemp(join(tmpdir(), "atvopt-mobile-build-"));
  t.after(() => rm(root, { recursive: true, force: true }));
  const isolatedDesktop = join(root, "v2");
  const isolatedMobile = join(isolatedDesktop, "mobile");
  await mkdir(join(isolatedMobile, "src-tauri"), { recursive: true });
  for (const name of ["src", "scripts", "index.html", "package.json", "tsconfig.json", "vite.config.ts", "svelte.config.js"]) {
    await cp(join(mobile, name), join(isolatedMobile, name), { recursive: true });
  }
  await cp(join(mobile, "src-tauri", "tauri.conf.json"), join(isolatedMobile, "src-tauri", "tauri.conf.json"));
  await cp(join(desktop, "shared"), join(isolatedDesktop, "shared"), { recursive: true });
  await cp(join(desktop, "catalogs/cleanyourtv"), join(isolatedDesktop, "catalogs/cleanyourtv"), { recursive: true });
  await cp(join(desktop, "catalogs/connection-setup"), join(isolatedDesktop, "catalogs/connection-setup"), { recursive: true });
  await mkdir(join(isolatedDesktop, "src"), { recursive: true });
  await cp(join(desktop, "src/lib"), join(isolatedDesktop, "src/lib"), { recursive: true });
  // The demo layer reads the protected and caution tables from the Rust source.
  await mkdir(join(isolatedDesktop, "crates/core/src/engine"), { recursive: true });
  await cp(join(desktop, "crates/core/src/engine/safety.rs"), join(isolatedDesktop, "crates/core/src/engine/safety.rs"));
  // More › Unreviewed system apps names packages from the same file the backend does.
  await mkdir(join(isolatedDesktop, "crates/core/data/app-lists"), { recursive: true });
  await cp(join(desktop, "crates/core/data/app-lists/known-names.json"), join(isolatedDesktop, "crates/core/data/app-lists/known-names.json"));
  for (const name of ["package.json", "tsconfig.json", "svelte.config.js"]) await cp(join(desktop, name), join(isolatedDesktop, name));
  await symlink(join(mobile, "node_modules"), join(isolatedMobile, "node_modules"), process.platform === "win32" ? "junction" : "dir");
  const env = { ...process.env };
  delete env.VITE_DEMO;
  const vite = join(mobile, "node_modules/vite/bin/vite.js");
  const check = await execute(process.execPath, [join(mobile, "node_modules/svelte-check/bin/svelte-check"), "--tsconfig", "./tsconfig.json", "--output", "human"], { cwd: isolatedMobile, env, maxBuffer: 4 * 1024 * 1024 });
  assert.match(check.stdout, /0 errors and 0 warnings/);
  await execute(process.execPath, [vite, "build"], { cwd: isolatedMobile, env, maxBuffer: 4 * 1024 * 1024 });
  const production = await bundleText(join(isolatedMobile, "build"));
  assert.ok(!production.includes("Unlock every Pro tool."), "production must exclude the demo entitlement fixture");
  assert.ok(!production.includes("Fast control channel ready."), "production must exclude the simulated transport reply");
  assert.ok(!production.includes("const NEVER_DISABLE"), "production must exclude the Rust source the demo reads");
  assert.ok(production.includes("com.realtek.leanbacklauncher.partnercustomizer"), "source package information ships offline");
  assert.ok(production.includes("Copyright (c) 2026 Gathin"), "the source copyright ships in the app");
  assert.ok(production.includes("Permission is hereby granted"), "the full MIT notice ships with the source information");
  assert.ok(production.includes("Voice enrollment for the"), "known package names ship offline");
  await execute(process.execPath, [vite, "build", "--outDir", "demo-build"], { cwd: isolatedMobile, env: { ...env, VITE_DEMO: "1" }, maxBuffer: 4 * 1024 * 1024 });
  const demo = await bundleText(join(isolatedMobile, "demo-build"));
  assert.ok(demo.includes("Unlock every Pro tool."), "explicit demo builds must retain their fixture");
  assert.ok(demo.includes("Fast control channel ready."));
  assert.ok(demo.includes("const NEVER_DISABLE"), "demo builds read the real safety tables");
  await assert.rejects(access(join(isolatedDesktop, ".svelte-kit")), "no desktop sync dependency");
  await assert.rejects(access(join(isolatedDesktop, "node_modules")), "no desktop dependency installation");
});
