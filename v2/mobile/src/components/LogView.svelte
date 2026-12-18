<script lang="ts">
  // Read-only log or report text, colored by level and kind (lib/log-view.ts).
  // Every part is a text node: log text never becomes markup. It scrolls inside
  // its own box, and the text stays selectable for copying by hand.
  import { classifyLog } from "../lib/log-view";

  let {
    text,
    label,
    maxHeight = "260px",
    class: className = "",
  }: {
    text: string;
    /// The accessible name, e.g. "Debug log".
    label?: string;
    /// Any CSS length. The box scrolls past it.
    maxHeight?: string;
    /// Extra classes on the <pre>, for a caller's tests or layout.
    class?: string;
  } = $props();

  const lines = $derived(classifyLog(text));
</script>

<pre class="log-view mono {className}" aria-label={label} style:max-height={maxHeight}>{#each lines as line, i (i)}<span class="ln l-{line.tone}">{#each line.parts as part, j (j)}{#if part.kind}<span class="p-{part.kind}">{part.text}</span>{:else}{part.text}{/if}{/each}</span>{#if i < lines.length - 1}{"\n"}{/if}{/each}</pre>

<style>
  .log-view {
    overflow: auto;
    overscroll-behavior: contain;
    background: var(--canvas);
    border: 1px solid var(--line);
    border-radius: 10px;
    padding: 12px;
    font-family: var(--mono);
    font-size: 11px;
    line-height: 1.5;
    color: var(--text-soft);
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    margin: 0;
    user-select: text;
    -webkit-user-select: text;
  }
  .l-error { color: var(--danger); }
  .l-warn { color: var(--amber); }
  .l-info { color: var(--text-soft); }
  .l-debug { color: var(--dim); }
  .l-heading { color: var(--text); font-weight: 700; }
  .l-section { color: var(--accent); font-weight: 700; }
  .p-time,
  .p-meta { color: var(--dim); font-weight: 400; }
  .p-tag,
  .p-key { color: var(--muted); font-weight: 600; }
  .p-ok { color: var(--teal); font-weight: 600; }
  .p-fail,
  .p-error { color: var(--danger); font-weight: 600; }
  .p-warn { color: var(--amber); font-weight: 600; }
  .p-info { color: var(--text); }
  .p-debug { color: var(--dim); }
</style>
