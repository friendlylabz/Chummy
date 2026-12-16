# Changelog

What changed in each release, newest first. The release workflow puts the
section for the version it releases at the top of the GitHub release's
notes, and stops before building anything if there isn't one.

For the next release, write under **Unreleased** as you go, then rename it to
the version (`## v0.1.5`) in the commit you tag. Keep each line short and
about what people notice; `scripts/release-notes.mjs v0.1.5` shows what the
release will say.

## UNRELEASED

## v0.1.12

- **Agent logs in chat stay quick on long runs.** They show only the last
  100 steps (model calls, tools, questions, notices), newest first: a new
  step comes in at the top and the oldest drops off the end. No search,
  filters, block steps or "Open all" there any more; **Open in Logs** has
  the whole run with all of them. The chat no longer keeps a running copy
  of the whole log, and a finished run's Agent logs read only those steps.
- **Limits are per agent, not per loop.** Settings → Agents → **Limits**
  sets the most model calls, tool calls and steps one run of an agent may
  make; empty boxes use the defaults (300 model calls, 300 tool calls,
  10,000 steps), there's no upper bound, and -1 means no limit. Kept in chummyd's configuration too. **Breaking:** loop
  files no longer have `limits` (the loop editor's limit boxes are gone),
  and a loop file that still has them is refused.
- **Fixed: the tool switchboard.** While creating an agent, switches asked
  for their confirmations only at **Create agent**, and a potentially
  unsafe tool's **Ask first** turned off there was switched back on. Now
  every switch asks when it's flipped, the answers carry over to Create
  agent, and turning **Ask first** off asks for every tool (not only
  potentially unsafe ones).

## v0.1.11

- **Fixed: llama.cpp's context length.** Chummy took the length the model
  was trained with from llama.cpp's model list, not what the server runs
  each slot with (`-c` divided among `--parallel` slots, from `/props`),
  so it could show far more or far less than the server really takes.
  Press Test connection on a saved model to read it again.
- **A model's context length can go past what its server reports** (with
  a warning in the settings). Servers often report the model's trained
  length or the context they loaded by default, which capped models like
  Qwen that run much longer.

## v0.1.10

- **Settings opens without a lag.** Settings no longer waits on slow work
  on the thread that draws every window: the status and list commands it
  loads with (sandbox, tools, local engine, keychain checks…) run in the
  background, Chummy remembers which keys are set instead of asking the
  keychain each time, the hardware is looked at once at start-up, and
  windows open on their own thread so busy background work can't hold
  them up. Parts that are still loading say so.
- **`/note`** replaces `/interject` in channels: `/note <note>` tells an
  agent something during its run, or while it's paused. **Breaking:**
  `/interject` is gone. Saved copies of the built-in assistants are
  upgraded.
- **The sandbox moved to Settings → Tools** (from Security and Privacy),
  below the installed tools. Security and Privacy links to it.
- **Tools fit what the model sees.** A Run tool block's result limit
  (4,000 characters in the small assistant, 12,000 in the medium) used to
  cut read_file's 1,000-line parts short, losing the "read on from line N"
  note, so models re-read or skipped lines. Tools are now told the limit:
  read_file, search_files, find_files, list_files and fetch_page return a
  part that fits and say where to go on (first and last line), and the
  shells keep their exit code. Anything still too long is cut in the
  middle, keeping its start and end.
- **Regular expressions in tool calls.** A backslash that isn't valid in
  JSON (`"\d+"`, `"\w+\("`) no longer makes the call unreadable.
  search_files forgives regex mix-ups and says so: a regex sent as plain
  text, an invalid regex, grep's `\|`, `/…/`; `file_glob` takes
  `*.{ts,svelte}`, `**` and several patterns; new `files_only`.
- fetch_page reads long pages in parts (`start`), refuses images and other
  binary files, and no longer repeats the title. find_files takes `{a,b}`
  and skips build folders. edit_file refuses files that aren't UTF-8
  instead of changing their other bytes.

## v0.1.9

- **Tell an agent something mid-run.** Pause a chat run, click **Add a
  note**, write what it should know, then **Add and resume**; or, while it
  runs, **Note** beside Pause. In channels: `/pause`, `/interject <note>`,
  `/resume` (or `/interject` while it runs). The agent reads the note before
  its next step, and the note shows in the response where it did. Notes sent
  to a paused run are kept with it, across restarts. It works with loops
  that have the new **Interjections** block: the Chummy assistants (small,
  medium and large) have it at the start of each turn, as *Your notes*;
  saved copies of the built-in assistants are upgraded.

## v0.1.8

- **Secrets** in Settings → Security and Privacy: choose how API keys,
  channel tokens and Chummy's own keys are kept. **Master key in keychain**
  keeps them in one encrypted file opened with a single keychain item, so
  your keychain asks at most once; **All keys in keychain** is how Chummy
  kept them until now; **None (Password)** locks them with a password
  Chummy asks for at every start, and nothing runs until it's unlocked.
  Save moves every secret over, checks them, then removes them from the
  old place. New Chummy folders start with Master key in keychain; existing
  ones keep All keys in keychain until you choose another.
- **Live figures while a run works**: beside Agent logs, under the step
  it's on, a working response shows its time with its model calls, tool
  calls, steps and how full the context is so far, a few times a second,
  in the same place and form as when it's done.
- **Breaking:** the Chummy assistant (small, medium and large) no longer
  reads `CHUMMY.md` from the agent's folder. The agent can write that file
  itself, so it could plant instructions for every later run. Put standing
  instructions in the agent's loop instead. Unedited saved copies of the
  assistant are upgraded when Chummy starts; edited copies keep reading the
  file until you change them.
- **Reloading the chat window** (F5) while an agent works no longer empties
  its message: the response so far, the step it's on with what it has
  written, whether it waits for you, and its Agent logs come back.
- **Recent runs** in the Sessions panel open the run's chat at its
  response, highlighted for a moment, instead of just the chat.
- **Rename chats**: the pencil beside a chat's trash can in the chat
  picker. A chat you name keeps that name: its first message and "Use
  model within app" don't rename it.

## v0.1.7

- **Discord channels**, in the app (Settings → Channels) and in chummyd
  (Configure chummyd → Add channel): a Discord bot for an agent, in direct
  messages only (messages in servers are ignored). People ask in with a
  six-digit code you make and you let them in; answers appear as they're
  written, approvals come with Allow and Deny buttons, questions are
  answered by replying, the bot's commands show when you type `/`, and
  files are saved to the agent's `uploads/`. What people say while Chummy
  is off is picked up when it's back. Discord isn't end-to-end encrypted.
- The **Container** sandbox has a **Persistence** choice (Security and
  Privacy → Sandbox):
  - **Don't persist** (the default): a fresh container for every tool
    call, as before.
  - **Persist within run**: one container for each run, shared by its tool
    calls and removed when the run ends (also when it's paused or stopped;
    a resumed run starts a new one).
  - **Persist while app is running**: one container for each agent's
    folder, shared by its runs and removed when Chummy quits.

  Kept containers start calls about twice as fast, and keep `/tmp` while
  they live. Their programs' home is `.chummy-home` in the agent's folder
  (git ignores it), so git settings and what programs install for you (pip,
  cargo, npm) stay between calls. The folder is still the only place a
  container can write, and anything a call starts stops when the call ends.
- **Run shell command** (1.3.0) tells the model its home folder is kept only
  when the sandbox keeps one.
- Security and Privacy no longer says container calls never have a
  network: Run shell command's programs do when its Internet is on.

## v0.1.6

- **Run command** and **Run shell command** have an **Internet** switch in
  each agent's tools, off by default, with a confirmation to turn it on.
  Run command gets `curl` and `wget`, which go through Chummy like every
  other tool's web requests (never this computer or your local network).
  Run shell command's programs (git, pip, npm, curl…) get an ordinary
  network in the Container sandbox; Chummy can't check those connections,
  so they can also reach this computer and your local network, which the
  confirmation says. OpenShell keeps them offline.

- **Breaking:** tools are switched on per agent. Each agent has a tool
  switchboard (Settings → Agents): for every tool, **On**, **Ask first** and
  **Internet**. The per-tool switches in Settings → Tools are gone (it now
  shows which agents use each tool), and a loop block can still switch tools
  or the internet off for itself. Settings from older versions aren't moved
  over: set your agents' tools again. chummyd bundles are a new version too:
  export yours again.
- A new agent can be set up completely before you create it: tools, model
  settings and Agent Loop Configuration. The tools section is greyed out with
  a **Set up tools** link until tools are set up, and what you've filled in is
  kept if you go to another pane to add a model or set up tools.
- The **Chummy assistant** comes in three sizes. **Small** (for models up to
  about 14B) steers more: it checks the last change, asks you when it's
  unclear, checks its answer before it's final and keeps its context light.
  **Medium** is the one before, and still the default. **Large** (70B and
  frontier models) isn't steered: it plans and does the job in one go and
  uses its context to remember. The Terminal assistant is gone; unedited
  copies become the medium assistant.
- Models on the built-in engine have an edit button: name, longest answer,
  reasoning effort, top P and K, min P, repeat penalty, seed, stop sequences,
  context and daily limit. The engine now uses all of these.
- The longest answer a model can be asked for is now 262,144 tokens (was
  32,768).
- chummyd: how many messages each chat keeps (was 500, now 2,000 by default)
  and how many chats each agent keeps (50) are set in the bundle (Configure
  chummyd).
- `chummyd-docker-init` no longer asks about your own certificates, and the
  Compose file no longer has that line. Mount your CA bundle yourself if you
  need it.
- Settings → Tools: the internet and "ask first" switches no longer sit out
  of line (they moved to each agent).
- **Channels in the app** (Settings → Channels): talk to an agent from
  Matrix while Chummy runs, with the same channel and commands as chummyd
  (now shared code, so both behave the same). Each channel has a type, the
  agents it serves, a bot account and the people allowed. People
  verify the bot by emoji, which you confirm in the channel's card. The
  password stays in the keychain and the login is sealed, so channels
  connect again by themselves. Their runs show in the sessions panel.
- **Telegram channels**, in the app (Settings → Channels) and in chummyd
  (Configure chummyd): a bot of its own (from @BotFather) for each agent.
  People ask to talk to it with a code you make (**Add a person**, or
  `/invite` in chummyd's terminal), and you let them in (in the channel's
  card, or with `/verify` in chummyd's terminal); anyone else gets no
  answer. Answers show as they're written, approvals have
  Allow and Deny buttons, and files up to 20 MB are saved to the agent's
  `uploads/`. Private chats only: the bot leaves groups. Telegram isn't
  end-to-end encrypted, and the app says so where you set it up.
- **Breaking:** channels are now one kind of thing with a type, in the app
  and in chummyd, so new types (Signal, say) can be added without touching
  the rest. In chummyd, a Matrix channel lists its agents and its people
  (one per line), and each channel (and the terminal) has its own **Answer
  approvals in it** switch, instead of one per agent. chummyd's terminal
  answers whatever a channel asks with `/verify n yes|no` (Matrix emoji,
  someone asking in on Telegram), makes Telegram codes with `/invite`, and
  `/remove <id>` replaces `/unpair`. Bundles and chummyd's state folder are
  new versions: export the bundle again and start chummyd with a new state
  folder. Channels set up in the app before this are dropped: add them
  again (their bots need verifying again).
- **Check** next to a channel's server address (homeserver, Bot API
  server) says whether it answers like one.
- Sessions panel: each run has a link to its full log, the pane button has
  a thought-bubble icon, and **Recent runs** keeps each agent's three
  latest runs with their pane and log. Paused runs are under **Paused
  runs** (resume or discard them there), not among the recent ones, so a
  resumed run shows once, as running.

## v0.1.5

<!-- What's changed since the last release. -->

- **Breaking:** chummyd bundles are a new version. Export yours again from
  Chummy; older ones aren't opened. chummyd's password file now holds the
  password's hash, never the password: make it with `chummyd hash-password`
  (or `chummyd-docker-init`). It keeps working for every bundle you export
  later for the same chummyd with the same password.
- chummyd in Docker: **`chummyd-docker-init`** sets it up in one go. It asks
  for the bundle, its password and where the agents' folders go (a Docker
  volume or a folder on your computer), gives the files to chummyd's user,
  shows what the bundle sets up before anything runs, and writes the Compose
  file.
- `chummyd check` describes what a bundle sets up: where its models are, what
  each agent may do, its jobs and who can talk to it, and what's worth a
  second look.
- chummyd says who it runs as when it starts, and warns about files in an
  agent's folder the agent can't change (copied in as root, say).
- Chummy names exported bundles `bundle.chummyd`, the name chummyd's Docker
  setup expects.
- Release notes come from this changelog.

## v0.1.4

- **chummyd**, Chummy's agents running on their own (on a server, say): the
  same agents, loops, tools and jobs, from an encrypted bundle exported in
  **Configure chummyd**, with no app and no window. See
  [chummyd](docs/user/chummyd.md).
- chummyd talks to you in its terminal, or in **end-to-end encrypted Matrix
  rooms**: one per agent and person, verified by emoji, with replies that grow
  as the agent works, questions you answer by replying, files you send saved
  to the agent's `uploads/`, and a typing indicator while it works.
- chummyd in **Docker**: a small, locked-down image to build from
  `docker/chummyd/`, with a Compose example.
- Jobs run beside an agent's chats, like background chats, instead of
  locking them, and an agent's jobs can run side by side.
- A paused run stays one response when you resume it, with its own Resume
  and Discard buttons.
- The main menu is shorter, and the Scheduler is now the **Automation** menu.
