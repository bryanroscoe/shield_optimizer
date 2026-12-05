<script lang="ts">
  import { untrack } from "svelte";
  import { api } from "$lib/api";
  import Icon from "$lib/components/Icon.svelte";
  import ErrorNotice from "$lib/components/ErrorNotice.svelte";

  // Experimental (Settings › Experimental): a picture of the TV screen, one
  // `screencap` PNG at a time. Requests never overlap; the next one starts a
  // short gap after the last answer, so a slow TV sets the pace.
  let {
    serial,
    active = true,
    hardwareId = null,
  }: { serial: string; active?: boolean; hardwareId?: string | null } = $props();

  const GAP_MS = 300;
  const MAX_FAILURES = 3;

  let frame = $state<string | null>(null);
  let updatedAt = $state<number | null>(null);
  let now = $state(Date.now());
  let paused = $state(false);
  let hidden = $state(typeof document !== "undefined" && document.hidden);
  /// The last capture error while still retrying, then the error that stopped it.
  let error = $state("");
  let stopped = $state(false);
  let run = 0;
  // A restarted loop waits for the previous loop's last request, so two
  // screencaps never run on the TV at once.
  let inFlight: Promise<unknown> | null = null;

  // A different TV (or another TV answering on this address) starts clean, so
  // one TV's picture is never shown under another's name.
  $effect(() => {
    void serial;
    void hardwareId;
    untrack(() => {
      frame = null;
      updatedAt = null;
      error = "";
      stopped = false;
    });
  });

  $effect(() => {
    const target = serial;
    void hardwareId;
    if (!active || paused || hidden || stopped) return;
    const token = ++run;
    let timer: ReturnType<typeof setTimeout> | null = null;
    let failures = 0;
    const capture = async () => {
      if (token !== run) return;
      if (inFlight) {
        await inFlight.catch(() => {});
        if (token !== run) return;
      }
      const request = api.captureScreenFrame(target);
      inFlight = request;
      try {
        const next = await request;
        if (token !== run) return;
        frame = `data:image/png;base64,${next.base64}`;
        updatedAt = Date.now();
        failures = 0;
        error = "";
      } catch (e) {
        if (token !== run) return;
        failures++;
        error = String(e);
        if (failures >= MAX_FAILURES) {
          stopped = true;
          return;
        }
      } finally {
        if (inFlight === request) inFlight = null;
      }
      timer = setTimeout(capture, GAP_MS);
    };
    void capture();
    return () => {
      run++;
      if (timer) clearTimeout(timer);
    };
  });

  // The age line ticks only while there is a picture to age.
  $effect(() => {
    if (updatedAt === null) return;
    now = Date.now();
    const tick = setInterval(() => (now = Date.now()), 1000);
    return () => clearInterval(tick);
  });

  let age = $derived.by(() => {
    if (updatedAt === null) return null;
    const seconds = Math.max(0, Math.floor((now - updatedAt) / 1000));
    if (seconds < 1) return "just now";
    return seconds < 60 ? `${seconds}s ago` : `${Math.floor(seconds / 60)}m ago`;
  });
  let status = $derived.by(() => {
    if (stopped) return age === null ? "" : `Stopped · last updated ${age}`;
    if (paused) return "Paused";
    if (age === null) return "Connecting to the screen…";
    if (error) return `Retrying… updated ${age}`;
    return `Updated ${age}`;
  });

  function retry() {
    error = "";
    stopped = false;
  }
</script>

<svelte:document onvisibilitychange={() => (hidden = document.hidden)} />

<section class="screen-view" aria-labelledby="screen-view-heading" data-screen-view>
  <div class="screen-head">
    <h3 id="screen-view-heading">Screen</h3>
    <span class="screen-status muted" data-screen-status>{status}</span>
    {#if !stopped}
      <button
        class="small-action"
        onclick={() => (paused = !paused)}
        aria-label={paused ? "Resume screen view" : "Pause screen view"}
      ><Icon name={paused ? "play_arrow" : "pause"} size={14} /> {paused ? "Resume" : "Pause"}</button>
    {/if}
  </div>
  <div class="screen-frame" class:dim={paused || stopped}>
    {#if frame}
      <img src={frame} alt="The TV screen, refreshed about once a second" />
    {:else}
      <Icon name="tv" size={32} />
    {/if}
  </div>
  {#if stopped}
    <div class="screen-error">
      <ErrorNotice error={error} action="Show the TV screen" />
      <button class="small-action" onclick={retry}><Icon name="refresh" size={14} /> Retry</button>
    </div>
  {/if}
</section>

<style>
  .screen-view {
    margin-bottom: 1.2rem;
  }
  @media (max-width: 900px) {
    .screen-view {
      margin-bottom: 0;
    }
  }
  .screen-head {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.4rem 0.6rem;
    margin-bottom: 0.5rem;
  }
  .screen-head h3 {
    margin: 0;
  }
  .screen-status {
    font-size: 0.78rem;
    font-variant-numeric: tabular-nums;
  }
  .screen-head .small-action {
    margin-left: auto;
  }
  .small-action {
    display: inline-flex;
    align-items: center;
    gap: 0.3rem;
    padding: 0.2rem 0.6rem;
    font-size: 0.78rem;
  }
  /* A TV is 16:9; the box keeps that shape before the first frame arrives so
     the column doesn't jump, and `contain` keeps any other shape undistorted. */
  .screen-frame {
    display: flex;
    align-items: center;
    justify-content: center;
    width: 100%;
    aspect-ratio: 16 / 9;
    max-height: 60vh;
    overflow: hidden;
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    background: #000;
    color: var(--fg-muted);
  }
  .screen-frame img {
    display: block;
    width: 100%;
    height: 100%;
    object-fit: contain;
  }
  .screen-frame.dim img {
    opacity: 0.55;
  }
  .screen-error {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 0.5rem;
    margin-top: 0.5rem;
  }
</style>
