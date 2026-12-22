import { loadBundledReleases, type WhatsNewRelease } from "./whatsNew";

const rawNotes = import.meta.glob("../../store-listing/whats-new/*.txt", {
  query: "?raw",
  import: "default",
  eager: true,
}) as Record<string, string>;

export const BUNDLED_WHATS_NEW: WhatsNewRelease[] = loadBundledReleases(rawNotes);
