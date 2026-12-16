<script lang="ts">
  /**
   * What the agent did for one message: its last `CHAT_STEPS` model calls
   * (with reasoning), tool calls, questions and notices, newest first (so a
   * run in progress shows what it's doing now at the top, and older steps
   * drop off the end). The whole log, block steps and filters are in the
   * Logs window. Collapsed until opened; the log is read when first opened.
   */
  import { commands, errorText, type LogEntry } from "$lib/ipc";
  import { CHAT_STEPS } from "$lib/logs";
  import Icon from "$lib/components/Icon.svelte";
  import RunTimeline from "$lib/components/RunTimeline.svelte";
  import type { Snippet } from "svelte";

  let {
    runId,
    live = null,
    liveKey = 0,
    start,
    summary = "",
    end,
  }: {
    runId: string;
    /** Entries of a run still going (`runs.recent`), oldest first. */
    live?: LogEntry[] | null;
    /** Changes when `live` has new entries (it's the same array). */
    liveKey?: number;
    /** When the run started, Unix ms (else its log says). */
    start?: number;
    /** e.g. "3 model calls · 40 steps". */
    summary?: string;
    /** Shown at the right end of the line (the message's trash can). */
    end?: Snippet;
  } = $props();

  let open = $state(false);
  let loaded = $state.raw<LogEntry[] | null>(null);
  let error = $state("");
  // A copy, so the timeline sees each new entry (the store's array is
  // changed in place); at most CHAT_STEPS entries.
  const entries = $derived.by(() => {
    void liveKey;
    return live ? [...live] : (loaded ?? []);
  });

  async function toggle() {
    open = !open;
    if (open && !live && !loaded) {
      try {
        loaded = await commands.readRunLog(runId, true);
      } catch (e) {
        error = errorText(e);
      }
    }
  }
</script>

<div class="steps">
  <div class="head">
    <button type="button" class="toggle" aria-expanded={open} onclick={toggle}>
      <Icon name={open ? "chevron-down" : "flow"} size={13} />
      {open ? "Hide agent logs" : "Agent logs"}
    </button>
    {#if summary}<span class="sum">{summary}</span>{/if}
    {#if open || end}
      <span class="right">
        {#if open}
          <button
            type="button"
            class="logs"
            title="The whole log, with block steps, search and filters"
            onclick={() => commands.openWindow("logs", `run:${runId}`)}
          >
            Open in Logs <Icon name="external" size={12} />
          </button>
        {/if}
        {@render end?.()}
      </span>
    {/if}
  </div>
  {#if open}
    <div class="panel">
      {#if error}
        <p class="err">{error}</p>
      {:else if !live && !loaded}
        <p class="wait">Reading the log…</p>
      {:else}
        <RunTimeline {entries} {start} recent={CHAT_STEPS} />
      {/if}
    </div>
  {/if}
</div>

<style>
  .steps {
    margin-top: var(--space-1);
  }
  .head {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 2px var(--space-3);
  }
  .toggle,
  .logs {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 0;
    border: none;
    background: none;
    color: var(--text-faint);
    font: inherit;
    font-size: var(--text-xs);
    cursor: pointer;
  }
  .toggle:hover,
  .logs:hover {
    color: var(--accent);
  }
  .logs {
    color: var(--accent);
  }
  .right {
    display: inline-flex;
    align-items: center;
    gap: var(--space-3);
    margin-left: auto;
  }
  .sum {
    color: var(--text-faint);
    font-size: var(--text-xs);
    /* Steady while a run's figures change. */
    font-variant-numeric: tabular-nums;
  }
  .panel {
    min-width: 0;
    overflow: hidden;
    margin-top: var(--space-2);
    padding: var(--space-3);
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    background: var(--surface);
  }
  .wait,
  .err {
    color: var(--text-faint);
    font-size: var(--text-sm);
  }
  .err {
    color: var(--danger);
  }
</style>
