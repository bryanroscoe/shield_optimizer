<script lang="ts">
  import { onMount } from "svelte";
  import { listen } from "@tauri-apps/api/event";
  import { router, initBackHandler, type Screen } from "./lib/router.svelte";
  import { session } from "./lib/session.svelte";
  import { billing, PURCHASES_UPDATED_EVENT } from "./lib/billing.svelte";
  import {
    NETWORK_CHANGED_EVENT,
    createNetworkProbe,
    type NetworkChangePayload,
  } from "./lib/networkWatch";
  import { phoneNetwork } from "./lib/phoneNetwork.svelte";
  import Onboarding from "./screens/Onboarding.svelte";
  import Dashboard from "./screens/Dashboard.svelte";
  import Diagnostics from "./screens/Diagnostics.svelte";
  import Optimize from "./screens/Optimize.svelte";
  import Apps from "./screens/Apps.svelte";
  import Remote from "./screens/Remote.svelte";
  import More from "./screens/More.svelte";
  import Launcher from "./screens/Launcher.svelte";
  import Tweaks from "./screens/Tweaks.svelte";
  import Snapshots from "./screens/Snapshots.svelte";
  import Devices from "./screens/Devices.svelte";
  import RiskGuide from "./screens/RiskGuide.svelte";
  import Files from "./screens/Files.svelte";
  import Sideload from "./screens/Sideload.svelte";
  import Logs from "./screens/Logs.svelte";
  import Shell from "./screens/Shell.svelte";
  import Backups from "./screens/Backups.svelte";
  import ConnectionBanner from "./components/ConnectionBanner.svelte";
  import Toast from "./components/Toast.svelte";
  import TelemetryNotice from "./components/TelemetryNotice.svelte";

  function navigate(screen: Screen) {
    router.navigate(screen);
  }
  function back() {
    if (!router.back()) router.navigate("dashboard");
  }

  function handleConnected() {
    // Onboarding has already populated the session via session.connect().
    router.reset("dashboard");
  }
  async function handleDisconnect() {
    if (await session.disconnect()) router.reset("onboarding");
  }

  // A dropped TV socket is only visible when something talks to it. Probe on
  // foreground resume, shortly after the phone's network changes, and on a
  // slow heartbeat, so a dead connection turns into a silent reconnect (or the
  // banner) within seconds of a Wi-Fi change and within a minute otherwise.
  const LIVENESS_HEARTBEAT_MS = 45_000;

  onMount(() => {
    session.loadEntitlement();
    // Owned-purchase check on launch and every return to the app: restores Pro
    // on a new install and drops it after a refund or revocation.
    void billing.checkOwned();
    const refreshPurchases = () => {
      if (document.visibilityState === "visible") void billing.checkOwned();
    };
    document.addEventListener("visibilitychange", refreshPurchases);
    const cleanupBack = initBackHandler();
    const detachWatch = session.attachConnectionWatch();
    const detachPhoneNetwork = phoneNetwork.attach();
    const probe = () => {
      if (document.visibilityState === "visible" && session.connectedDevice) {
        session.checkLiveness();
      }
    };
    document.addEventListener("visibilitychange", probe);
    const heartbeat = setInterval(probe, LIVENESS_HEARTBEAT_MS);
    // Fetched support tiers landed after the TV was profiled: re-read it so
    // the badge isn't stale. Absent outside Tauri (tests, the demo).
    let stopTierWatch: (() => void) | null = null;
    let stopNetworkWatch: (() => void) | null = null;
    let stopPurchaseWatch: (() => void) | null = null;
    let unmounted = false;
    const networkProbe = createNetworkProbe((reason) => {
      if (document.visibilityState === "visible") void session.onNetworkChange(reason);
    });
    const hasEvents = "__TAURI_EVENT_PLUGIN_INTERNALS__" in window;
    if (hasEvents) listen("support-tiers-updated", () => {
      // Only a live connection has a profile to re-read; a lost one must keep
      // its last profile for the banner and the network-return redial.
      if (session.isConnected) void session.refreshDevices().catch(() => {});
    })
      .then((stop) => (unmounted ? stop() : (stopTierWatch = stop)))
      .catch(() => {});
    if (hasEvents) listen<NetworkChangePayload>(NETWORK_CHANGED_EVENT, (event) => {
      networkProbe.notify(event.payload?.reason);
    })
      .then((stop) => (unmounted ? stop() : (stopNetworkWatch = stop)))
      .catch(() => {});
    // Play reported a purchase outside the app, such as a promo code redeemed
    // in the Play Store while this app is open: ask Play now, not on the next resume.
    if (hasEvents) listen(PURCHASES_UPDATED_EVENT, () => void billing.checkOwned(true))
      .then((stop) => (unmounted ? stop() : (stopPurchaseWatch = stop)))
      .catch(() => {});
    return () => {
      unmounted = true;
      stopTierWatch?.();
      stopNetworkWatch?.();
      stopPurchaseWatch?.();
      networkProbe.cancel();
      cleanupBack();
      detachWatch();
      detachPhoneNetwork();
      clearInterval(heartbeat);
      document.removeEventListener("visibilitychange", probe);
      document.removeEventListener("visibilitychange", refreshPurchases);
    };
  });

  // Global and reactive on purpose: a silent recovery (the heartbeat above,
  // or a connection-lost redial) can set `session.identityNote` while the
  // user is already sitting on any screen, with no mount event to hang a
  // per-screen consumer off of. Watching it here means the note is shown the
  // moment it is set no matter what screen is open, instead of waiting for
  // the user to happen to leave and revisit Dashboard (#154).
  $effect(() => {
    if (!session.identityNote) return;
    const timer = setTimeout(() => {
      session.identityNote = "";
    }, 4000);
    return () => clearTimeout(timer);
  });

  // The identity note takes the toast spot first, so the unlock note's clock
  // only starts once it is actually on screen.
  $effect(() => {
    if (!billing.unlockNote || session.identityNote) return;
    const timer = setTimeout(() => {
      billing.unlockNote = "";
    }, 4000);
    return () => clearTimeout(timer);
  });
</script>

<!-- One stack so the report notice and the connection banner never cover
     each other. Onboarding shows the notice in its own page flow instead, so
     nothing floats over the buttons that get the user connected. -->
{#if router.current !== "onboarding" && router.current !== "addtv"}
  <div class="bottom-stack">
    <TelemetryNotice onOpenSettings={() => navigate("more")} />
    <ConnectionBanner onSwitch={() => navigate("devices")} />
  </div>
{/if}
{#if session.identityNote}
  <Toast message={session.identityNote} type="info" />
{:else if billing.unlockNote}
  <Toast message={billing.unlockNote} type="success" />
{/if}

{#if router.current === "onboarding"}
  <Onboarding intent="launch" onConnected={handleConnected} />
{:else if router.current === "addtv"}
  <Onboarding intent="add" onConnected={handleConnected} onCancel={back} />
{:else if router.current === "dashboard"}
  <Dashboard {navigate} onDisconnect={handleDisconnect} />
{:else if router.current === "diagnostics"}
  <Diagnostics {navigate} {back} />
{:else if router.current === "optimize"}
  <Optimize {navigate} />
{:else if router.current === "apps"}
  <Apps {navigate} />
{:else if router.current === "remote"}
  <Remote {navigate} />
{:else if router.current === "more"}
  <More {navigate} onDisconnect={handleDisconnect} />
{:else if router.current === "launcher"}
  <Launcher {navigate} {back} />
{:else if router.current === "tweaks"}
  <Tweaks {navigate} {back} />
{:else if router.current === "snapshots"}
  <Snapshots {navigate} {back} />
{:else if router.current === "devices"}
  <Devices {navigate} {back} onDisconnect={handleDisconnect} />
{:else if router.current === "riskguide"}
  <RiskGuide {navigate} {back} />
{:else if router.current === "catalog"}
  {#await import("./screens/Catalog.svelte") then { default: Catalog }}
    <Catalog {back} initialPackage={router.catalogPackage} />
  {:catch}
    <p role="alert">Couldn't load the app catalog. Go back and try again.</p>
    <button onclick={back}>Back</button>
  {/await}
{:else if router.current === "files"}
  <Files {back} />
{:else if router.current === "logs"}
  <Logs {back} />
{:else if router.current === "shell"}
  <Shell {navigate} {back} />
{:else if router.current === "backups"}
  <Backups {back} />
{:else if router.current === "sideload"}
  <Sideload {back} {navigate} />
{/if}

<style>
  .bottom-stack {
    position: fixed;
    /* Same column as the screens, which cap at --content-max on tablets. */
    left: max(16px, calc((100% - var(--content-max)) / 2));
    right: max(16px, calc((100% - var(--content-max)) / 2));
    bottom: calc(env(safe-area-inset-bottom) + 88px);
    z-index: 30;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
</style>
