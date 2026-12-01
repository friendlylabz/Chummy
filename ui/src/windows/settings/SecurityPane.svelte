<script lang="ts">
  import { onMount } from "svelte";
  import { commands, type AppInfo } from "$lib/ipc";
  import { settings } from "$lib/stores/settings.svelte";
  import Toggle from "$lib/components/Toggle.svelte";
  import Button from "$lib/components/Button.svelte";
  import Icon from "$lib/components/Icon.svelte";
  import SecretsSection from "./SecretsSection.svelte";

  let { gotoSandbox }: { gotoSandbox: () => void } = $props();

  const perms = $derived(settings.current.permissions);

  let info = $state<AppInfo | null>(null);

  onMount(async () => {
    info = await commands.appInfo();
  });
</script>


<h1>Security and Privacy</h1>
<p class="pane-sub">
  Everything beyond the workspace folder is off until you turn it on. Turning something on asks you to confirm.
</p>

<div class="section-label">Permissions</div>
<div class="card rows">
  <div class="row">
    <div>
      <div class="row-title">Internet access</div>
      <div class="row-sub">The app-wide switch. A tool goes online only if this is on, the tool's Internet switch is on for the agent (Agents), and the loop block doesn't turn the internet off.</div>
    </div>
    <Toggle checked={perms.network} label="Internet access" onchange={(v) => commands.setPermission("network", v)} />
  </div>
  <div class="row">
    <div>
      <div class="row-title">Tools</div>
      <div class="row-sub">The app-wide switch. A tool runs only if this is on, the tool is on for the agent (Agents), and the loop block doesn't switch it off. Tools stay locked to the agent's workspace.</div>
    </div>
    <Toggle checked={perms.tools} label="Tools" onchange={(v) => commands.setPermission("tools", v)} />
  </div>
  <div class="row">
    <div>
      <div class="row-title">Ask before tools go online</div>
      <div class="row-sub">
        Every call to a tool that can use the internet waits for your OK in chat, so a web page can't quietly talk an
        agent into sending your files somewhere. Scheduled jobs wait too.
      </div>
    </div>
    <Toggle
      checked={perms.confirm_online_tools}
      label="Ask before tools go online"
      onchange={(v) => commands.setPermission("confirm_online_tools", v)}
    />
  </div>
</div>
<p class="faint xs where">
  Where tool calls run (the sandbox) is chosen in
  <button type="button" class="link" onclick={gotoSandbox}>Tools</button>.
</p>

<SecretsSection />

<div class="section-label">Chummy folder</div>
<div class="card card-pad">
  <p class="muted small" style="margin: 0 0 var(--space-3)">
    Settings, saved loops, chat history, run logs, tools, downloaded models and the local engine live here. Agents can
    never see it, and it can never be an agent's workspace. API keys and the log key are only ever here encrypted, in
    <span class="mono">secrets.vault</span>, or not here at all (see Secrets above).
  </p>
  <div class="mono small path" data-selectable>{info?.data_dir}</div>
  {#if info}
    <p class="small lock" class:warn-text={!info.data_dir_locked || info.data_dir_maybe_shared}>
      <Icon name={info.data_dir_locked && !info.data_dir_maybe_shared ? "shield" : "alert"} size={14} />
      {#if info.data_dir_maybe_shared}
        On Windows Chummy doesn't change a folder's permissions, so other people with an account on this computer
        may be able to see or change your settings, chats and logs here (run logs stay encrypted). Chummy's default
        folder, inside your user profile, is private to you.
      {:else if info.data_dir_locked}
        Only you can open it: Chummy keeps the folder and everything in it private to your user account (folders 700,
        files 600 on macOS and Linux) and checks again every time it starts.
      {:else}
        Other users on this computer may be able to open it. Chummy couldn't make it private.
      {/if}
    </p>
  {/if}
  <p class="faint xs">
    {#if info?.data_dir_custom}This isn't the default folder: Chummy was started with <span class="mono">--data-dir</span>.{/if}
    To use another folder (a portable copy, another disk, a second profile), start Chummy with
    <span class="mono">--data-dir &lt;folder&gt;</span>. The folder must be empty, new, or another Chummy folder.
  </p>
  <div class="actions"><Button icon="external" onclick={() => commands.revealDataDir()}>Open folder</Button></div>
</div>

<p class="faint xs" style="margin-top: var(--space-4)">
  Model connections in Models are made by Chummy itself and work regardless of these switches.
</p>

<style>
  .path {
    word-break: break-all;
  }
  .lock {
    display: flex;
    gap: var(--space-2);
    align-items: flex-start;
    margin: var(--space-3) 0 var(--space-2);
  }
  .lock :global(svg) {
    flex: none;
    margin-top: 2px;
    color: var(--ok);
  }
  .warn-text :global(svg) {
    color: var(--warn);
  }
  .link {
    padding: 0;
    border: none;
    background: none;
    color: var(--accent);
    font: inherit;
    cursor: pointer;
    text-decoration: underline;
  }
  .where {
    margin: var(--space-2) 0 0;
  }
</style>
