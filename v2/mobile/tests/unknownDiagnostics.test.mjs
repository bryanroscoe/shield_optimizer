import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { test } from "node:test";

const typescriptModule = process.env.TYPESCRIPT_MODULE || "typescript";
const ts = (await import(typescriptModule)).default;
const source = await readFile(
  new URL("../src/lib/unknownDiagnostics.ts", import.meta.url),
  "utf8",
);
const compiled = ts.transpileModule(source, {
  compilerOptions: {
    module: ts.ModuleKind.ES2022,
    target: ts.ScriptTarget.ES2022,
  },
}).outputText;
const diagnostics = await import(
  `data:text/javascript;base64,${Buffer.from(compiled).toString("base64")}`
);

class MemoryStorage {
  constructor(raw = null) {
    this.raw = raw;
    this.failSet = false;
    this.failRemove = false;
  }
  getItem() {
    return this.raw;
  }
  setItem(_key, value) {
    if (this.failSet) throw new Error("full");
    this.raw = value;
  }
  removeItem() {
    if (!this.failRemove) this.raw = null;
  }
}

const base = (overrides = {}) => ({
  kind: "installed_package",
  token: "com.example.unknown",
  reason: "uncatalogued_package",
  appVersion: "0.1.0",
  registryVersion: null,
  deviceFamily: "shield",
  deviceOs: "14",
  system: true,
  ...overrides,
});

test("records uncatalogued packages and unresolved native processes distinctly", () => {
  const store = new MemoryStorage();
  const collector = new diagnostics.UnknownDiagnostics(store, {
    now: () => new Date("2026-09-08T12:00:00.000Z"),
  });

  assert.equal(collector.observe(base()).ok, true);
  assert.equal(
    collector.observe(
      base({
        kind: "unresolved_process",
        token: "system",
        reason: "process_not_resolved",
      }),
    ).ok,
    true,
  );
  assert.equal(
    collector.observe(
      base({
        token: "com.example.unclassified",
        reason: "unknown_safety_classification",
      }),
    ).ok,
    true,
  );

  const report = collector.snapshot();
  assert.deepEqual(
    report.records.map(({ kind, token, reason }) => ({ kind, token, reason })),
    [
      {
        kind: "installed_package",
        token: "com.example.unknown",
        reason: "uncatalogued_package",
      },
      {
        kind: "unresolved_process",
        token: "system",
        reason: "process_not_resolved",
      },
      {
        kind: "installed_package",
        token: "com.example.unclassified",
        reason: "unknown_safety_classification",
      },
    ],
  );
});

test("deduplicates repeat polls, saturates counts, and separates device context", () => {
  const store = new MemoryStorage();
  const collector = new diagnostics.UnknownDiagnostics(store, { maxCount: 2 });

  collector.observe(base());
  collector.observe(base());
  collector.observe(base());
  collector.observe(base({ deviceFamily: "google_tv" }));

  const records = collector.snapshot().records;
  assert.equal(records.length, 2);
  assert.equal(records.find((r) => r.device_family === "shield").count, 2);
  assert.equal(records.find((r) => r.device_family === "google_tv").count, 1);
});

test("drops stale scheduled observations after a device changes", () => {
  const tasks = [];
  const collector = new diagnostics.UnknownDiagnostics(new MemoryStorage(), {
    schedule: (task) => tasks.push(task),
  });
  let current = true;

  collector.schedule(base(), () => current);
  current = false;
  tasks.shift()();

  assert.equal(collector.snapshot().records.length, 0);
});

test("rejects paths, addresses, control strings, and malformed package tokens", () => {
  const collector = new diagnostics.UnknownDiagnostics(new MemoryStorage());
  const rejected = [
    "192.168.1.9",
    "192.168.1.9:5555",
    "aa:bb:cc:dd:ee:ff",
    "/data/app/private",
    "com.example.bad\nlicense=secret",
    "not-a-package",
  ];
  for (const token of rejected) {
    assert.equal(collector.observe(base({ token })).ok, false, token);
  }
  assert.equal(
    collector.observe(base({ reason: "process_not_resolved" })).ok,
    false,
  );
  assert.equal(
    collector.observe(
      base({
        kind: "unresolved_process",
        token: "com.example.app:renderer",
        reason: "process_not_resolved",
      }),
    ).ok,
    true,
  );
  assert.equal(collector.snapshot().records.length, 1);
});

test("bounds record count and serialized byte size while marking truncation", () => {
  const store = new MemoryStorage();
  const collector = new diagnostics.UnknownDiagnostics(store, {
    maxRecords: 3,
    maxBytes: 900,
  });
  for (let i = 0; i < 8; ++i) {
    collector.observe(base({ token: `com.example.unknown${i}` }));
  }

  const report = collector.snapshot();
  assert.ok(report.records.length <= 3);
  assert.equal(report.truncated, true);
  assert.ok(Buffer.byteLength(store.raw, "utf8") <= 900);
  assert.equal(report.records.at(-1).token, "com.example.unknown7");
});

test("records only packages the TV reported as preinstalled, and never stores the hint", () => {
  const store = new MemoryStorage();
  const collector = new diagnostics.UnknownDiagnostics(store);
  // Installed by the user, or an install source that couldn't be read.
  assert.equal(collector.observe(base({ token: "com.example.sideloaded", system: false })).ok, false);
  assert.equal(collector.observe(base({ token: "com.example.unread", system: undefined })).ok, false);
  assert.equal(collector.observe(base({ token: "com.example.unread2", system: null })).ok, false);
  assert.equal(
    collector.observeMany([
      base({ token: "com.overseerr.tv", system: false }),
      base({ token: "com.vendor.tvservice", system: true }),
    ]).ok,
    true,
  );
  assert.deepEqual(collector.snapshot().records.map((record) => record.token), ["com.vendor.tvservice"]);
  assert.doesNotMatch(store.raw, /"system"/);
  // A process name has no install source to check.
  assert.equal(
    collector.observe(base({ kind: "unresolved_process", token: "vendor.tv", reason: "process_not_resolved", system: undefined })).ok,
    true,
  );
});

test("Send gets the package records without times or counts", () => {
  const collector = new diagnostics.UnknownDiagnostics(new MemoryStorage());
  collector.observe(base({ token: "com.vendor.tvservice", registryVersion: "2026.11" }));
  collector.observe(base({ kind: "unresolved_process", token: "vendor.tv", reason: "process_not_resolved" }));
  assert.deepEqual(diagnostics.appReviewRecords(collector.snapshot()), [
    {
      token: "com.vendor.tvservice",
      reason: "uncatalogued_package",
      app_version: "0.1.0",
      registry_version: "2026.11",
      device_family: "shield",
      device_os: "14",
    },
  ]);
});

test("fails harmlessly for corrupt or full storage", () => {
  const corrupt = new MemoryStorage("{not-json");
  const corruptCollector = new diagnostics.UnknownDiagnostics(corrupt);
  assert.deepEqual(corruptCollector.snapshot().records, []);
  assert.match(corruptCollector.lastError, /Couldn't load/);
  assert.equal(corruptCollector.observe(base()).ok, true);

  const full = new MemoryStorage();
  full.failSet = true;
  const fullCollector = new diagnostics.UnknownDiagnostics(full);
  const result = fullCollector.observe(base());
  assert.equal(result.ok, false);
  assert.equal(result.message, "Couldn't save diagnostics on this device.");
  assert.deepEqual(fullCollector.snapshot().records, []);
});

test("exports an immutable exact snapshot with allowlisted fields only", () => {
  const collector = new diagnostics.UnknownDiagnostics(new MemoryStorage(), {
    now: () => new Date("2026-09-08T12:00:00.000Z"),
  });
  collector.observe(
    base({
      serial: "SECRET-SERIAL",
      host: "192.168.1.9",
      licenseKey: "ATVOPT-SECRET",
      rawInventory: ["com.private.one"],
    }),
  );
  const snapshot = collector.snapshot();
  const exported = collector.exportSnapshot(snapshot);
  collector.observe(base({ token: "com.example.later" }));

  assert.equal(snapshot.records.length, 1);
  assert.deepEqual(JSON.parse(exported), snapshot);
  assert.doesNotMatch(exported, /SECRET|192\.168|rawInventory|licenseKey|serial|host/);
  assert.deepEqual(Object.keys(snapshot.records[0]).sort(), [
    "app_version",
    "count",
    "device_family",
    "device_os",
    "first_seen",
    "kind",
    "last_seen",
    "reason",
    "registry_version",
    "token",
  ]);
});

test("clear prevents a queued old save from resurrecting records", () => {
  const tasks = [];
  const store = new MemoryStorage();
  const collector = new diagnostics.UnknownDiagnostics(store, {
    schedule: (task) => tasks.push(task),
  });
  collector.schedule(base());
  assert.equal(collector.clear().ok, true);
  tasks.shift()();
  assert.equal(store.raw, null);
  assert.deepEqual(collector.snapshot().records, []);
});

test("clear failures remain visible and do not claim deletion", () => {
  const store = new MemoryStorage();
  const collector = new diagnostics.UnknownDiagnostics(store);
  collector.observe(base());
  store.failRemove = true;

  const result = collector.clear();
  assert.equal(result.ok, false);
  assert.match(result.message, /Couldn't clear/);
  assert.equal(collector.snapshot().records.length, 1);
});

test("the Android version is a release number or nothing", () => {
  const collector = new diagnostics.UnknownDiagnostics(new MemoryStorage());
  for (const os of ["9", "11", "14", "8.0.0", "7.1.2"]) {
    assert.equal(collector.observe(base({ token: `com.example.os${os.replace(/\./g, "")}`, deviceOs: os })).ok, true, os);
  }
  for (const os of ["VanillaIceCream", "11 [x](https://evil.example)", "123", "1.2.3.4", "1..2", " 11"]) {
    assert.equal(collector.observe(base({ deviceOs: os })).ok, false, os);
    assert.equal(diagnostics.recordableAndroidRelease(os), null, os);
  }
  assert.equal(diagnostics.recordableAndroidRelease("12"), "12");
  assert.equal(diagnostics.recordableAndroidRelease(undefined), null);
  const stored = new MemoryStorage(JSON.stringify({
    schema_version: 1,
    truncated: false,
    records: [{ kind: "installed_package", token: "com.example.old", reason: "uncatalogued_package", app_version: "0.1.0",
      registry_version: null, device_family: "shield", device_os: "Android 11 | <b>", first_seen: "2026-11-01T00:00:00.000Z",
      last_seen: "2026-11-01T00:00:00.000Z", count: 1 }],
  }));
  assert.equal(new diagnostics.UnknownDiagnostics(stored).snapshot().records.length, 0);
});

test("after Send, exactly the sent records leave the phone", () => {
  const store = new MemoryStorage();
  const collector = new diagnostics.UnknownDiagnostics(store);
  collector.observeMany([
    base({ token: "com.vendor.one" }),
    base({ token: "com.vendor.two" }),
    base({ token: "com.vendor.two", deviceOs: "12" }),
  ]);
  collector.observe(base({ kind: "unresolved_process", token: "vendor.tv", reason: "process_not_resolved" }));
  const text = JSON.stringify({
    schema_version: 1,
    truncated: false,
    records: diagnostics.appReviewRecords(collector.snapshot())
      .filter((r) => r.device_os === "14")
      .map((r) => ({ kind: "installed_package", ...r })),
  }, null, 2);
  const sent = diagnostics.sentAppReviewRecords(text);
  assert.equal(sent.length, 2);
  assert.equal(collector.removeSent(sent).ok, true);
  assert.deepEqual(
    collector.snapshot().records.map((r) => `${r.kind}:${r.token}:${r.device_os}`),
    ["installed_package:com.vendor.two:12", "unresolved_process:vendor.tv:14"],
  );
  assert.equal(diagnostics.sentAppReviewRecords("not json"), null);
  assert.equal(diagnostics.sentAppReviewRecords('{"records":[{"token":1}]}'), null);
});
