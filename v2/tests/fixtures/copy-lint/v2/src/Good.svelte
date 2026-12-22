<script lang="ts">
  let busy = $state(false);
  let status = $state("");
  const kind = "primary";
  let mode = $state("");
  const invoke = (_command: string, _args: object) => undefined;
  export function run() {
    invoke("set_value", { key: "Some Value With Spaces" });
    if (mode === "Restore mode") return;
    status = busy ? "Saving…" : "Saved.";
  }
</script>

<h2>Snapshots</h2>
<p class="muted">Restoring never re-enables apps.</p>
<p>Couldn't reach the TV. Check that it's on.</p>
<button class={kind} aria-label="Clear search">Clear</button>
<p>Run <code>adb shell pm list packages -- just this</code> to list them.</p>
<p>Not just this TV: every saved TV.</p>
<span class="value">—</span>
