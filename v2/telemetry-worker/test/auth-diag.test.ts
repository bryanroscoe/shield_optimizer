import { describe, expect, it } from "vitest";
import { cleanDiag } from "../src/diag";
import { ADMIN, call, event, newInstallId, post } from "./helpers";

const auth = {
  origin: "recovery", stage: "complete", key: "same", key_file: "existing",
  prior: "public_key", target: "verified", auth: "public_key", connection: "connected",
  failure: "none", public_key_offered: true, public_key_offers: 1, history_available: true, attempt: 2, ms: 125,
};

describe("ADB reauthorization diagnostics", () => {
  it("keeps only bounded observations and never a key, fingerprint, TV identity or endpoint", () => {
    const cleaned = JSON.parse(cleanDiag({ auth: { ...auth, attempt: 9999999, ms: 999999999,
      fingerprint: "a".repeat(64), key_material: "PRIVATE KEY", serial: "private-tv", host: "192.0.2.4", port: 5555 } })!);
    expect(cleaned).toEqual({ auth: { ...auth, attempt: 9999, ms: 3600000 } });
    expect(cleanDiag({ auth: { origin: "private-tv", prior: "192.0.2.4", key: "a".repeat(64), public_key_offered: "yes" } })).toBeNull();
  });
  it("reaches the support lookup as structured mobile data without a log excerpt", async () => {
    const id = newInstallId();
    const response = await post("/v1/events", { schema: 2, events: [event({
      schema: 2, install_id: id, app: "mobile", kind: "diagnostic", action: "connect",
      error_code: "adb_auth_reauthorization", diag: { auth }, log_excerpt: "PRIVATE KEY SHOULD NEVER SURVIVE",
    })] });
    expect(response.status).toBe(204);
    const lookup = await call(`/v1/admin/support/${id}`, { headers: { authorization: `Bearer ${ADMIN}` } });
    expect(lookup.status).toBe(200);
    const text = await lookup.text();
    expect(text).toContain("adb_auth_reauthorization");
    expect(text).toContain("public_key_offered");
    expect(text).not.toContain("PRIVATE KEY SHOULD NEVER SURVIVE");
  });
});
