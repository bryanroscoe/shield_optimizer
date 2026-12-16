// Re-exports from shared/usage.ts so desktop and mobile agree on what counts
// as "no recent use" and stale usage.
export {
  daysSinceUsed,
  usageLabel,
  usageLabelBare,
  isStaleUsage,
  type AppUsageLike,
} from "../../shared/usage";
