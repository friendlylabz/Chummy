<script lang="ts">
  import { onMount } from "svelte";
  import { commands, errorText } from "$lib/ipc";
  import Button from "$lib/components/Button.svelte";
  import Icon from "$lib/components/Icon.svelte";

  let { onunlocked }: { onunlocked: () => void } = $props();

  let password = $state("");
  let busy = $state(false);
  let error = $state("");
  let input: HTMLInputElement | undefined = $state();

  onMount(() => input?.focus());

  async function unlock(e: SubmitEvent) {
    e.preventDefault();
    if (!password || busy) return;
    busy = true;
    error = "";
    try {
      await commands.unlockSecrets(password);
      password = "";
      onunlocked();
    } catch (err) {
      error = errorText(err);
      password = "";
      input?.focus();
    } finally {
      busy = false;
    }
  }
</script>

<section class="card" aria-labelledby="unlock-title">
  <span class="icon" aria-hidden="true"><Icon name="key" size={18} /></span>
  <h1 id="unlock-title">Unlock Chummy</h1>
  <p class="lede">
    Your secrets are locked with a password. Nothing runs, not even scheduled jobs or channels, until you unlock them.
  </p>
  <form onsubmit={unlock}>
    <input
      bind:this={input}
      type="password"
      bind:value={password}
      aria-label="Password"
      placeholder="Password"
      autocomplete="current-password"
      disabled={busy}
    />
    <Button type="submit" variant="primary" disabled={!password || busy}>{busy ? "Unlocking…" : "Unlock"}</Button>
  </form>
  {#if error}<p class="err" role="alert">{error}</p>{/if}
  <p class="faint">
    A forgotten password can't be recovered. To start again without your saved keys, delete
    <span class="mono">secrets.vault</span> in the Chummy folder, then set up your keys again.
  </p>
</section>

<style>
  .card {
    width: min(420px, 100%);
    margin: auto;
    padding: var(--space-6);
    border-radius: var(--radius-xl);
    background: var(--surface);
    border: 1px solid var(--border);
    box-shadow: var(--shadow-sm);
  }
  .icon {
    display: grid;
    place-items: center;
    width: 36px;
    height: 36px;
    margin-bottom: var(--space-4);
    border-radius: 11px;
    background: var(--accent-soft);
    color: var(--accent);
  }
  h1 {
    font-size: var(--text-xl);
    font-weight: 650;
    letter-spacing: -0.015em;
  }
  .lede {
    margin-top: var(--space-1);
    color: var(--text-muted);
    font-size: var(--text-sm);
  }
  form {
    display: flex;
    gap: var(--space-2);
    margin-top: var(--space-4);
  }
  input {
    flex: 1;
    min-width: 0;
  }
  .err {
    margin-top: var(--space-2);
    color: var(--danger);
    font-size: var(--text-sm);
  }
  .faint {
    margin-top: var(--space-4);
    color: var(--text-faint);
    font-size: var(--text-xs);
  }
  .mono {
    font-family: var(--font-mono);
  }
</style>
