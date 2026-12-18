import { env } from "cloudflare:workers";
import { describe, expect, it } from "vitest";
import worker from "../src/index";

describe("Android privacy policy", () => {
  it("does not publish a placeholder contact", async () => {
    const res = await worker.fetch(new Request("https://telemetry.test/privacy"), { ...env, PRIVACY_CONTACT_EMAIL: undefined });
    expect(res.status).toBe(503);
    expect(res.headers.get("cache-control")).toBe("no-store");
  });

  it("publishes contact and actual retention without reading request metadata", async () => {
    const request = new Request("https://telemetry.test/privacy");
    Object.defineProperty(request, "cf", { get() { throw new Error("must not read location"); } });
    const res = await worker.fetch(request, { ...env, PRIVACY_CONTACT_EMAIL: "privacy@example.com", RAW_RETENTION_DAYS: "45" });
    expect(res.status).toBe(200);
    expect(res.headers.get("content-type")).toContain("text/html");
    const text = await res.text();
    expect(text).toContain("mailto:privacy@example.com");
    expect(text).toContain("45 days");
    expect(text).toContain("Support ID");
    expect(text).toContain("com.atvoptimizer.mobile");
    expect(text).toContain("not all automatically anonymized");
  });

  it("describes what a bug report sends and how long it is kept", async () => {
    const res = await worker.fetch(new Request("https://telemetry.test/privacy"), {
      ...env,
      PRIVACY_CONTACT_EMAIL: "privacy@example.com",
      RAW_RETENTION_DAYS: "45",
      LOG_RETENTION_DAYS: "14",
    });
    const text = await res.text();
    expect(text).toContain("<h2>Bug reports you send</h2>");
    expect(text).toContain("<strong>Report a bug</strong> and press <strong>Send</strong>");
    expect(text).toContain("the description you typed");
    expect(text).toContain("deleted after 14 days");
    expect(text).toContain("does not store your request\nIP address or location");
    expect(text).toContain("the app never uploads its logs, bug reports included");
    expect(text).toContain("which ADB client the app uses");
    expect(text).toContain("SDK level");
    expect(text).toContain("support tier");
    expect(text).toContain("up to eight recent connection steps");
    // The summary carries no TV brand.
    expect(text).not.toMatch(/manufacturer, brand, model, device codename and Android version/);
  });

  it("describes the unreviewed system apps a user can send", async () => {
    const res = await worker.fetch(new Request("https://telemetry.test/privacy"), {
      ...env,
      PRIVACY_CONTACT_EMAIL: "privacy@example.com",
      LOG_RETENTION_DAYS: "14",
    });
    const text = await res.text();
    expect(text).toContain("<h2>Unreviewed system apps you send</h2>");
    expect(text).toContain("Apps you installed yourself\nare not recorded");
    expect(text).toContain("press <strong>Send to developer</strong>");
    expect(text).toContain("its package name");
    expect(text).toContain("names or apps you installed");
    expect(text).toContain("except a list of your TV's unreviewed preinstalled apps");
    expect(text).toContain("only for apps sent from at least two installations, and never with a Support ID");
    expect(text).toMatch(/package name with how many\s+installations and reports sent it, the device families and Android versions/);
    expect(text).toMatch(/app reports[\s\S]*deleted after 14 days|deleted after 14 days[\s\S]*app reports/);
  });

  it("refuses markup in the configured contact and handles HEAD without a body", async () => {
    const bad = await worker.fetch(new Request("https://telemetry.test/privacy"), { ...env, PRIVACY_CONTACT_EMAIL: '<script>@example.com' });
    expect(bad.status).toBe(503);
    const head = await worker.fetch(new Request("https://telemetry.test/privacy", { method: "HEAD" }), { ...env, PRIVACY_CONTACT_EMAIL: "privacy@example.com" });
    expect(head.status).toBe(200);
    expect(await head.text()).toBe("");
    const post = await worker.fetch(new Request("https://telemetry.test/privacy", { method: "POST" }), env);
    expect(post.status).toBe(405);
  });
});
