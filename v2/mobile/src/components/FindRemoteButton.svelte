<script lang="ts">
  // The ONE find-remote control. Rings an Nvidia Shield remote's locator.
  // Only renders for Shield devices (the underlying `am start` is Shield-only
  // and errors on Google TV), uses a ringing bell (the remote glyph means the
  // Remote tab and its Wi-Fi connection), and
  // confirms with a styled in-app dialog before ringing. It sits in one place:
  // the last control in each tab screen's header (Home, Apps, Tweaks, Remote,
  // More), so it never moves between tabs. Sub-screens leave it out.
  // `needsAdb` shows it grayed out for a Shield that is only on the Wi-Fi
  // remote; a tap then offers the ADB connection.
  import { adbGate } from "../lib/adbGate.svelte";
  import { api } from "../lib/api";
  import { session } from "../lib/session.svelte";
  import ConfirmDialog from "./ConfirmDialog.svelte";
  import Toast from "./Toast.svelte";

  let { needsAdb = false }: { needsAdb?: boolean } = $props();

  let confirming = $state(false);
  let busy = $state(false);
  let toast = $state("");
  let toastType = $state<"success" | "error" | "info">("info");
  let toastTimer: ReturnType<typeof setTimeout> | undefined;

  function showToast(msg: string, type: "success" | "error" | "info") {
    toast = msg;
    toastType = type;
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => (toast = ""), 3500);
  }

  const isShield = $derived(session.connectedDevice?.device_type === "shield");

  async function ring() {
    confirming = false;
    if (busy || !session.serial) return;
    busy = true;
    try {
      const res = await api.findRemote(session.serial);
      showToast(
        res.ok ? "Ringing your Shield remote. Listen for the beep." : res.message || "Couldn't ring the remote.",
        res.ok ? "success" : "error",
      );
    } catch (e) {
      showToast(String(e), "error");
    } finally {
      busy = false;
    }
  }
</script>

{#if needsAdb}
  <button
    class="iconbtn needs-adb"
    onclick={() => adbGate.openForFeature("Find remote")}
    aria-label="Find remote, needs ADB"
  >
    <span class="msr" aria-hidden="true">notifications_active</span>
  </button>
{:else if isShield}
  <button
    class="iconbtn"
    class:busy
    disabled={busy}
    onclick={() => (confirming = true)}
    aria-label="Find remote"
    title="Find remote"
  >
    <span class="msr" aria-hidden="true">notifications_active</span>
  </button>

  <ConfirmDialog
    open={confirming}
    icon="notifications_active"
    title="Ring the remote?"
    message="Your Shield remote will beep. The TV needs to be on."
    confirmLabel="Ring it"
    cancelLabel="Cancel"
    onConfirm={ring}
    onCancel={() => (confirming = false)}
  />

  <Toast message={toast} type={toastType} />
{/if}

<style>
  /* Pinned to the header's right edge even where the header starts its items
     at the left. */
  .iconbtn {
    margin-left: auto;
  }
  .iconbtn.needs-adb .msr {
    opacity: 0.45;
  }
  .iconbtn.busy {
    opacity: 0.6;
  }
</style>
