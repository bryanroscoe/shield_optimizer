// The shared error vocabulary, the support-tier copy and the frontend half of
// the anonymous reports (v2/shared/{errors,support,telemetry}.ts). Pure
// modules, so they run here without a browser: each is type-stripped into a
// temp dir with its relative imports pointed at the stripped siblings.
import assert from "node:assert/strict";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { stripTypeScriptTypes } from "node:module";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const v2Root = dirname(dirname(fileURLToPath(import.meta.url)));
const out = mkdtempSync(join(tmpdir(), "atvopt-shared-"));
try {
  for (const name of ["support", "errors", "telemetry"]) {
    const source = readFileSync(join(v2Root, "shared", `${name}.ts`), "utf8");
    const js = stripTypeScriptTypes(source, { mode: "strip" }).replace(
      /from "\.\/(\w+)"/g,
      'from "./$1.mjs"',
    );
    writeFileSync(join(out, `${name}.mjs`), js);
  }
  {
    const themeSource = readFileSync(join(v2Root, "src", "lib", "theme.ts"), "utf8");
    writeFileSync(join(out, "theme.mjs"), stripTypeScriptTypes(themeSource, { mode: "strip" }));
  }
  const load = (name) => import(pathToFileURL(join(out, `${name}.mjs`)).href);
  const support = await load("support");
  const errors = await load("errors");
  const telemetry = await load("telemetry");
  const theme = await load("theme");

  // ── support copy ──────────────────────────────────────────────────────────
  {
    const { parseSupport, supportLine, errorTierHint, destructiveWarning, TIER_LABEL } = support;
    // Missing, malformed or unknown-tier input claims nothing.
    for (const raw of [undefined, null, {}, { tier: "great" }, "beta", { tier: "unknown", note: "x" }]) {
      assert.deepEqual(parseSupport(raw), { tier: "unknown", note: null }, JSON.stringify(raw));
    }
    const unknownLine = supportLine(parseSupport(null));
    assert.equal(unknownLine, "We haven't verified this TV model yet.");
    assert.doesNotMatch(unknownLine, /\bsupported\b|works?\b/i, "unknown never claims support");
    assert.doesNotMatch(TIER_LABEL.unknown, /supported/i);

    const fire = parseSupport({ tier: "not_supported", note: "Fire OS blocks the changes this app makes." });
    assert.equal(supportLine(fire), "This TV isn't supported: Fire OS blocks the changes this app makes.");
    assert.match(destructiveWarning(fire), /^This TV isn't supported: Fire OS blocks/);
    assert.match(errorTierHint(fire), /isn't supported \(Fire OS blocks the changes this app makes\)/);

    const beta = parseSupport({ tier: "beta", note: "TCL Google TV has had limited testing so far." });
    assert.match(supportLine(beta), /^Beta: this TV may not work fully\./);
    assert.match(supportLine(beta), /Reports from it help/);
    assert.equal(destructiveWarning(beta), null, "only not_supported warns before changes");

    const shield = parseSupport({ tier: "fully_supported", note: "NVIDIA SHIELD is the device this app is built and tested on." });
    assert.equal(errorTierHint(shield), null, "a supported TV isn't blamed for a failure");
    assert.equal(destructiveWarning(shield), null);
  }

  // ── error vocabulary ──────────────────────────────────────────────────────
  {
    const { classifyError, presentError, errorDetails } = errors;
    const cases = [
      ["Connection to the TV was lost: broken pipe", "connection_lost"],
      ["device 192.168.1.4:5555 is in state 'unauthorized', not 'device'", "device_unauthorized"],
      ["error: device offline", "device_offline"],
      ["failed to connect to '192.168.1.88:37123': Connection refused", "connection_refused"],
      ["adb command timed out after 30s", "timeout"],
      ["The TV didn't finish trimming RAM within 35 seconds.", "timeout"],
      ["Couldn't confirm cache clearing within 20 seconds.", "timeout"],
      ["The update scan took too long. Try again.", "timeout"],
      ["Couldn't confirm all changes within 60 seconds. Check the apps before trying again.", "timeout"],
      ["The TV didn't approve debugging in time. Try again, then choose Allow on the TV within 30 seconds (and select Always allow when offered).", "unknown"],
      ["error: no route to host", "unreachable"],
      ["Failed: wrong password or connection was dropped", "wrong_pin"],
      ["Refusing to disable com.android.systemui: core system UI", "protected_package"],
      ["java.lang.SecurityException: Permission Denial: shell cannot change", "permission_denied"],
      ["Failure [not installed for 0]", "package_not_found"],
      ["Failure [DELETE_FAILED_INTERNAL_ERROR]", "pm_failure"],
      ["LOCKED:curated_debloat", "locked"],
      ["could not locate an adb binary. Tried PATH", "adb_missing"],
      ["something nobody has seen", "unknown"],
      // Shapes seen in reports from real TVs.
      ["device profile: adb process failed (exit code Some(1)): error: closed", "connection_lost"],
      ["health_report: adb process failed (exit code Some(1)): error: closed", "connection_lost"],
      ["The TV closed the connection before sending the health report (exit code Some(255)). Retry the report.", "connection_lost"],
      ["* daemon not running; starting now at tcp:5037\n* daemon started successfully\nerror: closed", "connection_lost"],
      ["adb process failed (exit code Some(1)): error: device still authorizing", "device_unauthorized"],
      ["Command failed: exit status 1: Warning! com.tcl.x is a core application in the system, it can not be uninstalled!", "permission_denied"],
      ["Command failed: exit status 1: Warning! This command is illegal!", "permission_denied"],
      ["Command failed: exit status 224: cmd: Failure calling service package: Broken pipe (32)", "pm_failure"],
      ["Command failed: exit status 255: java.lang.SecurityException: Shell cannot change component state for null to 1", "permission_denied"],
      ["This firmware explicitly rejected changing protected package com.amazon.tv.launcher.", "protected_package"],
      ["Couldn't apply: com.a.b (protected: core system UI)", "protected_package"],
    ];
    for (const [raw, code] of cases) assert.equal(classifyError(raw), code, raw);
    // A device dump in an error is not a refusal, whatever words it contains;
    // nor do its later lines decide the code.
    const dump = [
      "health report: adb process failed (exit code Some(255)): DISPLAY MANAGER (dumpsys display)",
      "  mOnlyCode=false",
      "  mSafeMode=false",
      "  mPendingTraversal=false",
      "  mGlobalDisplayState=ON",
      "  DisplayDeviceInfo{FLAG_SECURE, FLAG_SUPPORTS_PROTECTED_BUFFERS}",
      "  mDisplayGroups offline=0 timeout=10",
    ].join("\n");
    assert.equal(classifyError(dump), "unknown");
    assert.equal(classifyError(new Error("adb command timed out after 5s")), "timeout");

    const fire = { tier: "not_supported", note: "Fire OS blocks the changes this app makes." };
    const p = presentError("Failure [DELETE_FAILED_INTERNAL_ERROR]", fire);
    assert.equal(p.code, "pm_failure");
    assert.equal(p.raw, "Failure [DELETE_FAILED_INTERNAL_ERROR]");
    assert.match(p.tierHint, /isn't supported/);
    // A failure the TV can't explain gets no tier hint.
    assert.equal(presentError("LOCKED:x", fire).tierHint, null);
    assert.equal(presentError("adb command timed out after 30s", null).tierHint, null);
    // An error none of the known shapes match keeps the backend's own sentence.
    const typo = "not an IP address or mDNS service name: 192.0.2.999. Enter the IP and port";
    assert.equal(presentError(typo).code, "unknown");
    assert.equal(presentError(typo).message, typo);
    assert.equal(presentError("").message, "Something went wrong.");

    const serverFailure = presentError("Log upload failed: the server responded with 404 Not Found.", fire);
    assert.equal(serverFailure.code, "upload_failed");
    assert.equal(serverFailure.tierHint, null);
    assert.doesNotMatch(serverFailure.message, /internet connection/i);
    assert.match(serverFailure.message, /Local logs are still available/);
    assert.match(errorDetails(serverFailure), /404 Not Found/);

    const text = errorDetails(p, { action: "Disable Netflix", tier: "Not supported", app: "ATV Optimizer (desktop)" });
    assert.match(text, /^Error: pm_failure$/m);
    assert.match(text, /^Action: Disable Netflix$/m);
    assert.match(text, /^Details: Failure \[DELETE_FAILED_INTERNAL_ERROR\]$/m);
  }

  // ── telemetry observer ────────────────────────────────────────────────────
  {
    const { observeCall, resolvedOutcome, recordAction, installGlobalErrorReporting } = telemetry;
    const sent = [];
    const send = async (command, args) => {
      sent.push({ command, args });
    };
    const flush = () => new Promise((r) => setTimeout(r, 0));

    // A resolved `{ ok: false }` is a failure, classified from its message.
    observeCall(send, "disable_package", { serial: "s1", package: "com.example.app" }, { ok: false, message: "Failure [DELETE_FAILED_INTERNAL_ERROR]" });
    // A rejection is a failure too.
    observeCall(send, "connect_device", { address: "10.0.0.2" }, undefined, "failed to connect to 10.0.0.2:5555: Connection refused");
    // A success carries no code or message.
    observeCall(send, "enable_package", { serial: "s1", package: "com.example.app" }, { ok: true, message: "enabled com.example.app" });
    await flush();
    assert.deepEqual(sent.map((s) => s.command), ["telemetry_action", "telemetry_action", "telemetry_action"]);
    assert.deepEqual(sent[0].args, {
      action: "disable",
      serial: "s1",
      ok: false,
      errorCode: "pm_failure",
      message: "Failure [DELETE_FAILED_INTERNAL_ERROR]",
    });
    assert.equal(sent[1].args.action, "connect");
    assert.equal(sent[1].args.errorCode, "connection_refused");
    assert.equal(sent[1].args.serial, null);
    assert.deepEqual(sent[2].args, { action: "enable", serial: "s1", ok: true, errorCode: null, message: null });
    sent.length = 0;

    // Telemetry commands are never observed (no loops); quiet polls and
    // successful untracked calls send nothing; locked is an expected state.
    observeCall(send, "telemetry_action", {}, undefined, "boom");
    observeCall(send, "set_telemetry_enabled", { enabled: false }, undefined, "boom");
    observeCall(send, "resource_sample", { serial: "s1" }, undefined, "error: device offline");
    observeCall(send, "list_devices", {}, []);
    observeCall(send, "disable_package", { serial: "s1" }, undefined, "LOCKED:curated_debloat");
    await flush();
    assert.equal(sent.length, 0, JSON.stringify(sent));

    // An untracked command that fails is an error report naming the command.
    observeCall(send, "list_launchers", { serial: "s1" }, undefined, "adb command timed out after 30s");
    await flush();
    assert.deepEqual(sent[0], {
      command: "telemetry_error",
      args: { errorCode: "timeout", message: "list_launchers: adb command timed out after 30s", action: "other", serial: "s1" },
    });
    sent.length = 0;

    // Snapshot apply reports counts, never the names of apps or settings.
    const outcome = resolvedOutcome("apply_snapshot", {
      packages_disabled: ["com.a.b"],
      packages_failed: ["com.secret.app", "com.other.app"],
      settings_failed: ["global/private_key"],
      summary: "x",
    });
    assert.deepEqual(outcome, { ok: false, code: "partial_failure", message: "3 item(s) failed to apply" });
    observeCall(send, "apply_snapshot", { serial: "s1" }, { packages_failed: ["com.secret.app"], settings_failed: [] });
    await flush();
    assert.doesNotMatch(JSON.stringify(sent), /com\.secret/);
    assert.equal(resolvedOutcome("apply_snapshot", { packages_failed: [], settings_failed: [] }).ok, true);
    sent.length = 0;

    // A launcher switch that stops to ask before disabling the stock launcher
    // is a question, not a failure; the confirmed retry reports the outcome.
    const ask = {
      ok: false,
      strategy: null,
      current_launcher: "com.google.android.tvlauncher",
      last_error: "Switching to com.spocky.projengmenu means disabling the stock launcher",
      stock_takeover_available: true,
      diagnostics: [],
    };
    assert.equal(resolvedOutcome("set_default_launcher", ask), null);
    observeCall(send, "set_default_launcher", { serial: "s1", package: "com.spocky.projengmenu" }, ask);
    await flush();
    assert.equal(sent.length, 0, JSON.stringify(sent));
    // A real launcher failure reads its reason from `last_error` and always
    // carries a code.
    const stuck = {
      ...ask,
      stock_takeover_available: false,
      last_error: "The device accepted the launcher change but still reports com.google.android.tvlauncher as the active Home app.",
    };
    observeCall(send, "set_default_launcher", { serial: "s1" }, stuck);
    observeCall(send, "disable_stock_launcher", { serial: "s1" }, { ...stuck, last_error: null });
    observeCall(send, "set_home_any", { serial: "s1" }, {
      ok: false,
      message: "Android didn't accept com.x as Home; it doesn't declare a Home screen",
    });
    observeCall(send, "set_default_launcher", { serial: "s1" }, { ...stuck, last_error: "Couldn't enable com.x: Connection to the TV was lost" });
    // Disabling a launcher isn't a Home switch, so its unknown stays unknown.
    observeCall(send, "disable_launcher", { serial: "s1" }, { ok: false, message: "something new" });
    await flush();
    assert.deepEqual(
      sent.map((s) => [s.args.action, s.args.errorCode, s.args.message]),
      [
        ["launcher", "launcher_not_switched", stuck.last_error],
        ["launcher", "launcher_not_switched", null],
        ["launcher", "launcher_not_switched", "Android didn't accept com.x as Home; it doesn't declare a Home screen"],
        ["launcher", "connection_lost", "Couldn't enable com.x: Connection to the TV was lost"],
        ["launcher", "unknown", "something new"],
      ],
    );
    sent.length = 0;

    // A broken backend never surfaces to the caller.
    assert.doesNotThrow(() => observeCall(() => { throw new Error("no backend"); }, "disable_package", {}, { ok: false }));
    assert.doesNotThrow(() => observeCall(async () => { throw new Error("rejected"); }, "disable_package", {}, { ok: false }));
    await flush();

    recordAction(send, "optimize", "s1", { ok: false, code: "partial_failure", message: "2 of 9 changes failed" });
    await flush();
    assert.equal(sent[0].args.action, "optimize");
    assert.equal(sent[0].args.errorCode, "partial_failure");
    sent.length = 0;

    // Global handlers forward uncaught errors and rejections, and detach.
    const target = new EventTarget();
    const dispose = installGlobalErrorReporting(send, target);
    const err = new Event("error");
    Object.assign(err, { error: new Error("render blew up"), message: "render blew up", filename: "http://x/app/immutable/chunk.js", lineno: 12 });
    target.dispatchEvent(err);
    const rej = new Event("unhandledrejection");
    Object.assign(rej, { reason: "nope" });
    target.dispatchEvent(rej);
    await flush();
    assert.deepEqual(sent.map((s) => s.args.errorCode), ["uncaught_error", "unhandled_rejection"]);
    assert.equal(sent[0].args.message, "render blew up (chunk.js:12)");
    dispose();
    target.dispatchEvent(rej);
    await flush();
    assert.equal(sent.length, 2, "disposed handlers send nothing");
    sent.length = 0;

    // Send logs reports its own failures; it is never reported on top.
    observeCall(send, "upload_diagnostics", {}, undefined, "Log upload failed: the request timed out.");
    await flush();
    assert.equal(sent.length, 0, JSON.stringify(sent));
  }

  // ── support id, Send logs errors and the notices ─────────────────────────
  {
    const { formatSupportId, NOTICE_TEXT, MOBILE_NOTICE_TEXT } = telemetry;
    assert.equal(formatSupportId("7d0b0b9e-1f43-4e43-9b47-3a5d6f0f9c11"), "7D0B-0B9E");
    for (const missing of [null, undefined, "", "7d0b"]) assert.equal(formatSupportId(missing), "");

    const { classifyError, presentError } = errors;
    for (const [raw, code] of [
      ["Log upload isn't available in this build.", "upload_unavailable"],
      ["Log upload limit reached for today. Try again tomorrow, or attach the bug report instead.", "upload_limited"],
      ["Log upload failed: the request timed out.", "upload_failed"],
      ["Log upload failed: couldn't reach the server. Check your internet connection.", "upload_failed"],
      ["Log upload failed: the server responded with 503 Service Unavailable.", "upload_failed"],
    ]) {
      assert.equal(classifyError(raw), code, raw);
      const p = presentError(raw, { tier: "not_supported", note: "Fire OS blocks the changes this app makes." });
      assert.equal(p.tierHint, null, "the TV's tier has nothing to do with sending logs");
      assert.doesNotMatch(p.message, /^Something went wrong/);
    }

    // Both notices say what they collect and end with the opt-out the
    // desktop layout trims.
    for (const text of [NOTICE_TEXT, MOBILE_NOTICE_TEXT]) {
      assert.match(text, /^ATV Optimizer sends anonymous reports/);
      assert.match(text, /connection counts and timings/);
      assert.match(text, /You can turn this off at any time\.$/);
    }
    assert.match(NOTICE_TEXT, /No serial numbers, IP addresses, TV names or app lists\./);
    assert.match(NOTICE_TEXT, /excerpt of the app's connection log/);
    assert.match(NOTICE_TEXT, /Support ID/);
    // The phone app sends no logs, and its notice says so.
    assert.doesNotMatch(MOBILE_NOTICE_TEXT, /log excerpt|excerpt of/);
    assert.match(MOBILE_NOTICE_TEXT, /No serial numbers, IP addresses, TV names, logs or app lists\./);

    // Regression checks (#481, unpaired wireless ADB, REMOTE2_*, and missing-package pm path).
    const fire = { tier: "not_supported", note: "Fire OS blocks the changes this app makes." };
    for (const [raw, code] of [
      [
        "Home moved away from com.spocky.projengmenu after the setup helper was disabled. Re-enabling failed: Not connected to a device",
        "launcher_not_switched",
      ],
      [
        "Home moved away from com.spocky.projengmenu after the stock launcher was disabled. Re-enabling failed: device offline",
        "launcher_not_switched",
      ],
      [
        "This TV hasn't paired with this app's wireless debugging identity. On the TV, open Wireless debugging › Pair device with pairing code.",
        "pairing_required",
      ],
      ["REMOTE2_UNREACHABLE: TV didn't answer", "unreachable"],
      ["REMOTE2_UNREACHABLE: offline", "unreachable"],
      ["REMOTE2_UNSUPPORTED_TV: not supported", "unsupported"],
      ["REMOTE2_TIMEOUT: timed out", "timeout"],
      ["REMOTE2_BAD_CODE: invalid", "wrong_pin"],
      ["REMOTE2_CODE_REJECTED: denied", "wrong_pin"],
      ["REMOTE2_NOT_PAIRED: pair first", "pairing_required"],
      ["package com.example.gone not found (pm path returned no APK)", "package_not_found"],
    ]) {
      assert.equal(classifyError(raw), code, raw);
    }
    const unpaired = presentError(
      "This TV hasn't paired with this app's wireless debugging identity.",
      fire,
    );
    assert.equal(unpaired.code, "pairing_required");
    assert.equal(unpaired.tierHint, null, "unpaired wireless ADB should not blame the TV tier");
  }

  // ── watchOsTheme legacy WebView fallback ──────────────────────────────────
  {
    const { watchOsTheme } = theme;
    const prev = {
      hasWindow: Object.hasOwn(globalThis, "window"),
      window: globalThis.window,
      hasDocument: Object.hasOwn(globalThis, "document"),
      document: globalThis.document,
      hasStorage: Object.hasOwn(globalThis, "localStorage"),
      localStorage: globalThis.localStorage,
    };
    const restoreGlobals = () => {
      if (prev.hasWindow) globalThis.window = prev.window;
      else delete globalThis.window;
      if (prev.hasDocument) globalThis.document = prev.document;
      else delete globalThis.document;
      if (prev.hasStorage) globalThis.localStorage = prev.localStorage;
      else delete globalThis.localStorage;
    };
    try {
      let attrs = {};
      let isLight = false;
      let legacyListener = null;
      globalThis.localStorage = { getItem: () => null, setItem: () => {} };
      globalThis.document = {
        documentElement: {
          setAttribute: (k, v) => {
            attrs[k] = v;
          },
        },
      };
      // Legacy MediaQueryList without addEventListener, only addListener.
      globalThis.window = {
        matchMedia: () => ({
          get matches() {
            return isLight;
          },
          addListener: (fn) => {
            legacyListener = fn;
          },
        }),
      };
      assert.doesNotThrow(() => watchOsTheme());
      assert.equal(typeof legacyListener, "function");
      isLight = true;
      legacyListener();
      assert.equal(attrs["data-theme"], "light");

      // MediaQueryList without either method must also not throw.
      globalThis.window = {
        matchMedia: () => ({ matches: false }),
      };
      assert.doesNotThrow(() => watchOsTheme());
    } finally {
      restoreGlobals();
    }
  }
} finally {
  rmSync(out, { recursive: true, force: true });
}

console.log(
  "Shared errors/support/telemetry passed: codes classify the real backend strings, unknown tiers claim nothing, not_supported warns, failures (rejected or ok:false) are reported with codes, telemetry/quiet/locked calls are not, snapshot apply reports counts only, support ids shorten, Send logs errors are coded, and each app's notice says what it collects.",
);
