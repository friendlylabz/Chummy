<script lang="ts">
  /**
   * An agent's run limits: the most steps, model calls and tool calls one
   * run may make (loops have none of their own). Empty boxes use the
   * defaults, and -1 is no limit. A run that reaches one stops and says so.
   *
   * For a template agent (one being created) nothing is saved here: the
   * limits are kept in `value` and saved when the agent is created.
   */
  import { commands, DEFAULT_LIMITS, errorText, LIMIT_MAX, UNLIMITED, type Agent, type AgentLimits } from "$lib/ipc";
  import Button from "$lib/components/Button.svelte";
  import Icon from "$lib/components/Icon.svelte";

  let {
    agent,
    template = false,
    value = $bindable({}),
  }: { agent: Agent; template?: boolean; value?: AgentLimits } = $props();

  type Key = keyof AgentLimits;
  const rows: { key: Key; label: string; what: string }[] = [
    { key: "max_llm_calls", label: "Model calls per run", what: "model calls" },
    { key: "max_tool_calls", label: "Tool calls per run", what: "tool calls" },
    { key: "max_steps", label: "Steps per run", what: "steps" },
  ];

  // What's being edited (as typed), and what's saved; reset when another
  // agent is shown.
  let shownFor = $state<string | null>(null);
  let text = $state<Record<Key, string>>({ max_steps: "", max_llm_calls: "", max_tool_calls: "" });
  let saved = $state("");
  let error = $state("");
  let notice = $state("");
  let busy = $state(false);

  $effect.pre(() => {
    if (agent.id === shownFor) return;
    shownFor = agent.id;
    const start = (template ? value : agent.limits) ?? {};
    text = {
      max_steps: String(start.max_steps ?? ""),
      max_llm_calls: String(start.max_llm_calls ?? ""),
      max_tool_calls: String(start.max_tool_calls ?? ""),
    };
    saved = key(start);
    notice = "";
    error = "";
  });

  /** A box's number, null when empty, NaN when not a valid limit. */
  function read(k: Key): number | null {
    const t = text[k].trim().replace(/[ ,_]/g, "");
    if (!t) return null;
    const n = Number(t);
    return Number.isInteger(n) && (n === UNLIMITED || (n >= 1 && n <= LIMIT_MAX)) ? n : NaN;
  }
  const limits = $derived.by(() => {
    const out: AgentLimits = {};
    for (const { key } of rows) {
      const n = read(key);
      if (n !== null && !Number.isNaN(n)) out[key] = n;
    }
    return out;
  });
  const bad = $derived(rows.some(({ key }) => Number.isNaN(read(key))));
  /** The same limits give the same key, whatever order they're in. */
  function key(l: AgentLimits): string {
    return JSON.stringify(rows.map(({ key }) => l[key] ?? null));
  }
  const dirty = $derived(!template && key(limits) !== saved);

  function typed(k: Key, v: string) {
    text = { ...text, [k]: v };
    if (template) {
      const n = read(k);
      const next = { ...value };
      if (n === null || Number.isNaN(n)) delete next[k];
      else next[k] = n;
      value = next;
    }
  }

  async function save() {
    busy = true;
    error = "";
    notice = "";
    try {
      await commands.setAgentLimits(agent.id, limits);
      saved = key(limits);
      notice = "Saved. The agent's next run uses these.";
    } catch (e) {
      error = errorText(e);
    } finally {
      busy = false;
    }
  }
</script>

<div class="card card-pad">
  <div class="section-title"><Icon name="gauge" size={16} /> Limits for {agent.name.trim() || "this agent"}</div>
  <p class="explain">
    The most one run of this agent may do before it stops, whatever its loop. Leave a box empty for the default, or
    enter -1 for no limit. A run that reaches one stops and says so.
  </p>

  {#each rows as r (r.key)}
    {@const n = read(r.key)}
    <div class="field">
      <label for={`lim-${r.key}`}>{r.label}</label>
      <input
        id={`lim-${r.key}`}
        class="input"
        style="width: 120px"
        inputmode="numeric"
        value={text[r.key]}
        oninput={(e) => typed(r.key, (e.currentTarget as HTMLInputElement).value)}
        placeholder={String(DEFAULT_LIMITS[r.key])}
        aria-invalid={Number.isNaN(n)}
      />
      <span class="hint">
        {#if Number.isNaN(n)}A whole number from 1 up, or -1 for no limit.
        {:else if n === UNLIMITED}No limit: only you stopping it ends a run that never finishes.
        {:else if n === null}The default: {DEFAULT_LIMITS[r.key].toLocaleString()} {r.what}.
        {:else}The default is {DEFAULT_LIMITS[r.key].toLocaleString()}.{/if}
      </span>
    </div>
  {/each}

  {#if error}<div class="notice danger"><Icon name="x-circle" size={16} /><span>{error}</span></div>{/if}
  {#if notice && !dirty}<div class="notice"><Icon name="check" size={16} /><span>{notice}</span></div>{/if}

  <div class="actions">
    <span class="spacer"></span>
    <Button
      variant="ghost"
      onclick={() => rows.forEach(({ key }) => typed(key, ""))}
      disabled={busy || rows.every(({ key }) => !text[key].trim())}>Use the defaults</Button
    >
    {#if template}
      <span class="faint xs">Saved when you create the agent.</span>
    {:else}
      <Button variant="primary" onclick={save} disabled={busy || bad || !dirty}>Save</Button>
    {/if}
  </div>
</div>

<style>
  .section-title {
    display: flex;
    gap: var(--space-2);
    align-items: center;
    font-weight: 600;
  }
  .explain {
    margin: var(--space-2) 0 var(--space-4);
    color: var(--text-muted);
    font-size: var(--text-sm);
  }
  .actions {
    display: flex;
    gap: var(--space-2);
    align-items: center;
    margin-top: var(--space-4);
  }
  .spacer {
    flex: 1;
  }
  .notice {
    margin-top: var(--space-3);
  }
</style>
