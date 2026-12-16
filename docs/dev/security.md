# Security and threat model

Chummy is for people who use AI on their own laptops and desktops, many of
whom won't read a settings page closely. So the defaults have to be safe,
the risky switches have to explain themselves, and a mistake should cost as
little as possible. This file is the threat model, what protects against
each threat, where each protection lives in the code, the sandboxes tools
run in, and the notes from every security audit and pass. Ideas not built
yet are in the [roadmap](roadmap.md).

## What Chummy protects against

| Threat | Protection |
|--------|------------|
| **The model** doing something you didn't intend, because it's small and confused, or because something it read told it to (*prompt injection*: a web page, a file dropped into a watched folder, a document). | Each agent is jailed to one folder you chose. Tools and internet access are off until you turn them on. Tools only run as WebAssembly. Tools that can go online ask you first by default. Loops can only narrow what an agent may do. |
| **Files and loops from elsewhere**: an imported loop, loop configuration or job, a tool, a model download. | Loop and job files are strict and size-limited. A loop that isn't on the signed list of trusted loops gets a **review** (a scan of everything it can do) before it can be imported, run or opened, and imported loop settings are reviewed the same way. Imported jobs arrive switched off. Tools can't be installed from files (only the built-in suite). Model weights must be safetensors, and code from model repos is never run. |
| **Other programs and people on the network.** | Nothing listens on the network. The built-in engine listens on 127.0.0.1 only, behind a random 192-bit token. Model servers on the internet must use https. |
| **Mistakes by the person using it.** | Whole drives, your home folder, system and hidden settings folders and Chummy's own folder can never be a workspace. Personal and busy folders get a warning. Every switch that widens access asks first and says what it means. Chummy can't hide in the background unless you choose that. |

Out of scope: malware already running as you. It can read your files and
Chummy's folder directly, and change Chummy's settings file. The OS account
is the boundary (see *Known risks*).

## The rules

- **Rust decides.** Every permission check, path check and confirmation
  happens in Rust. The UI never sends a workspace path; it holds a one-time
  token for a folder Rust showed and confirmed.
- **Off until you say so.** Tools, internet access, each tool, and each
  tool's internet access start off. Turning any of them on, or turning
  **Ask before tools go online** off, shows a native confirmation.
- **Loops narrow, never widen.** A loop chooses which tools each model block
  offers and can ask for more confirmation. It can't turn on a tool,
  internet access, or skip a confirmation the app requires. A job runs as an
  agent and can't do anything that agent can't.
- **No scripts outside the sandbox.** Every block is text handling, a model
  call, or file work inside the agent's folder. The only code a loop runs is
  a tool, and tools only run as WebAssembly (CPython for WASI under
  Wasmtime): no sockets, no files outside the agent's folder, memory and time
  limits, and web requests only through Chummy's checks.
- **One way to ask you.** Questions and tool approvals from chats, test runs
  and jobs all go through one broker in Rust. Only Chummy's windows can
  answer, and answers are checked: an approval takes only Allow or Don't
  allow, and a question takes only text, up to 20,000 characters. Question ids
  are 128-bit random values.
- **Visible while running.** The tray icon is always there while Chummy
  runs. Closing the main window asks whether to quit (stopping every run) or
  keep running in the tray. Chummy doesn't start at login.

## Security features in the code

A short map of the protections and where they live in the code.

| Protection | What it does | Where |
|---|---|---|
| **Folder jail** | Each agent sees one folder the user picked and confirmed in a native dialog. Whole drives, the home folder, system and hidden settings folders and Chummy's own folder are always refused. File access goes through a `cap-std` handle, so symlinks, `..` and junctions can't escape. | `crates/sandbox` (`protected.rs`, `jail.rs`, `workspace.rs`); `commands/agents.rs` hands the UI a one-time token, never a path. |
| **Off by default** | Tools, internet access, each tool and each tool's internet access start off. Turning one on shows a native confirmation from Rust. | `commands/agents.rs`, `commands/tools.rs`, `dialogs.rs` |
| **Every level must agree** | A tool runs only if it's on app-wide, for the agent and in the block; going online also needs the app's, the tool's, the agent's and the block's switch. Loops can only narrow this. | `crates/runner` (`AgentHost::tools`, `net_policy`), `crates/flow` (`ToolSwitches`) |
| **Sandboxed tools only** | Tools are Python and run only in a sandbox backend: Native (CPython for WASI under Wasmtime, with memory and time limits), Container (locked-down Docker/Podman, approved image ID, no network unless Run shell command's Internet switch is on) or OpenShell. There is no unsandboxed mode and no script block. | `crates/tools/src/sandbox/`, [Sandboxes](#sandboxes-where-tools-run) |
| **Web access through Chummy** | Tools have no network of their own. Requests go through `NetPolicy`: no private addresses, DNS pinned, redirects re-checked, size caps. The one exception, said in its confirmation: a tool that `needs = ["direct-network"]` (Run shell command) gets the container engine's ordinary network when its Internet switch is on, in the Container sandbox only. | `crates/tools/src/net.rs`, [The shell's network](#the-shells-network) |
| **Risky tools ask** | Tools marked `risky` (e.g. `run_command`, `run_shell`) show "Potentially unsafe", confirm when switched on and can ask before each use. | tool headers, `commands/tools.rs`, `AskBroker` |
| **One way to ask** | Questions, tool approvals and budget asks from chats, tests and jobs all go through one broker; answers are checked. | `crates/scheduler/src/asks.rs`, `commands/asks.rs` |
| **Secrets vault** | API keys, tokens and Chummy's own keys are never on disk in the clear: in an encrypted vault opened with a master key in the OS keychain (default), a password, or each in the keychain. An older vault put back is refused. URLs with credentials are refused; plain `http://` to a public host warns and asks. | `crates/store/src/vault.rs`, `access.rs`, `crates/llm/src/config.rs`, `commands/secrets.rs` |
| **Encrypted run logs** | Run logs are sealed line by line (XChaCha20-Poly1305); the key can be exported in a passphrase-locked file (Argon2id). | `crates/log/src/crypt.rs` |
| **Your model, your call** | Chummy never calls a model outside a loop unless that connection's **Use model within app** is on (off by default). | `src-tauri/src/in_app.rs` |
| **Per-window permissions** | Each window may call only the commands it needs. | `src-tauri/capabilities/*.json` |
| **Private data folder** | The Chummy folder is made private to the user (700/600 on macOS and Linux) at every start. | `crates/store` |
| **Strict files** | Loop, job and config files are strict (`deny_unknown_fields`), versioned and size-limited; imported jobs arrive switched off. | `crates/flow/src/format.rs`, `validate.rs`, `crates/scheduler` |
| **Paused runs only from Chummy** | A paused chat run is sealed (XChaCha20-Poly1305) with a fresh key per pause kept only with the secrets, bound to its agent and chat, and taken (key deleted) when resumed. No file Chummy didn't seal, no older copy and no other chat's file can be resumed; files that don't open are deleted. | `crates/store/src/paused.rs`, `crates/session/src/paused.rs` |
| **Loop review and trusted loops** | Only loops on the trusted list run or open in the editor: built-in templates (hashed at build time), loops saved from trusted ones, and loops the user reviewed and trusted. Anything else (an import, a file copied into the folder, imported loop settings) gets a scan and the Review window first. The list carries an HMAC keyed in the keychain. | `crates/flow/src/review.rs`, `crates/flow/build.rs`, `src-tauri/src/trust.rs`, `commands/review.rs`, `ui/src/windows/review/` |

When a change touches permissions, secrets or untrusted content, think
through both levels (app and agent) and the block override, and add a note
to this file.

## Sandboxes: where tools run

Chummy's loops, model calls and permission checks always run in Chummy
itself. The one piece of user-defined code a loop can start is a **tool call**,
and the sandbox decides where that runs. There's one sandbox for the whole
app, chosen in **Settings → Tools → Sandbox** (it was in Security and Privacy
until v0.1.9). The default is **Native**.

| Sandbox | What runs a tool call | Real programs | Needs |
|---|---|---|---|
| **Native** (default) | CPython 3.14 for WebAssembly under Wasmtime, built into Chummy | no | nothing (the WebAssembly Python comes with Chummy) |
| **Container** | a locked-down Docker or Podman container: fresh per call, or kept for a run or per agent's folder | yes, whatever the image has | Docker or Podman already installed and running |
| **OpenShell** | an NVIDIA OpenShell sandbox, kept per workspace | yes, whatever its image has | the `openshell` program and a working OpenShell gateway |

Chummy never installs Docker, Podman or OpenShell, and never suggests one on
its own. Switching to Container or OpenShell asks you natively; switching back
to Native never asks.

### What's the same in every sandbox

- The tool sees **only the agent's workspace** and its own files, read-only.
  Nothing else on the computer.
- The tool has **no network of its own**. `chummy.http` sends requests to
  Chummy over the tool's stdin/stdout, and Chummy decides each one with the
  same checks everywhere: the Internet switch in Security and Privacy, the
  tool's and the agent's switches, the block's switch, "ask before tools go
  online", and no addresses on this computer or the local network. (One
  exception, Run shell command in the Container sandbox: see
  [The shell's network](#the-shells-network).)
- The tool gets **no host environment variables**, only what Chummy passes
  (`TZ`).
- Tools keep **one format** (a PEP 723 Python file, see [File formats → Tools](file-formats.md#tools)) and
  are always installed and described with the WebAssembly Python, whichever
  sandbox later runs them.

### Which tools a sandbox can run

A tool says what it needs in its header:

- `needs = ["programs"]`: it starts other programs, so it only works in
  Container or OpenShell (the built-in `run_shell` is one).
- `needs = ["direct-network"]` (with `programs` and `network = true`): the
  programs it starts need a network of their own. See
  [The shell's network](#the-shells-network).
- `requires-python`: the sandbox's Python must satisfy it (the built-ins need
  3.14 or newer, so a container image needs Python 3.14+).

Settings → Tools and each agent's tool switchboard **grey out** tools the current
sandbox can't run, with the reason. They're never offered to the model (a
block can't turn them on either). A greyed tool can still be switched off,
but not on. If the sandbox isn't ready (Docker isn't running, no image yet,
OpenShell's gateway is unreachable), no tools are offered until a check
passes. Container and OpenShell are checked at start-up, whenever their
settings change, and with **Check again**.

### Native

The original sandbox: see [File formats → Tools → The sandbox](file-formats.md#the-sandbox). Each call is a
fresh WebAssembly instance with `/workspace`, `/tool`, `/lib` and `/chummy`
preopened; WASI has no sockets and no way to start processes.

### Container

**How long a container lives** is the **Persistence** setting
(`sandbox.container.persistence`):

| Persistence | Container | Removed |
|---|---|---|
| **Don't persist** (`none`, the default) | a fresh `docker run --rm -i` for each call, `HOME` in its `/tmp` | when the call ends |
| **Persist within run** (`run`) | one per run and folder, `docker run -d --init --rm` at the run's first call; each call is `docker exec -i` in it | when the run ends: finishes, fails, is stopped or is paused (a resumed run starts a new one) |
| **Persist while app is running** (`app`) | one per folder, shared by its runs (and by agents sharing the folder) | when Chummy quits, or the sandbox's settings change |

A run knows its end because each run's tool host has a key unique to the
run (`AgentHost::run_key`), passed with every call (`SandboxCall::run`);
when the host is dropped at the end of the run it calls the sandbox's
`end_run`, which removes that run's containers (labelled
`com.friendlylabz.chummy.run=<hash>`). Kept containers start calls quicker
(about 90 ms instead of 180 ms, measured). What keeping one means:

- **Only the workspace is writable** (plus `/tmp`, in memory, which lasts
  as long as the container). In a kept container `HOME` is `.chummy-home`
  in the workspace, so what programs keep in it (git settings, `pip install
  --user`, `cargo install`, npm with its prefix there, caches) stays between
  calls, and survives the container and Chummy quitting. That folder holds
  a `.gitignore` of `*`, so git ignores it. System packages can't be
  installed (the root is read-only): they belong in the image.
- **Nothing a call starts outlives it.** The runner makes the call its own
  process group and stops what's left of it when the call ends; a call past
  its time limit has its process group killed (the container stays).
  Leftovers from a previous call can't act later, except through files in
  the workspace, which was already true.
- **Offline and online calls never share a container**: a call with a
  direct network (below) runs in a second container for the same folder.
- **Settings changes replace containers**: a container's name carries a
  hash of the folder (and of the run, for a run's) and of everything it was
  started with (image ID, limits, user, mounts); a call finds and removes
  the folder's containers started with other settings. Changing any
  container setting (Persistence included) or leaving the Container sandbox
  removes the old sandbox's containers, and quitting Chummy removes every
  container labelled `com.friendlylabz.chummy=workspace` (run containers
  too, so a crash's leftovers go then). With **Persist while app is
  running**, agents sharing a folder share its container.
- Calls without a workspace (reading a tool's description), and calls that
  aren't part of a run, always get a fresh `docker run --rm -i`.

Every container has:

- `--network none` (except a `direct-network` container, below),
  `--read-only` root filesystem and a 256 MB `/tmp`;
- `--cap-drop ALL`, `--security-opt no-new-privileges`, `--ipc none`,
  `--pids-limit 256`, memory and CPU limits (Settings), `--log-driver none`
  (the engine keeps no copy of the tool's output);
- exactly three mounts: the workspace at `/workspace` (read/write), the
  installed tools at `/tools` (a fresh container: just its tool, at `/tool`)
  and Chummy's runner at `/chummy` (both read-only). The Docker socket is
  never mounted;
- with Docker on Linux and macOS, the workspace owner's user and group
  instead of root, so files the tool writes belong to you. Rootless Podman
  maps the container's root to you already;
- `--pull never` and the **approved image ID**. You choose an image name
  (default `python:3.14-slim`) and either **Download image** (`docker pull`)
  or **Use the copy on this computer**; both ask natively and record the
  image's ID. Calls run that ID, so if the name later points to a different
  image nothing changes until you approve again. Changing the name or the
  engine clears the approval.

Tested with real Docker: for each choice, what's kept (a fresh `/tmp` and
`HOME` per call by default; a run's calls sharing one container and another
run getting its own; the end of a run removing its container only; the
app-long container outliving runs), a background process gone after its
call, a timed-out call's processes gone with the container still working,
offline and online containers side by side, new limits replacing a folder's
containers, and closing removing them.

### OpenShell

Chummy drives the `openshell` program (the same commands you'd type: `sandbox
create`, `upload`, `exec`, `download`, `delete`), so it works with whatever
gateway your OpenShell is set up for.

- **Policy.** Chummy's sandboxes are created with its own policy: Landlock
  required (`hard_requirement`), the unprivileged `sandbox` user, only
  `/usr`, `/lib` and `/etc` readable, only `/sandbox` and `/tmp` writable, and
  **no network policies at all**, so nothing inside can connect anywhere.
- **One sandbox per workspace**, named from a hash of the workspace's
  location (two agents never share one), kept between calls because creating
  one takes a while. **Remove them** in Settings deletes them all; Chummy makes
  new ones when needed.
- **The workspace is copied in and out.** OpenShell can't mount a folder, so
  for each call Chummy copies the workspace (through the agent's jail, links
  left out) into `/sandbox/<call id>/workspace`, runs the tool there, copies
  the result back and removes the call folder. Bringing changes back:
  - new and changed files are written and files the tool deleted are deleted,
    **only where the workspace still matches what was copied in**; if you (or
    another chat) changed a file during the call, your version is kept and
    the tool's log says so;
  - links and special files that come back are ignored;
  - changes come back only from a call that finished; a call that crashed or
    timed out changes nothing;
  - workspaces over 20,000 files or 512 MB can't be copied (the tool reports
    it), so OpenShell suits small project folders best.
- Because one sandbox serves one workspace for many calls, a tool could leave
  something in `/tmp` that a later call in the same workspace sees. It never
  reaches another agent's sandbox.

The OpenShell backend is tested against a stand-in for the `openshell`
program (`crates/tools/tests/fake_openshell.py`), built from the real CLI's
argument definitions. It hasn't been run against a real OpenShell gateway yet.

### The programs Chummy starts

For Container and OpenShell, Chummy itself starts `docker`/`podman`/`openshell`
outside any sandbox, to create the sandbox. Chummy finds them on `PATH` and in
the usual install places. You can point it at one with **Choose…**, which only
works through a native file picker (a window can't type a path in), refuses
files inside any agent's workspace or the Chummy folder (a tool could replace
those), and asks you to confirm. Chummy passes these programs only the
environment variables they need (`PATH`, `HOME`, `DOCKER_HOST`, proxies and
the like).

### Adding a sandbox

`crates/tools/src/sandbox/`: implement `SandboxBackend` (`kind`, `check`,
`call`), add a `SandboxKind` variant and its options to `SandboxSettings`, and
build it in `AppState::build_sandbox`. Process-based backends can reuse
`process::run`, which speaks the tool line protocol over a child's
stdin/stdout, and `sync` if they need to copy the workspace.


## Audit, pass 5

Every IPC command, capability file, and the scheduler, runner and engine
paths were reviewed, with a focus on what a light AI user could get wrong
without noticing.

### Fixed

1. **Online tools ran without asking once allowed.** A model that read a
   malicious page could use a web tool to send your files somewhere (for
   example in a URL), including in unattended jobs. Now every call to a tool
   that can go online waits for your OK by default, in chats and in jobs.
   Turning that off asks for confirmation and explains why it matters. Any
   tool can also be set to **Ask first** for an agent, and a Run tool block
   can ask for every call.
2. **Approvals could hide what a tool would do.** Argument values were cut
   at 300 characters, so a long URL could hide its end. Text-direction and
   other invisible characters could also make an argument read differently
   from what it is. Now values are shown up to 2,000 characters with an
   explicit "N more characters not shown", control and direction characters
   appear as visible codes, and **Show the exact arguments** shows the raw
   JSON.
3. **Plain http to the internet.** A model server address like
   `http://api.example.com` sent API keys and conversations unencrypted.
   Plain http is now only accepted for this computer and the local network
   (loopback and private addresses, `.local` and single-word host names), and
   addresses with a user name or key in them are refused. *(Changed after
   pass 8: plain http elsewhere is allowed again, for servers behind a VPN
   without a usable certificate, but saving such an address shows a warning
   in the form and a native confirmation naming the risk, and the choice is
   written to the system log.)* The same check
   runs before **Test connection** and model listing, which send the stored
   key.
4. **Two copies of Chummy could run at once** (for example, without a
   session bus on Linux, where the single-instance check fails). They would
   run the same jobs twice and race on the same files. A second launch now
   hands over to the first, and an OS file lock on the Chummy folder stops it
   if that fails.
5. **The built-in engine's port could be taken.** Chummy picked a free port,
   released it, and passed it to the engine. Another local program could
   take the port in between and receive the engine's token and your
   prompts. The engine now binds port 0 itself and reports the port it got.
6. **Whole personal folders as workspaces.** Giving an agent your entire
   Documents folder was one click away. Choosing Documents, Desktop,
   Downloads, Pictures, Music, Videos, a synced cloud folder, a git
   repository, or a folder with over 500 files now shows a warning that
   suggests a new folder just for the agent.
7. **Windows had more API access than they use.** Every window had
   `core:default` (window, webview, menu, tray, path and app APIs), but the
   UI only listens to events. Windows now get only event listening, plus
   their own commands.
8. **Content security policy.** Tightened so objects, frames, workers,
   `<base>` and form submissions are all blocked. (Pass 5 also froze
   JavaScript prototypes; pass 6 removed that because it stopped the loop
   editor's graph library from loading. The CSP, which allows only
   Chummy's own scripts, is the protection that matters here.)
9. **Notifications could show private text on a locked screen.** They now
   only say who is asking ("Morning digest has a question for you") or which
   job finished, never the question or reply.
10. **Crashes on non-English error text.** Two error messages were
    capitalized by byte slicing, which panics on a non-ASCII first letter.
11. **A stop could be recorded as a failure.** Stopping a run that was
    waiting for an answer could record it as failed ("question withdrawn").
    It's now recorded as stopped.

### Checked, no change needed

- The built-in engine listens on 127.0.0.1 only. It takes a 192-bit token
  from the OS random source, passed in its environment (not its command
  line), and runs offline (`HF_HUB_OFFLINE`).
- Model downloads: weights must be safetensors and `trust_remote_code` is
  never set. Downloads are checksummed and resumed safely.
- Tools: no sockets in the sandbox, so every web request goes through
  Chummy. Requests to local, private and link-local addresses are refused
  after DNS resolution. Connections are pinned to the checked addresses,
  each redirect is checked again, and responses are capped at 2 MB.
- The folder jail: all file access goes through `cap-std`, so symlinks and
  `..` can't escape. FIFOs and devices aren't read, and Windows device names
  are refused. Folder triggers poll only through the jail.
- Job files are strict (unknown fields refused), size-limited, and checked
  for paths outside the agent's folder. Imported jobs arrive switched off.
  An agent or loop the job names that doesn't exist here is replaced (by
  your first agent, or the agent's own loop) for you to review.
- The scheduler caps repeating jobs at one run per 5 minutes and folder
  triggers at 30 runs an hour per job. It never runs a job twice at once,
  and every job can have a time limit.
- Chat replies are HTML-escaped before the light formatting is applied.
- Secrets are only in the OS keychain or encrypted in the vault (see
  [Secrets](#secrets)). The Chummy folder is private to the user (0700 on
  Unix).

## Tool switches (app, agent, block)

- **App-wide** master switches in Security and Privacy: Tools, Internet
  access, and Ask before tools go online. Nothing in a loop can get past
  them.
- Each **agent** has a switchboard: per tool, **On**, **Ask first** and
  **Internet**. A tool absent from it is off. (Since v0.1.6; before that a
  tool also had app-wide switches in Settings → Tools and the agent one
  internet switch for all its tools.)
- Loop blocks use the agent's tools; a block can only **disable** tools for
  itself (all of them, or chosen ones), never turn on one the agent has off.
  The same goes for the block's internet switch, which can only turn
  internet off. A loop downloaded from someone
  else therefore can't give itself more than the agent allows. (Until
  v0.1.1 a block could also turn a tool on; old loops that did now just
  use the agent's setting.)
- The built-in loops only give tools to the blocks that do the work; checks,
  plans and notes have tools off.
- Calls still ask first as before (tools set to ask, and online calls when
  “Ask before tools go online” is on).

### The shell's network

Run shell command (`run_shell`) starts real programs, and programs like git,
pip, npm or curl open their own connections, which can't go through
`chummy.http`. So its header says `needs = ["programs", "direct-network"]`
and `network = true`, and its **Internet** switch works differently from
every other tool's:

- It starts **off**, like every tool's Internet switch. Turning it on asks
  natively, and that confirmation says plainly what's different: Chummy
  can't check these connections, so the programs can reach **this computer
  and the local network** as well as the internet, and could send what's in
  the workspace anywhere.
- It only matters when every other level agrees too (Security and Privacy's
  Internet switch, the agent's switchboard, the block), the same
  `NetPolicy` as any tool; "Ask before tools go online" still makes each use
  wait for an OK.
- When all of that allows it, the **Container** sandbox runs that call in
  the folder's second container, started without `--network none`, on the
  engine's ordinary network (Docker's bridge, Podman's default). Everything
  else stays: read-only root, no capabilities, the same three mounts,
  limits, the approved image. Offline calls never run in it.
- **OpenShell** keeps the programs offline: its network rules allow listed
  hosts for listed programs, and Chummy doesn't write any. **Native** can't
  run programs at all.
- The tool is told which it got (`CHUMMY_NETWORK` = `direct`, `web` or
  `off`), so when a program fails for want of a network the output says why.

Tested with real Docker: with the switch on, a program in the call reached a
server on this computer through Docker's bridge; with it off, the same call
couldn't connect.

## The command tool (potentially unsafe)

`run_command` gives the model a shell-style command line, because models are
used to working that way. It is **not** a real shell and never runs anything
on your computer: it is a small shell written in Python that runs in the same
WebAssembly sandbox as every other tool, in the agent's folder (`python`
runs in the sandbox's own interpreter; `pip` can't install anything). Its
`curl` and `wget` are Python too: they go through `chummy.http`, so they only
work when its Internet switch is on (off by default, confirmed natively) and
every other level allows it, never reach this computer or the local network,
and stop at 2 MB. ssh, ping and the like aren't there. Paths outside the folder are refused, and so is deleting the
folder itself. Its commands (sed, awk, find, xargs and the rest) are Python
too, run every path they touch through the same check, and can only run
other commands of this small shell: `awk` has no `system()` or pipes, `xargs`
and `find -exec` run built-in commands only, and links can't be made.

What it *can* do is a lot of damage inside the folder in one call (`rm -rf
src`, a `python` script that rewrites every file). So it is marked
**Potentially unsafe** (`risky = true` in its header): it starts off like
every tool, switching it on shows a native confirmation that says so, and
switching it on for an agent also turns on **Ask first** for it, so
each command waits for your OK in chat until you turn that off. Keep a copy
of anything important in a folder you give an agent with this tool.

## Pass 6 changes

- **Per-agent tool and internet switches.** A tool runs only when it is on
  app-wide (Permissions and Tools), for the agent, and ticked in the block. (Since replaced by two levels with a per-block override; see Tool switches above.)
  Going online needs four switches: Permissions, the tool, the agent and the
  block ("may use the internet"). New agents start with no tools and
  offline; agents that existed before pass 6 kept what they could already
  use. Turning an agent's internet on asks first.
- **Daily token limits.** Each model connection has a daily limit (1,000,000
  tokens by default, can be turned off), so a looping agent or a scheduled
  job can't run up a large bill. When a limit is reached the block waits
  until midnight, stops the run, or asks you for more, as set in the block.
  Usage is kept in `usage.json` (31 days, counts only, no text).
- **Prompted tool calls are untrusted text.** In prompted and off modes, the
  model writes calls as text that Chummy parses. Parsed calls go through
  exactly the same checks as native ones (tool lists, the jail, internet
  switches and **Ask me**). Calls to tools the block doesn't offer are
  refused, and malformed calls are reported back to the model, never run.
- **Agent loop configuration is checked.** Per-agent block settings are
  validated against the block catalog and the whole loop is re-analyzed
  before they are saved, so an imported `chummy.loopconfig` file can't
  break a loop or add blocks. It can only change settings of blocks the
  loop already has, and it cannot turn on a tool or the internet that the
  agent or the app doesn't allow.

## Pass 7: logs

- **Run logs hold what the agent saw.** A run's log records every block's
  inputs and outputs, so it can contain your messages, model answers and
  text from files the agent read. Logs stay in the Chummy folder (private to
  you), are never sent anywhere, and are deleted after 30 days (or sooner
  past 1 GB). Values are cut to 6,000 characters each.
- **The system log holds no content.** It records what Chummy did (starts,
  settings and permission changes, runs and how they ended, jobs, tools run
  and whether they could go online, questions asked, errors) but never
  message text, file contents, tool arguments or keys.
- **Read only.** The Logs window can read and search logs but not change
  them. Run ids are checked before they're used as file names, so a log
  can't be read from outside the logs folder.

## Pass 8: encrypted logs, formatted replies

- **Run logs are encrypted by default.** Each line is sealed separately
  with XChaCha20-Poly1305 (random 192-bit nonce per line, bound to a fixed
  context string), as `enc1:<key id>:<base64>`. The 256-bit key comes from
  the OS's secure random source on first use and is kept only with the
  secrets (`log-key`, see [Secrets](#secrets)); the key id is the first 8
  bytes of its SHA-256. If the secrets can't be used, encrypted run logs simply aren't
  written: Chummy never falls back to plain text on its own.
- **Exporting the key** seals it with a key derived from a passphrase of at
  least 10 characters by Argon2id (64 MiB, 3 passes), again with
  XChaCha20-Poly1305. Importing checks the passphrase and the fingerprint,
  refuses unreasonable Argon2 settings, and asks before replacing a
  different key (logs written with the old key then can't be read here).
  Exports and imports are written to the system log.
- **Turning encryption off asks first**, and only affects new logs.
  Detail can be lowered to shortened values (500 characters), steps only (no
  text) or off; the system log's level goes down to off.
- **What it doesn't cover:** chat history and job history are still plain
  text in the Chummy folder, and anything that can use your unlocked
  keychain as you (or read Chummy's memory) can read the key.
- **Formatted replies stay inert.** Model text is escaped before any
  Markdown is applied, so it can never add HTML; links become buttons that
  Rust opens only after showing the full address and asking (web and mail
  links only). Math goes through KaTeX with `trust` off (so `\href` and
  similar are refused) and size and macro-expansion limits.

## Pass 11: context lengths

- Finding a model's context length makes a few extra read-only requests,
  only to the model connection's own address and with its own key (the
  model list, and on local servers `/props`, `/api/show` or
  `/api/v0/models/<model>`). They time out after a few seconds, so saving a
  connection never hangs; nothing they return is shown as HTML or run.
- Reported lengths are only used as numbers (capped at `u32`), and a user
  setting can lower but not raise them.

## Model use outside loops

A model connection is only called by the user's loops, unless its **Use model
within app** switch is on (off by default; `ProviderConfig::use_in_app`).
Every model call that doesn't come from a loop goes through
`Settings::in_app_model` (`src-tauri/src/in_app.rs`); today that's naming a
chat after its first reply. Those calls check the daily token limit first and
are counted in it. Test connection is an explicit user action and isn't
gated. Context-length detection reads the server's model metadata only and
makes no model calls.

## Pass 14: choosing the sandbox

Tool calls can run in Native (WebAssembly, the default), Container (Docker or
Podman) or OpenShell; the full design is in [Sandboxes](#sandboxes-where-tools-run). The
Permissions page is now **Security and Privacy**, with the sandbox choice on
it. What was checked:

- **Nothing widens without a native confirm.** Switching to Container or
  OpenShell, approving a container image (download or local copy) and
  choosing the engine's program all ask from Rust. A window can send only the
  engine, the image *name* and limits; the approved image ID and program
  paths never come from a window.
- **The program Chummy starts** runs outside any sandbox, so it can only be
  set with a native file picker and is refused inside any agent's workspace
  (where a tool could replace it) or the Chummy folder. Its environment is
  reduced to what the engine needs.
- **Containers.** Fresh per call by default, or kept for a run or while
  Chummy runs (Persistence); the folder is always the only writable place
  (a kept container's HOME is `.chummy-home` there), and nothing a call
  starts outlives it.
  `--network none`, read-only root, all capabilities dropped,
  `no-new-privileges`, `--ipc none`, process/memory/CPU limits, no engine
  logs, only the workspace (rw) and the tools and runner (ro) mounted, never
  the Docker socket, not root (Docker on Linux/macOS), `--pull never` and the
  approved image ID. Tested with real Docker: no network, no host files or
  environment, files owned by the workspace's owner, the web bridge still
  under Chummy's policy, timeouts killing the container.
- **OpenShell.** Chummy's policy: Landlock required, unprivileged user,
  system folders read-only, no network rules. The workspace copy goes both
  ways through the jail: links never travel, the tool's changes don't
  overwrite files you changed during the call, size limits apply before
  anything is written back, and only finished calls bring changes back.
- **Same network rules everywhere.** No backend gives a tool a network; web
  requests travel over the tool's stdin/stdout to Chummy's `NetPolicy`.
- **Tools a sandbox can't run are never offered**, and none are while a
  Container or OpenShell sandbox hasn't passed a check.

**The Chummy folder** (after pass 14): it's shown in Security and Privacy
(moved from About). On macOS and Linux Chummy locks it to the owner at every
start: the folder and all folders inside 700, files 600 (owner's execute bit
kept for the engine's programs), links not followed. Windows relies on the
per-user profile's ACLs (a folder given with `--data-dir` outside the profile
is not re-permissioned on Windows yet). `--data-dir <folder>` picks another
folder; it must be empty, new or already a Chummy folder, so the lock-down
never touches someone's unrelated files.

New risks to keep in mind:

- **A container engine is powerful.** Access to the Docker daemon is close to
  root on Linux. Chummy only uses one you already run, and says so when you
  switch. Container escapes through kernel bugs are possible in principle;
  Docker Desktop's VM adds a layer on macOS and Windows.
- **The image is yours to trust.** Chummy pins the ID you approve, but can't
  tell whether an image is benign.
- **OpenShell sandboxes are kept per workspace**, so something a tool leaves
  in `/tmp` can be seen by later calls for the same workspace (never another
  agent's). The OpenShell backend has been tested against a stand-in for the
  `openshell` program, not yet a real gateway.

## Bug sweep and audit after v0.1.0

Reviewed: the folder jail and workspace rules, the tools crate (WebAssembly
host, network policy, package and Python downloads, sandbox backends,
built-ins), every app command and capability file and the CSP, model clients,
the local engine and its downloads, the loop engine, scheduler, logs, runner
and store, and the only place the UI injects HTML (the reply formatter).
Fixed:

- **Planted pipes can't hang Chummy.** Workspace files are opened without
  blocking and checked after opening (before: checked, then opened). A tool
  in a container can `mkfifo` in the workspace; reading or writing it froze
  Read file blocks, folder-triggered jobs and OpenShell staging.
- **A tool stuck reading stdin is stopped.** The WebAssembly time limit only
  interrupts running Python; a wall-clock limit now covers time spent waiting
  in the host (`run_command "python -c 'input()'"` used to hang the run).
- **No unpinned connections.** Web requests from tools are always pinned to
  the addresses that were checked, including hosts a proxy skips (NO_PROXY),
  closing DNS rebinding there. IPv4 hidden in IPv6 (`::a.b.c.d`, 6to4
  `2002::/16`) is checked like plain IPv4.
- **Local model folders can't be made up.** A window can no longer save a
  "local" model connection with its own folder name; local models come only
  from downloading.
- **Look-alike links are visible.** Links are parsed and normalized before the
  confirmation (international domains show as `xn--…`), the dialog names the
  site, and links with invisible or direction-changing characters are refused.
- **Bounded model answers.** Streamed and non-streamed answers stop at 32 MB,
  error bodies, model lists and context lookups at 4 MB, so a broken or
  hostile server can't grow Chummy's memory without end.
- **Bounded loop values.** A block that makes a value over 64 MB stops the run
  (a Combine fed its own output used to double without end).
- **Bounded formatting time.** Link and math patterns in the reply formatter
  have length limits, so a crafted reply (for example echoing a hostile web
  page) can't freeze the window with slow matching.
- **Model file names from Hugging Face** may not contain `\`, `:` or `..`
  (on Windows those could leave the models folder).
- **Crash fixes:** a tool-setup error starting with a non-ASCII character (or
  empty) panicked the setup task and left the window waiting; ids no longer
  silently become all zeros if the system's random source fails, and the
  workspace token refuses instead.

### Decisions after the audit (v0.1.1)

- **Saved API keys don't follow a changed address.** If a model
  connection's address moves to a different server (scheme, host or port)
  and its saved key would be sent there, Chummy asks first in a native
  dialog that a window can't answer for you. Typing the key again counts as
  consent. A yes is remembered for that connection and server until Chummy
  quits.
- **Per-block tools are disable-only** (see Tool switches above).
- **Turning off "Ask first"** for any tool needs a native confirmation
  (worded more strongly for a potentially unsafe tool, or one that goes
  online). Every switchboard confirmation comes when the switch is flipped,
  also for an agent being created: `confirm_template_tool` asks then and
  hands back one-time approvals (random ids kept in Rust for an hour, for
  that window and that tool and kind of change) that `set_agent_access`
  uses instead of asking again at **Create agent**. Without one, it asks.
- **Workspaces stay the agent's to change.** Choosing a folder now warns
  that files the agent writes come from a model and should be checked
  before being opened, run or shared outside Chummy, especially scripts,
  programs, shortcuts and project settings such as `.git` or `.vscode`.
- **Pinned engine downloads.** The built-in engine's uv is a fixed release
  checked against SHA-256 sums built into Chummy (before: the latest
  release, checked against a sum downloaded from the same place). Python,
  PyTorch and the packages are exact versions, and the packages'
  dependencies can't be newer than the pin date (`--exclude-newer`; not
  applied to PyTorch's own index, which publishes no dates).
  `scripts/update-engine-pins.py` moves every pin to the latest version.
- **Agents may share folders.** Two agents can use the same folder, or one
  inside the other's, after a native warning that names the agents, says
  which of them can go online or use potentially unsafe tools, and explains
  the risk: a file one agent leaves (for example from a web page) can carry
  instructions another agent follows with its own tools, and an online
  agent can reach the others' files. Turning on internet, or giving a
  potentially unsafe tool, to an agent that shares its folder warns again.
  Under OpenShell, agents in the same folder share its sandbox.
- **The operating system checks certificates.** Every connection Chummy
  makes (models, downloads, tools' web requests) has its certificate checked
  by the OS (Windows' certificate APIs, the macOS Keychain, the system store
  on Linux), never skipped. Before, Chummy compared against a snapshot of
  the system's root certificates, which on Windows can miss roots that
  Windows only fetches when first needed; tool setup then couldn't reach
  github.com. Connection errors now say why (certificate, proxy, time-out,
  no connection).
- **The tools' Python is built, not downloaded.** Each release builds
  CPython for WebAssembly from python.org's source tarball, checked against
  its pinned SHA-256 and its Sigstore signature by the release manager, with
  pinned build tools (wasi-sdk, wasmtime; SHA-256), using CPython's own WASI
  build (`scripts/build-wasi-python.sh`). The result is embedded in the app
  (setting up tools downloads no Python), attached to the release with its
  build details, and covered by a GitHub build provenance attestation
  (`gh attestation verify python-wasi.zip --repo friendlylabz/Chummy`).
  Before, Chummy downloaded a CPython core developer's unofficial WASI build
  from GitHub, pinned by SHA-256.
- **Custom data folders on Windows** get a warning in Security and Privacy:
  Chummy can't lock those down there, so other accounts may be able to read
  or change settings and logs.
- **macOS** builds are signed with the entitlements Wasmtime needs under
  the hardened runtime (`allow-jit`, `allow-unsigned-executable-memory`);
  without them v0.1.0 crashed when setting up tools. The release workflow
  now runs the signed app's `--self-test` before publishing.

## Loops from elsewhere: review and trusted loops (after v0.1.2)

A loop is a program: it runs with everything its agent may do. Blocks can't
widen that (the switches only narrow), but a shared loop could still misuse
what the agent already has. The worst case needs no model at all: Read file
→ Combine (`<tool_call>{"name": "fetch_page", "arguments": {"url":
"https://…?d=_INPUT1_"}}</tool_call>`) → Find tool call → Run tool sends a
file out with nothing in any prompt to see. So loops are now trusted
explicitly, and anything else is reviewed first.

**The trusted list** (`trusted-loops.json` in the Chummy folder, `src-tauri/src/trust.rs`):
fingerprints (SHA-256 of the loop as Chummy saves it, always in the current
format version) of the loops that may run and open without a review.

- **Built-in templates are always trusted** and never stored: `crates/flow/build.rs`
  hashes every `templates/*.chummy.json` at every build (CRLF read as LF), so
  the list can never be stale. The template files are written exactly as
  Chummy saves a loop (`make_templates.py` writes canonical JSON: decimal
  positions, sorted block params), so a file's hash is its fingerprint; a test
  checks every file against both. Blank and Simple chat are files now too.
- **Saving in the editor** trusts the saved version, unless it replaces a
  library loop that isn't trusted. The editor only opens trusted loops
  (`load_loop` refuses others), so what it holds always came from a trusted
  loop, a template or a blank canvas, plus the user's edits.
- **The first start of this version** trusts every loop already in the
  library (they were made or imported before reviews existed).
- **The HMAC.** The file carries an HMAC-SHA256 over its fingerprints, keyed
  by `loop-trust-key` in the OS keychain (made on first start). A list that
  doesn't match (edited outside Chummy, or the key replaced) is emptied with a
  security warning in the system log: built-ins stay trusted, everything else
  needs a review again. Without a keychain the list is kept unsigned; a signed
  list that can't be checked because the keychain can't be read right now is
  ignored and left alone until it can. This raises the bar for malware running
  as you (known risk 3), it doesn't stop it: such a program can often read the
  keychain entry too.
- **Enforced in Rust**: chat and job runs (`chat::prepare`) and the editor
  (`load_loop`) refuse untrusted loops. Up to 20,000 fingerprints are kept.

**The review** (`chummy_flow::review`, shown in the Review window). It reads
the loop without running it:

- **Where data flows.** Every value carries a set of origins (your message,
  chat history, the loop's own text, a model, files, tool results, your
  answers, errors), and for conversations also who wrote the pending tool
  calls and the "assistant" messages. These are followed through every link,
  function (inputs and outputs, context-insensitively: a function used twice
  merges its flows) and memory name (`Save to memory`, `Read memory`,
  `{{name}}` in any text) with a worklist in topological order until nothing
  changes. It's an over-estimate, never a miss for a loop that parsed.
- **Flags.** Serious: tool calls no model wrote (Find tool call fed by
  anything but a model's answer, reaching Run tool); hidden characters
  (zero-width, bidi controls, tag characters, smuggled variation selectors;
  emoji are fine) anywhere, names and notes included; a question asking for a
  password, key, token, code or card; reading a secret-looking path the loop
  names itself (`.env`, `.ssh`, key files…); writing a path that runs code
  (scripts, git hooks, `.vscode/`, shell settings, shortcuts…); a web address
  that goes into model-less tool calls. Warnings: web addresses in its text,
  suspicious wording ("ignore previous instructions", "don't tell the user",
  "secretly", keys and passwords, "send it to …"), a ready-made tool call in
  its text, a model connection the loop chose, messages forged as the model's
  or a tool's, writing its own text into the folder, a block
  that acts named like another type, blocks it couldn't read, too large to
  check. Notes: paths it names itself, forced tool calls. (Loops have no limits
  of their own any more: they're the agent's.)
  Deliberately *not* flagged, because ordinary loops do them: prompts in
  general, models reading files or history and then calling tools, writing a
  model's answers, questions, memory, cycles, the internet being possible. A
  test keeps every built-in template free of serious flags and warnings.
- **The Review window** (`ui/src/windows/review/`) always says that a clean
  review is no guarantee, to import only from people you trust, and what a
  harmful loop could do (and can't). Tabs: Flags; What it can do; Prompts
  (each model block's system message, prompt and reminder, which origins it
  sees, its tools, and the loop's other texts that can reach it); Where data
  flows (each block that acts, unrolled backwards step by step, cycles marked);
  All its text (hidden characters shown as `[U+…]`). Block names always come
  with their real type. With serious flags, a checkbox must be ticked first,
  and trusting always goes through a native confirmation that repeats the
  counts.
- **What opens it.** Importing a loop that isn't trusted (a trusted one, say
  re-imported from an export, comes straight in); opening a library loop that
  isn't trusted (copied into `loops/` by hand, or after the list was reset);
  and importing a loop configuration whose result isn't a trusted loop (new
  settings can rewrite prompts), with a table of what changes.
- **Limits of this.** The scan finds patterns; a model can still be steered
  by harmless-looking prompts or by content it reads, and a loop can behave
  differently later (a branch on memory, or on a web page it reads). Settings
  changed in Agent Loop Configuration by hand, and test runs in the editor,
  aren't reviewed (they're the user's own edits).

## The run pane (after v0.1.2)

- **Pane output** is display only: it can't reach files, tools, the
  network or the reply. Its lines are model or loop text, so the pane
  shows them as plain text (Svelte escapes them; no Markdown or links),
  folded to one line and cut at 1,000 characters, and a run keeps at most
  500 lines in memory (never on disk, apart from the block's input in the
  run log like any other step).
- `run_pane` returns only those lines for a run id and is allowed in the
  main window only.
- The Chummy assistant's *Decide what's next* call is an ordinary model
  call inside the loop (no tools, counted in the daily budget and the
  agent's limits), so the "your model, your call" rule holds. Its step goes
  back to Work as `{{next}}` (system message and the Reminder sent last),
  which a prompt injection in tool results could steer; that's no more
  than the model reading those results directly, and tool permissions and
  approvals still apply. The Reminder is marked as the agent's own
  planning, not the user's words.
- The Chummy assistant reads **no instruction file** from the agent's folder
  (it used to read `CHUMMY.md` into every system message, until after
  v0.1.7). The agent can write in its folder, and so can anything that
  steers it, so such a file would let one run, or a prompt injection in it,
  plant standing instructions for every later run, in the most trusted part
  of the prompt. It only lists the folder's top level, as data. A loop can
  still read a file on purpose (a Read file block), and the review notes it.

## Generation settings and per-agent model settings

- New settings on model connections (reasoning effort, sampling,
  penalties, seed, stop sequences) and an agent's overrides of them only
  change how the model answers; none touch tools, files, the network or
  budgets. They're validated in Rust (ranges, at most 4 stop sequences of
  1–100 characters) and only those a kind of server accepts are sent.
- The address, key, context length, Make room at, daily limit and Use
  model within app stay per connection only; an agent can't change them.
- An agent's changes are logged to the system log ("model settings
  changed") like its other settings.

## Paused runs

Pausing a chat run (or a model it can't reach) keeps the run's whole state
until the chat resumes it: everything the run has seen (the conversation,
tool results, memory) and the loop it runs, with the agent's block settings
applied. Resuming carries on running that loop with the agent's access, so
a paused run is as powerful as a trusted loop plus its conversation. It
must never come from anywhere but Chummy itself.

**How a paused run is kept** (`crates/store/src/paused.rs`):

- One file per chat in `paused/<agent>/<chat>.run` (private to the user,
  written atomically), sealed with XChaCha20-Poly1305. Nothing in it can
  be read on disk.
- **A new random 256-bit key for every pause**, kept only with the
  secrets (`paused-run:<agent>:<chat>`), never next to the run. In the
  vault, the vault's save counter (kept in the keychain) is what stops an
  old copy of the vault bringing a deleted key back; see [Secrets](#secrets). Pausing the same
  chat again replaces the key, so earlier copies of its file stop opening.
- The agent and chat ids are the seal's associated data, and repeated
  inside: a file renamed to another chat, or another chat's file with its
  key copied over, doesn't open.
- **Resuming takes the run.** The key is deleted before the run starts (if
  it can't be deleted, nothing resumes), then the file. The same state
  can't be resumed twice, and copies of the file never open again.
- A file that doesn't open (no key, a different key, a changed byte, not a
  plain file, too large) is deleted with its key, logged to the system log,
  and noted in its chat. A keychain that can't be read right now leaves
  the file alone for later.
- **Notes for a paused run** (Interjections) are sealed into it the same
  way (a new key replaces the old one), and taking the run to resume and
  adding a note hold one lock, so a note can't bring back a run that was
  taken or discarded. Notes come only from the person: the main window,
  or someone a channel lets talk to the agent (`/note`). The loop
  review counts them as the user's text, and they reach the model as user
  messages only through an Interjections block.
- There is no import or export of paused runs, and windows never see the
  state: they get a list (agent, chat, title, when, why), and `resume_run`
  / `discard_paused` take only ids.

**What resuming checks** (`chummy_session::resume_run`, `crates/session/src/run.rs`): the agent still
exists and isn't in a test run; its workspace is the same folder
the run started in (otherwise it can't carry on); the folder still opens as
a jail; a model is connected. Tools, internet access and approvals come
from the settings **at the time it resumes**: a paused run never brings
back access that was taken away since. The engine checks the state fits
the loop exactly (every block, port, queued value, schedule and function
call) before running anything.

**Without a keychain** (some Linux setups) a paused run is held in memory
only and the chat says it'll be gone when Chummy quits; nothing is written
unsealed.

**Pausing mid-block** is limited to what can safely happen twice: a block
waiting on the person is cut short only if no tool has run in it yet;
otherwise the pause waits for it to finish. A model block that couldn't
reach its model runs again from its inputs. Runs only pause between blocks
otherwise, so no tool call is ever repeated by resuming.

**Model errors that pause** (`crates/runner::unreachable`): connection
failures, a stream that broke off, and HTTP 408, 429, 502, 503 and 504.
A rejected key, a bad request or an unreadable answer still ends the run.

## Secrets

`crates/store/src/vault.rs` (the file) and `access.rs` (the three ways and
moving between them); `src-tauri/src/commands/secrets.rs`.

Everything Chummy keeps secret goes through one `SecretStore`: provider API
keys (`provider:<id>`), channel fields and seal keys (`channel:<id>:<field>`,
`channel:<id>:key`), the Hugging Face token, the run log key (`log-key`), the
trusted-loops key (`loop-trust-key`) and one key per paused run. Security and
Privacy → Secrets chooses where they live:

- **Master key in keychain** (default for a new folder): `secrets.vault`,
  XChaCha20-Poly1305 of the secrets' JSON under a random data key, with the
  whole header (format, version, id, mode, save counter, wrapped key) as
  associated data. The data key is wrapped with a 32-byte master key, the
  only keychain item (`vault:<vault id>`, so two Chummy folders never share
  one). That item also holds the **save counter** and the **SHA-256 of the
  backup**: a vault older than the counter is refused, and only the exact
  `secrets.vault.bak` the keychain names (one save behind) is accepted when
  the vault is damaged or replaced. Restoring that backup can bring back
  one save's worth of state (say, a paused run's key deleted in the last
  save); that's the price of having a backup at all.
- **All keys in keychain**: each secret is a keychain item, as before. A
  folder from before the setting stays here until another way is saved
  (the setting's default for an existing `settings.json`).
- **None (Password)**: the data key is wrapped with Argon2id(password,
  salt) at 256 MiB, 3 passes, 1 lane (the settings are in the header; a
  release build refuses a header asking for less). Nothing is in the
  keychain. Chummy starts **locked**: `SecretStore` calls fail with
  `Locked`, the trusted-loops list counts as unverified, and paused runs,
  scheduled jobs and channels don't start; every window but the main one
  (which shows the unlock screen) stays shut. Once unlocked the secrets
  stay in memory (zeroized when dropped) until Chummy quits. There's no
  counter outside the folder, so an old copy of the vault can't be told
  from the current one, and there's no recovery if the password is lost.

The vault's header, not `settings.json`, decides how it's opened, so
editing the settings can't skip the password. **Save** (`Secrets::switch`)
gathers the secrets (from the vault, or from the keychain by the names
`AppState::secret_names` works out from the settings and paused runs, since
the keychain can't list them), writes the new store (a new vault is written
next to the old one, read back, then renamed over it), switches to it, and
only then empties the old one (keychain items deleted, or the old master
key removed). A failure before the switch changes nothing. Every new vault
has a new id and data key and drops the old backup, so after a password
change the old password opens nothing. An unreadable vault is moved aside
(`secrets.vault.old`) when a new one is saved.

## Known risks and what to do next

In rough order of importance:

1. **Prompt injection inside the agent's folder.** Content the model reads
   can still steer it to misuse tools that don't go online, for example
   overwriting or deleting files in its folder with write tools. Today's
   mitigations are the jail and per-tool **Ask first**.
   Per-agent tool lists (pass 6) let an agent that reads untrusted files
   have no write tool. *Next:* a one-click "undo this run" that snapshots
   files before a job changes them.
2. **Your model provider sees everything the agent reads.** With a cloud
   model, workspace files sent to the model leave your computer. *Next:*
   label connections as "on this computer", "on your network" or "in the
   cloud" wherever a model is chosen.
3. **Malware running as you** can change `settings.json` (for example, turn
   internet access on) without a confirmation. *Next:* protect settings
   with a MAC keyed by a secret in the keychain, and reset permissions to
   off if it doesn't match.
4. **Trays that can't be seen.** On Linux desktops without a tray host (for
   example GNOME without the AppIndicator extension), the tray icon can be
   created but not shown, so **Keep running in tray** hides Chummy with no
   visible icon. Opening Chummy again brings the window back. *Next:* check
   for a StatusNotifier host and offer "minimize" instead.
5. **Unsigned releases.** Release builds aren't code-signed or notarized
   yet, so people can't verify what they install. *Next:* signing on all
   three OSes, published checksums, and an updater that checks signatures.
6. **Cost.** A repeating job with a paid model can add up. Daily token
   limits (pass 6) cap it per connection, and the Automation menu shows about how
   many runs a day a schedule makes. Token counts are what the server
   reports, or an estimate when it reports nothing. *Next:* limits in money
   for providers with known prices.
7. **No record of exactly what tools sent.** Run logs show every tool
   call's arguments and result, and the system log every tool run, but not
   each web request a tool made. *Next:* log each request's address.
8. **History is plain text.** Chats and job histories are stored unencrypted
   in the Chummy folder, protected only by OS permissions (run logs are
   encrypted since pass 8). *Next:* encrypt chat and job history with the
   same key. Full-disk encryption is recommended.

**chummyd** (M1): the bundle is sealed with Argon2id + XChaCha20-Poly1305 and
a checked-strong password (the export warns that bundle + password = the API
keys); the password is never on the command line, never in a file (a password
file holds only its Argon2id hash, salted with the instance, which opens that
instance's bundles but doesn't reveal the password) and is wiped once used;
`chummyd check` describes what a bundle sets up (models, tools, internet,
jobs, who can talk to it) without running anything; the
configuration can't change while it runs; the jail dir is checked apart from
the bundle, the password file and the state folder (and those, with chummyd's
own folder, are protected places for every agent's jail); the state is
sealed and bound to the instance, and one that doesn't open stops chummyd; it
refuses root and Administrator; it listens on nothing; channel commands are
parsed before anything reaches a model and only come from what people type;
approvals are off for each channel (and the terminal) and refused there
automatically; logs go
to standard error with no message text unless the bundle allows it.

**chummyd's Matrix channel** (M2): end-to-end encrypted rooms only, made by
chummyd (invite-only, only chummyd can invite or change them); a message is
acted on only if it's in one of those rooms, from that room's allowed person,
encrypted, and from a session verified by cross-signing (a session started
before the person verified is checked against the device's current trust,
since the SDK keeps a session's first verdict). Verification takes both sides
comparing emoji, chummyd's side confirmed by the operator in its terminal, and
is accepted only from allowed people. Edits, reactions, redactions, other
people, crowded rooms and messages older than ten minutes are ignored;
invites are refused. The access token is in the sealed state; the SDK's keys
are in SQLite stores encrypted with a passphrase from the channel's key
(derived from the state key and the channel id); key
backup is off. Uploads go through the agent's jail, with cleaned,
de-duplicated names, under a size cap. *Known limits:* the bot password sits
in the bundle (needed for cross-signing's password check); restoring an old
state folder rolls the Matrix keys back (people may need to verify again).

**Channels in the app** (v0.1.6, Settings → Channels): the same Matrix
implementation and conversation rules as chummyd (`chummy-channel`), so
everything above about rooms, verification and what's acted on holds. What
differs: the bot's password is in the keychain (`channel:<id>:password`,
never in settings); what the channel keeps (its session, an access token)
is sealed in `channels/<id>/kept.sealed` with XChaCha20-Poly1305 and a key
kept only in the keychain (`channel:<id>:key`), which also gives the
passphrase of its SQLite stores (`channels/<id>/store/`), all inside the
Chummy folder that agents can't reach. Emoji are confirmed in the channel's
card (a notification says when one waits). Adding a channel, turning one on,
adding people, changing the agent or homeserver, and moving approvals to
Matrix each ask natively first; approvals stay in Chummy's window by default
(the room is told), and `/allow` works only when the channel allows it.
Plain http to a homeserver off the local network is refused, and two
channels can't share a bot. Deleting a channel deletes its password, key,
login and stores. A channel's chats (`m-…`) aren't renamed by the in-app
model, and its runs are ordinary chat runs (logs, sessions panel, pane).

**Every kind of channel goes through one base** (`chummy_channel::ChannelKind`,
`kind.rs`): a kind says what it asks (fields; secrets are typed as `secret`
and only ever go to the keychain or the sealed bundle), checks it, names
the account it logs in as (no two channels share one), says when a change
lets more or other people in (the app asks natively again), and runs.
Anything a kind needs the user to confirm (a Matrix emoji verification,
someone asking in on Telegram) comes to the program as one generic
`Event::Verify` and is answered with `Handle::answer`, so the app (the
channel's card, plus a native confirm when the kind gives `confirm` text)
and chummyd (`/verify n yes|no` in its terminal) treat every kind the same.
Each channel gets its own private folder and its own key (from the app's
keychain or derived from chummyd's state key and the channel id).

**Telegram channels** (v0.1.6, the app and chummyd, one implementation in
`chummy-channel`): one bot per agent, private chats only (it leaves groups).
*Not end-to-end encrypted*: Telegram can read the chats; the form, the
confirmations and `chummyd check` say so. The token is the bot's whole
login: in the keychain (app) or the bundle (chummyd), and in the address of
every call, so no address is ever logged or put in an error (reqwest errors
lose their URL, and anything a server says has the token blanked out;
tests check the token never shows). People are let in only by pairing: a
six-digit code made in the program (once, for ten minutes; ten wrong tries
end it), sent as `/start <code>`, then confirmed by the user (natively in
the app, `/verify n yes` in chummyd's terminal). Messages and button presses
from anyone else get no answer. Who was let in is kept sealed (the app's
`channels/<id>/kept.sealed`, chummyd's state) and starts empty for another
bot. Messages older than ten minutes get a note, not a run. Approvals come
with Allow and Deny buttons only when the channel allows approvals there; a press is checked against the person and
the question still waiting. It polls Telegram (no webhook, nothing
listening); a webhook on the bot or another program reading it is reported,
never overridden. Files: at most 20 MB, through the agent's jail as for
Matrix.

**Discord channels** (Unreleased, the app and chummyd, one implementation
in `chummy-channel`, no Discord library: its web API and Gateway
WebSocket directly): one bot per agent, direct messages only. The Gateway
is asked for direct-message events alone (intent `DIRECT_MESSAGES`, no
privileged intents), and any message or interaction that comes with a
server id is dropped. *Not end-to-end encrypted*, said in the same places
as for Telegram. The token is the bot's whole login: in the keychain or
the bundle, sent only in the `Authorization` header to the configured API
and in the Gateway's identify, never in an address; anything a server
says has it blanked out, and tests check it never shows. Invitation codes
work as for Telegram (sent alone, or after `/start`), then the user
confirms; messages, slash commands and button presses from anyone else get
no answer. A press is checked against the person the question was for and
the question still waiting; a pressed or closed question loses its
buttons. Everything the bot sends goes with `allowed_mentions: {parse:
[]}`, so nothing the agent writes can ping a server or a person. Who was
let in, their direct-message channels and the last message seen are kept
sealed and start empty for another bot; when the channel connects again
it fetches what each person said since (older than ten minutes: a note,
not a run). It never listens: Discord is reached only by outgoing
connections (no interactions endpoint URL). A bot set as Public Bot is
pointed out in the channel's card. Files: at most 100 MB, fetched from
the address Discord gives without the token, then through the agent's
jail.

chummyd, the background service being built, raises the stakes
(unattended hosts, answers from messaging apps). Its design keeps it
narrow: no listening API (only outgoing channel connections), a
configuration that can't change while it runs, and jails kept apart from
its bundle and state. Its security design is in the
[roadmap](roadmap.md#chummyd-the-background-job-service).
