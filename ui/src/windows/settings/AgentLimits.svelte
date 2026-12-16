<script lang="ts">
  /**
   * An agent's own run limits: the most model calls and tool calls one run
   * may make, in place of its loop's (which are the default). A run that
   * reaches one stops and says so.
   *
   * For a template agent (one being created) nothing is saved here: the
   * limits are kept in `value` and saved when the agent is created.
   */
  import { AGENT_LIMIT_MAX, commands, errorText, type Agent, type AgentLimits } from "$lib/ipc";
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
  ];

  // What's being edited (as typed), and what's saved; reset when another
  // agent (or loop) is shown.
  let shownFor = $state("");
  let text = $state<Record<Key, string>>({ max_llm_calls: "", max_tool_calls: "" });
  let saved = $state("{}");
  let loopLimits = $state<Record<Key, number> | null>(null);
  let error = $state("");
  let notice = $state("");
  let busy = $state(false);

  $effect.pre(() => {
    const key = `${agent.id}:${agent.loop_id}`;
    if (key === shownFor) return;
    const sameAgent = shownFor.split(":")[0] === agent.id && shownFor !== "";
    shownFor = key;
    if (!sameAgent) {
      const start = (template ? value : agent.limits) ?? {};
      text = { max_llm_calls: String(start.max_llm_calls ?? ""), max_tool_calls: String(start.max_tool_calls ?? "") };
      saved = JSON.stringify(start);
      notice = "";
      error = "";
    }
    loopLimits = null;
    const id = agent.loop_id;
    if (id) {
      commands
        .loadLoop(id)
        .then((l) => {
          if (agent.loop_id === id) {
            loopLimits = { max_llm_calls: l.limits.max_llm_calls, max_tool_calls: l.limits.max_tool_calls ?? 20 };
          }
        })
        .catch(() => {});
    }
  });

  /** A box's number, null when empty, NaN when not a valid limit. */
  function read(k: Key): number | null {
    const t = text[k].trim().replace(/[ ,_]/g, "");
    if (!t) return null;
    const n = Number(t);
    return Number.isInteger(n) && n >= 1 && n <= AGENT_LIMIT_MAX ? n : NaN;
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
  const dirty = $derived(!template && JSON.stringify(limits) !== saved);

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
      saved = JSON.stringify(limits);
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
    The most one run may do before it stops, for this agent only. Leave a box empty to use its loop's limit (set in the loop
    editor). A run that reaches one stops and says so.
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
        placeholder={loopLimits ? String(loopLimits[r.key]) : "Loop's"}
        aria-invalid={Number.isNaN(n)}
      />
      <span class="hint">
        {#if Number.isNaN(n)}A whole number from 1 to {AGENT_LIMIT_MAX.toLocaleString()}.
        {:else if n === null}{loopLimits ? `The loop's: ${loopLimits[r.key].toLocaleString()} ${r.what}.` : "The loop's limit."}
        {:else if loopLimits}The loop's is {loopLimits[r.key].toLocaleString()}.{/if}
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
      disabled={busy || rows.every(({ key }) => !text[key].trim())}>Use the loop's</Button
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
