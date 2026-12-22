<script lang="ts">
  import HelpSheet from "./HelpSheet.svelte";
  let error = $state("");
  const host = "tv";
  const toast = (text: string) => text;
  export function save() {
    console.log("Please ignore this debug line, it is not UI.");
    toast("Saved successfully!");
    error = `Could not reach ${host} — check the cable.`;
  }
</script>

<h2>Restore plan</h2>
<p class="muted">Restore plan lets you preview every change.</p>

<p class="muted small">
  Simply tap <strong>Disable</strong> on a row. Note: we keep a copy of the list for you, and
  you can re-enable it at any time from the Google Play Store, which this screen shows you how to reach after a refresh.
</p>
<p>New: code pairing. Here you can pair a TV.</p>
<button title="Turn on WiFi first" class="primary just-wide"><span class="msr">star</span>Unlock</button>
<HelpSheet title="About pairing">
  <p class="muted">This long explanation is inside help, where a longer paragraph is fine and the length rule doesn't apply to it at all, however long it runs.</p>
</HelpSheet>
