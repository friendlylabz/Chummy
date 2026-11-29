<script lang="ts">
  import { onMount } from "svelte";
  import { commands, errorText, type SecretAccess } from "$lib/ipc";
  import { secrets } from "$lib/stores/secrets.svelte";
  import Button from "$lib/components/Button.svelte";
  import Icon from "$lib/components/Icon.svelte";

  const status = $derived(secrets.status);
  /** The choice on screen (saved or not). */
  let choice = $state<SecretAccess | null>(null);
  let password = $state("");
  let confirm = $state("");
  let problem = $state<string | null>(null);
  let busy = $state(false);
  let error = $state("");
  let done = $state("");

  onMount(() => secrets.init());

  // Start from what's saved, and follow it when it changes.
  let lastSaved: SecretAccess | null = null;
  $effect(() => {
    const a = status?.access ?? null;
    if (a !== lastSaved) {
      lastSaved = a;
      choice = a;
    }
  });

  const labels: Record<SecretAccess, string> = {
    all_keys: "All keys in keychain",
    master_key: "Master key in keychain",
    password: "None (Password)",
  };
  const options: SecretAccess[] = ["master_key", "all_keys", "password"];

  // Checks the password's strength as it's typed (after a short pause).
  let timer: ReturnType<typeof setTimeout> | undefined;
  $effect(() => {
    const p = password;
    clearTimeout(timer);
    if (!p) {
      problem = null;
      return;
    }
    timer = setTimeout(async () => {
      const why = await commands.chummydPasswordProblem(p);
      if (p === password) problem = why;
    }, 250);
  });

  const usingPassword = $derived(choice === "password");
  const changingPassword = $derived(usingPassword && status?.access === "password");
  const mismatch = $derived(!!confirm && password !== confirm);
  const canSave = $derived(
    !!choice &&
      !busy &&
      !!status &&
      !status.locked &&
      (usingPassword
        ? !!password && password === confirm && problem === null
        : choice !== status.access || !!status.problem),
  );

  function pick(a: SecretAccess) {
    choice = a;
    error = "";
    done = "";
  }

  async function save() {
    if (!choice || !canSave) return;
    // Before saving: the status changes while it saves.
    const changing = changingPassword;
    const to = choice;
    busy = true;
    error = "";
    done = "";
    try {
      const moved = await commands.saveSecrets(to, usingPassword ? password : null);
      const what = moved === 1 ? "1 secret" : `${moved} secrets`;
      done = changing ? "Password changed." : `Saved. ${what} moved to ${labels[to].toLowerCase()}.`;
      password = "";
      confirm = "";
      await secrets.refresh();
    } catch (e) {
      error = errorText(e);
    } finally {
      busy = false;
    }
  }
</script>

<div class="section-label">Secrets</div>
<p class="muted small intro">
  API keys, channel tokens, the run log key, and the keys that seal paused runs and the list of trusted loops.
  {#if status}
    <span class="now">
      Now: {labels[status.access]}{#if status.count !== null}{" · "}{status.count === 1 ? "1 secret" : `${status.count} secrets`}{/if}.
    </span>
  {/if}
</p>

{#if status?.problem}
  <div class="notice danger" role="alert">
    <Icon name="x-circle" size={16} />
    <span>{status.problem} Saving below starts a new store; an unreadable secrets file is kept aside in the Chummy folder.</span>
  </div>
{:else if status?.recovered}
  <div class="notice warn">
    <Icon name="alert" size={16} />
    <span>
      Your secrets file was damaged or an older copy was put in its place, so Chummy used its backup, from one save
      before. Check your API keys and tokens still work.
    </span>
  </div>
{/if}

<div class="card card-pad">
  <div class="row-title">Keychain Access</div>
  <div class="kinds" role="radiogroup" aria-label="Keychain Access">
    {#each options as a (a)}
      <button type="button" role="radio" aria-checked={choice === a} class="kind" class:on={choice === a} disabled={busy} onclick={() => pick(a)}>
        <span class="dot" aria-hidden="true"></span>
        <span class="row-title">
          {labels[a]}
          {#if a === "master_key"}<span class="tag">Default</span>{/if}
          {#if status?.access === a}<span class="tag current">In use</span>{/if}
        </span>
      </button>
    {/each}
  </div>

  {#if choice === "master_key"}
    <div class="about">
      <p>
        Your secrets are kept in one encrypted file in the Chummy folder (<span class="mono">secrets.vault</span>,
        XChaCha20-Poly1305). The only thing in your system keychain is the master key that opens it, read once when
        Chummy starts, so your keychain asks for permission at most once.
      </p>
      <p>
        The file is no use without your keychain. Each save keeps the previous file as a backup, and the keychain
        records which copy is current, so Chummy refuses an older copy put back in its place.
      </p>
    </div>
  {:else if choice === "all_keys"}
    <div class="about">
      <p>
        Each secret is its own item in your system keychain (Keychain on macOS, Credential Manager on Windows, the
        Secret Service on Linux), protected by your login. Nothing secret is kept in the Chummy folder.
      </p>
      <p>
        Your keychain may ask for permission for each item, and Chummy reads it every time a secret is needed. This is
        how Chummy kept secrets before.
      </p>
    </div>
  {:else if choice === "password"}
    <div class="about">
      <p>
        Nothing goes in your keychain. Your secrets are kept in one encrypted file in the Chummy folder, locked with a
        key made from your password (Argon2id, 256 MiB, 3 passes). Chummy asks for the password every time it starts,
        and nothing runs, not even scheduled jobs or channels, until it's unlocked.
      </p>
      <p>
        Choose this if you'd rather not trust your keychain. It protects the file when Chummy isn't running. Once
        unlocked, your secrets are in Chummy's memory, so it doesn't protect you from programs running as you. An old
        copy of the file can't be told from the current one without the keychain.
      </p>
    </div>
    <div class="notice warn">
      <Icon name="alert" size={16} />
      <span>
        <b>There's no way to recover a forgotten password.</b> Without it your secrets can't be opened, and you'd have to
        enter every API key and token again. Keep it in a password manager or somewhere equally safe.
      </span>
    </div>
    <form
      class="pw"
      onsubmit={(e) => {
        e.preventDefault();
        save();
      }}
    >
      <label>
        <span class="row-title">New Password</span>
        <input type="password" bind:value={password} autocomplete="new-password" disabled={busy} aria-invalid={!!problem} />
      </label>
      <label>
        <span class="row-title">Confirm Password</span>
        <input type="password" bind:value={confirm} autocomplete="new-password" disabled={busy} aria-invalid={mismatch} />
      </label>
      {#if problem}
        <p class="small bad">{problem}</p>
      {:else if mismatch}
        <p class="small bad">The passwords don't match.</p>
      {:else if password && password === confirm}
        <p class="small ok-text"><Icon name="check" size={13} /> Strong enough.</p>
      {:else}
        <p class="faint xs">At least 12 characters, and hard to guess.</p>
      {/if}
    </form>
  {/if}

  {#if error}
    <div class="notice danger" role="alert"><Icon name="x-circle" size={16} /><span>{error}</span></div>
  {/if}
  <div class="actions">
    {#if done}<span class="small ok-text"><Icon name="check" size={13} /> {done}</span>{/if}
    <span class="spacer"></span>
    <Button variant="primary" disabled={!canSave} onclick={save}>
      {busy ? "Saving…" : changingPassword ? "Change password" : "Save"}
    </Button>
  </div>
  <p class="faint xs">
    Saving moves every secret to the new place, checks it's all there, then removes it from the old one. If anything
    goes wrong, nothing changes.
  </p>
</div>

<style>
  .intro {
    margin: 0 0 var(--space-3);
  }
  .now {
    display: block;
    color: var(--text-faint);
  }
  .notice {
    margin-bottom: var(--space-3);
  }
  .kinds {
    display: grid;
    grid-template-columns: repeat(3, 1fr);
    gap: var(--space-2);
    margin: var(--space-2) 0 var(--space-3);
  }
  .kind {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    padding: var(--space-2) var(--space-3);
    border-radius: var(--radius-md);
    border: 1px solid var(--border);
    background: var(--surface-2);
    color: var(--text);
    text-align: left;
    cursor: pointer;
  }
  .kind.on {
    border-color: var(--accent);
    background: var(--accent-soft);
  }
  .kind .row-title {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-1);
  }
  .dot {
    flex: none;
    width: 12px;
    height: 12px;
    border-radius: 50%;
    border: 2px solid var(--border-strong, var(--border));
  }
  .kind.on .dot {
    border-color: var(--accent);
    background: radial-gradient(circle, var(--accent) 45%, transparent 50%);
  }
  .tag {
    padding: 0 6px;
    border-radius: 999px;
    background: var(--surface);
    color: var(--text-faint);
    font-size: var(--text-xs);
    font-weight: 500;
  }
  .tag.current {
    color: var(--ok);
  }
  .about {
    padding: var(--space-3);
    border-radius: var(--radius-md);
    background: var(--surface-2);
    color: var(--text-muted);
    font-size: var(--text-sm);
    margin-bottom: var(--space-3);
  }
  .about p + p {
    margin-top: var(--space-2);
  }
  .pw {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: var(--space-2) var(--space-3);
    margin-bottom: var(--space-2);
  }
  .pw label {
    display: grid;
    gap: var(--space-1);
  }
  .pw p {
    grid-column: 1 / -1;
    margin: 0;
  }
  .bad {
    color: var(--danger);
  }
  .actions {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    margin-top: var(--space-2);
  }
  .spacer {
    flex: 1;
  }
  .mono {
    font-family: var(--font-mono);
  }
</style>
