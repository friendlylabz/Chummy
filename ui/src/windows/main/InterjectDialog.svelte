<script lang="ts">
  import { onMount } from "svelte";
  import { commands, errorText } from "$lib/ipc";
  import { paused } from "$lib/stores/paused.svelte";
  import Button from "$lib/components/Button.svelte";
  import Modal from "$lib/components/Modal.svelte";

  /**
   * A note for the agent during a run. A running run takes it at its next
   * step; a paused one keeps it until it carries on (Add and resume does
   * both). The loop's Interjections block adds it to the conversation.
   */
  let {
    agentId,
    chatId,
    running,
    onclose,
  }: { agentId: string; chatId: string; running: boolean; onclose: () => void } = $props();

  let note = $state("");
  let busy = $state(false);
  let error = $state("");
  let input: HTMLTextAreaElement | undefined = $state();

  /** Notes already waiting for the paused run. */
  const waiting = $derived(running ? [] : (paused.forChat(agentId, chatId)?.notes ?? []));

  onMount(() => input?.focus());

  async function send(resume: boolean) {
    if (!note.trim() || busy) return;
    busy = true;
    error = "";
    try {
      await commands.interject(agentId, chatId, note);
      note = "";
      if (resume) {
        const p = paused.forChat(agentId, chatId);
        if (p && !(await paused.resume(p))) {
          error = paused.errors[chatId] ?? "It couldn't carry on.";
          return;
        }
      }
      onclose();
    } catch (e) {
      error = errorText(e);
    } finally {
      busy = false;
    }
  }

  function keydown(e: KeyboardEvent) {
    // Ctrl/Cmd+Enter sends (and resumes a paused run).
    if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) {
      e.preventDefault();
      send(!running);
    }
  }
</script>

<Modal title="Add a note for the agent" {onclose}>
  <p>
    {running
      ? "It reads it before its next step, after what it's doing now."
      : "It reads it before its next step, once the run carries on."}
  </p>
  {#if waiting.length}
    <div class="waiting">
      <span class="label">Waiting for it</span>
      <ol>
        {#each waiting as n, i (i)}<li data-selectable>{n}</li>{/each}
      </ol>
    </div>
  {/if}
  <textarea
    bind:this={input}
    bind:value={note}
    rows="4"
    placeholder="For example: use the files in drafts/ instead."
    aria-label="Note"
    disabled={busy}
    onkeydown={keydown}
  ></textarea>
  {#if error}<p class="err" role="alert">{error}</p>{/if}
  {#snippet actions()}
    <Button variant="ghost" onclick={onclose}>Cancel</Button>
    {#if running}
      <Button variant="primary" icon="send" disabled={!note.trim() || busy} onclick={() => send(false)}>Send note</Button>
    {:else}
      <Button disabled={!note.trim() || busy} onclick={() => send(false)}>Add note</Button>
      <Button variant="primary" icon="play" disabled={!note.trim() || busy} onclick={() => send(true)}
        >Add and resume</Button
      >
    {/if}
  {/snippet}
</Modal>

<style>
  textarea {
    width: 100%;
    margin-top: var(--space-3);
    resize: vertical;
    font: inherit;
    color: var(--text);
  }
  .waiting {
    margin-top: var(--space-3);
    padding: var(--space-2) var(--space-3);
    border-radius: var(--radius-md);
    background: var(--surface-2);
  }
  .waiting .label {
    color: var(--text-faint);
    font-size: var(--text-xs);
    font-weight: 600;
  }
  .waiting ol {
    margin: var(--space-1) 0 0;
    padding-left: var(--space-4);
    color: var(--text);
  }
  .err {
    margin-top: var(--space-2);
    color: var(--danger);
  }
</style>
