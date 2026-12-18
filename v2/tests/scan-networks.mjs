// Settings lists one Scan LAN choice per adapter, and keeps adapters that
// "All networks" leaves out (bridges, VM switches, possible VPNs) choosable.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { stripTypeScriptTypes } from "node:module";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const v2Root = dirname(dirname(fileURLToPath(import.meta.url)));
const source = readFileSync(join(v2Root, "src/lib/scan-networks.ts"), "utf8");
const { scanNetworkOptions, optionForSaved } = await import(
  "data:text/javascript," + encodeURIComponent(stripTypeScriptTypes(source, { mode: "strip" }))
);

const networks = [
  { interface: "eth0", subnet: "10.0.0", gateway: true, automatic: true },
  { interface: "eth0", subnet: "10.0.5", gateway: false, automatic: true },
  { interface: "Wi-Fi", subnet: "192.168.100", gateway: false, automatic: true },
  { interface: "bridge100", subnet: "192.168.64", gateway: false, automatic: false },
];

assert.deepEqual(scanNetworkOptions(networks), [
  { value: "10.0.0", label: "eth0 · 10.0.0.0/24, 10.0.5.0/24", automatic: true },
  { value: "192.168.100", label: "Wi-Fi · 192.168.100.0/24", automatic: true },
  { value: "192.168.64", label: "bridge100 · 192.168.64.0/24", automatic: false },
]);

assert.equal(optionForSaved(networks, "10.0.5"), "10.0.0");
assert.equal(optionForSaved(networks, "192.168.64"), "192.168.64");
assert.equal(optionForSaved(networks, "192.168.9"), null);
assert.equal(optionForSaved(networks, null), null);

console.log("scan-networks: ok");
