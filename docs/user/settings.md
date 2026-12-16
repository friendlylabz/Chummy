# Settings

Everything is set in the app (main menu → **Settings**); there are no
config files to edit. Anything that widens what an agent can do asks you
first and says what it means.

## Agents

An agent is a **loop**, a **model** and a **workspace folder** (the only
folder it can see). Everything below can be set while you create it, before
**Create agent**, or changed later. Per agent you can also set:

- **Tools**: the agent's switchboard. For each installed tool: **On**,
  **Ask first** (every use waits for your OK in chat; *potentially unsafe*
  tools start with it on) and **Internet** (for tools that use it). Each
  switch is saved as you flip it, and anything risky asks first, right
  then, in a dialog: switching on a potentially unsafe tool, letting a tool
  go online, and turning **Ask first** off for any tool (while you create
  an agent too, so nothing is asked again when you press **Create
  agent**). Tools
  also need **Tools** on in Security and Privacy, and going online needs
  **Internet access** there. Internet starts off and asks before it goes
  on. Tools go online through Chummy, which never lets them reach this
  computer or your local network, including **Run command**'s `curl` and
  `wget`. **Run shell command** is the exception: with its Internet on, the
  programs it starts (git, pip, npm…) get an ordinary network in the
  Container sandbox, which Chummy can't check, so they can also reach this
  computer and your local network (OpenShell keeps them offline). A loop
  block can switch a tool or the internet off for itself, never on. Until tools are set up, the section is greyed
  out with a **Set up tools** link.
- **Model settings**: every generation setting of the model (temperature,
  longest answer, reasoning effort and the rest below) starts as
  **Inherit**. Choose **Set** to give this agent its own value, or **Don't
  send** to leave it to the server. These apply to every model call the
  agent makes; a model block's own setting in the loop (its **Generation
  settings**) still wins.
- **Limits**: the most **model calls**, **tool calls** and **steps** one
  run of this agent may make, whatever its loop (loops have no limits of
  their own). Leave a box empty for the default (300 model calls, 300 tool
  calls, 10,000 steps), or enter **-1** for no limit; there's no upper
  bound. A run that reaches one stops and says so; a run with no limit
  goes on until it finishes or you stop it.
- **Agent Loop Configuration**: change any block's settings for this agent
  only, without changing the loop. Export and import these as
  `chummy.loopconfig` files.

Agents can share a folder after a warning that they can then affect each
other.

## Models

Your model connections. For each one:

- Server address, API key (kept with your secrets, see Security and
  Privacy → Secrets) and model name.
- **Generation settings**, all in one group under the model name:
  **temperature**, **longest answer** (always sent; used by every model
  block that doesn't set its own), **reasoning effort** (none to high, for
  reasoning models), **top P**, **top K**, **min P**, **presence** and
  **frequency penalty**, **repeat penalty**, **seed** and up to four **stop
  sequences**. Empty means not sent, so the server's own default applies.
  Settings a kind of server doesn't accept are greyed out with the reason
  and never sent (for example, OpenAI takes no top K, and Anthropic's
  reasoning isn't supported yet). OpenAI-compatible servers get everything
  you set; they ignore what they don't know. Each agent (below) and each
  model block in a loop can change any of them for itself.
- Under **Context and limits**: **context length** (read from the server when it says; you can set it higher, with a warning, when your server runs the model longer than it reports) and **Make room
  at** (80% of it by default), where the Chummy assistant summarises a long
  conversation.
- **Daily token limit** (1,000,000 by default, or off). When it runs out a
  block waits until midnight, stops, or asks you for more.
- **Use model within app** (off by default): lets Chummy use this model for
  small jobs of its own, like naming chats. Off, Chummy never calls your
  model outside your loops.
- **Test** checks the connection, a reply, tool calling and context length.

Addresses with a password in them are refused, and plain `http://` to a
server on the internet asks first.

## Local engine

The basic built-in engine: paste a Hugging Face repo, Chummy checks it
(safetensors weights, no custom code, a usable chat template), shows the
size and memory needed, and downloads it. Python and PyTorch are installed
inside the Chummy folder on first use. It's slower than Ollama, vLLM or
llama.cpp.

## Tools

**Set up tools** unpacks the tools' Python (it ships with Chummy) and
installs the built-in tools (two of them fetch one package each from
PyPI). The list shows each tool, whether it can go online, whether it's
*Potentially unsafe*, and which agents have it on; switch tools on for each
agent in **Agents**. Tools the current sandbox can't run are greyed out
with the reason.

**Sandbox** (at the bottom of Tools) is where tool calls run: **Native** (built in, WebAssembly, the
default), **Container** (Docker or Podman, using the image you approve,
in locked-down containers whose only writable folder is the agent's) or
**NVIDIA OpenShell**. For Container, **Persistence** decides how long a
container lives:

- **Don't persist** (the default): a fresh container for every tool call.
  Nothing is kept between calls except what tools write in the folder.
- **Persist within run**: one container for each run, shared by its tool
  calls and removed when the run ends (also when it's paused or stopped).
- **Persist while app is running**: one container for each agent's folder,
  shared by all its runs and removed when Chummy quits.

With either kept container, programs' settings and what they install for
you go in `.chummy-home` in the agent's folder (git ignores it), so they
stay between calls, and `/tmp` lasts as long as the container. Anything a
call starts still stops when the call ends. See
[Security and threat model → Sandboxes](../dev/security.md#sandboxes-where-tools-run).

## Channels

Talk to an agent from outside Chummy (your phone, say) while Chummy runs.
There are three kinds of channel, Matrix, Telegram and Discord; they're the same
channels chummyd has, with the same commands. Every kind is set up the same
way: **New channel**, its type, a name, the agents it serves and what that
kind asks for. When someone new wants in, the channel's card shows what to
check and asks you (the emoji for Matrix, the person for Telegram and
Discord).

### Matrix

**New channel** asks for:

- **Type** (Matrix), a **name** and the **agents** people talk to (one bot
  can serve several: each person gets a room with each agent).
- **The bot's account**: the homeserver (https, or plain http only on this
  computer or your local network; **Check** says whether it answers), the
  bot's Matrix ID and its password.
  Use an account just for this: not yours, and not one a chummyd uses.
- **People** who may talk to it (Matrix IDs, one per line), and the largest
  file they may send (saved in the agent's folder, under `uploads/`).
- **Answer tool approvals in Matrix** (off by default): off, approvals wait
  for you in Chummy and the room is told; on, `/allow` and `/deny` in the
  room answer them.

Adding a channel, letting more people in or moving approvals to Matrix
asks you first. Chummy then logs in as the bot, sets up its cross-signing
and makes an encrypted room with each person and agent. Before anyone can talk to the
agent, they verify the bot from their Matrix app: the emoji show in the
channel's card, and you choose **They match** if they're the same.

The password is kept with your secrets, and the bot's session is
sealed in the Chummy folder with a key kept with them, so channels
connect again whenever Chummy starts. The list shows whether each one is
connected; switch one off to disconnect it without losing its settings, or
delete it (the rooms stay, but nobody can reach the agent through them).

In a room, a message starts a run of the agent's loop (shown in the
sessions panel, and in the agent's chats as a chat with that person);
replying to a question answers it; `/help` lists the commands (`/stop`,
`/pause`, `/note`, `/resume`, `/new`, `/status`, `/jobs`, `/run`…). The connection
to the homeserver is Chummy's own, like model connections, so the Internet
permission doesn't apply to it.

### Telegram

Telegram isn't end-to-end encrypted: Telegram's servers can read what's
said to the bot and what the agent answers. Choose Matrix for anything
private.

1. **Make a bot** in Telegram: talk to @BotFather, send `/newbot`, and copy
   the token it gives (it looks like `123456:ABC-def…`). In its **Bot
   Settings**, turning **Allow Groups** off is best (the bot leaves groups
   anyway). Give each channel its own bot, and don't use one a chummyd uses.
2. **New channel**: type **Telegram**, a name, the agent, and the token.
   **Show answers as they're written** (on by default) shows the answer
   growing as the agent writes it; off, it comes when it's done. **Bot API
   server** stays Telegram's own unless you run one (**Check** says
   whether it answers like one). Files people send can
   be up to 20 MB (Telegram's limit for bots). **Answer tool approvals in
   Telegram** (off by default) puts Allow and Deny buttons in the chat.
3. **Let people in.** Once the channel is connected, **Add a person**
   makes a six-digit code that works once, for ten minutes. The person
   sends `/start <code>` to the bot; their name and Telegram id show in the
   channel's card (with a notification), and you choose **Let them in** or
   **Refuse**. Messages from anyone else get no answer at all.

The people let in are listed in the card, each with **Remove**. The token
is kept with your secrets and the people let in are sealed in the
Chummy folder, so the channel connects again whenever Chummy starts. A
different bot token starts with nobody let in.

In the chat, a message starts a run; replying to a question answers it;
the menu next to the message box lists the commands (`/new`, `/status`,
`/stop`…).

### Discord

Discord isn't end-to-end encrypted either: Discord can read what's said to
the bot and what the agent answers. Choose Matrix for anything private.
The bot talks in direct messages only; anything said to it in a server is
ignored.

1. **Make a bot** in Discord's Developer Portal (discord.com/developers):
   **New Application**, then under **Bot**, **Reset Token** and copy it.
   Turn **Public Bot** off there, so only you can add it to servers. It
   needs no privileged intents. Give each channel its own bot, and don't
   use one a chummyd uses.
2. **New channel**: type **Discord**, a name, the agent, and the token.
   **Show answers as they're written** (on by default) edits the bot's
   message as the agent writes; off, the answer comes when it's done.
   Files people send can be up to 100 MB (25 by default). **Discord API**
   stays Discord's own; it's only there for testing. **Answer tool
   approvals in Discord** (off by default) puts Allow and Deny buttons in
   the chat.
3. **Share a server with the bot.** Discord only lets people message a bot
   they share a server with. If the bot is in none, the channel's card
   shows the link that adds it to one of yours; a small private server
   with you, the bot and the people you'll let in is enough.
4. **Let people in.** Once the channel is connected, **Add a person**
   makes a six-digit code that works once, for ten minutes. The person
   sends the code to the bot in a direct message; their name and Discord
   id show in the channel's card (with a notification), and you choose
   **Let them in** or **Refuse**. Messages from anyone else get no answer
   at all.

The people let in are listed in the card, each with **Remove**. The token
is kept with your secrets and the people let in are sealed in the
Chummy folder, so the channel connects again whenever Chummy starts, and
fetches what people said while it was off. A different bot token starts
with nobody let in.

In the chat, a message starts a run; replying to a question answers it;
typing `/` lists the bot's commands (`/new`, `/status`, `/stop`…), and
`!status` and the like work too.

## Security and Privacy

- **Internet access** and **Tools**: the app-wide switches (off by
  default).
- **Ask before tools go online** (on by default).
- Where tools run (the sandbox) is in **Tools**.
- **Secrets**: how API keys, channel tokens, the run log key and the keys
  of paused runs and trusted loops are kept. **Keychain Access** is one of:
  - **Master key in keychain** (the default for a new Chummy folder): one
    encrypted file in the Chummy folder, `secrets.vault`, opened with a
    master key that's the only thing in your system keychain. Chummy reads
    it once when it starts. Each save keeps the previous file as
    `secrets.vault.bak`, and the keychain records which copy is current, so
    an older copy put back in its place is refused (the backup, one save
    behind, is used only if the current file is damaged or replaced).
  - **All keys in keychain**: each secret is its own keychain item, as
    Chummy did before. A Chummy folder from before this setting keeps it
    until you choose another.
  - **None (Password)**: the same encrypted file, locked with a key made
    from your password (Argon2id, 256 MiB, 3 passes); nothing goes in the
    keychain. Chummy asks for the password every time it starts and nothing
    runs (chats, scheduled jobs, channels) until it's unlocked. The password
    must be strong (at least 12 characters and hard to guess). **A forgotten
    password can't be recovered**: you'd have to enter every key and token
    again.

  Choosing one shows what it means; **Save** moves every secret to the new
  place, reads them all back, starts using it and only then removes them
  from the old one. If anything fails, nothing changes. In password mode,
  Save with a new password changes it (the old password then opens
  nothing, the backup included).
- The Chummy folder in use, and how it's protected.

## Logs

- **Run logs**: everything, shortened, steps only, or off. Kept 30 days.
- **Encrypt run logs** (on by default) with a key kept with your secrets. Export
  the key to a passphrase-locked file to read the logs on another computer.
- **System log** level, down to off. It records what Chummy did, never
  message text, files or keys.

## General

- **When I close the main window**: ask each time, keep running in the
  tray (so scheduled jobs carry on), or quit.
- **Notifications**, and how many **scheduled runs** may run at once.

## Appearance

- **Theme**: System, Light or Dark.
- **Format replies** (Markdown) and **Show math** (LaTeX), both on by
  default.
