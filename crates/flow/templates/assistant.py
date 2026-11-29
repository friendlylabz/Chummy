"""The Chummy assistant (medium), the default loop: one agent loop, modelled on
the basic behaviour of a coding agent's core loop (Claude Code's query loop),
written as Chummy blocks. small.py and large.py build the versions for small
and large models from the same functions, with the settings in CHUMMY changed.

Imported by make_templates.py, which writes assistant-medium.chummy.json.

The shape (root loop):

    Message ─▶ Get ready ─▶ Agent loop ─▶ Reply
                               └ failed ─▶ Reply + Stop with error

Inside the Agent loop (the core cycle):

    request ─▶ Start exchange ─▶ Decide what's next ─▶ Work (model + tools) ─ tool call ─▶ Show what it says ─▶ Run tool ─▶ Make room ─┐
                                         ▲  ▲                                                                                     │
                                         │  └─────────────────────────────────────────────────────────────────────────────────────┘
                                         │
                                         └── carry on ◀── Done? ◀── answer (no tool calls)
                                                            └ done ─▶ answer out

Decide what's next runs before every Work call and steers it: a small,
tool-less call picks the ONE next step (the first unchecked to-do if there
is one) as a direct instruction. It's shown in the run's pane (a Pane output
block) and kept as {{next}}; Work's system message names it as the current
step, and Work's Reminder sends it as the very last message ("Your step
now: …"), because small models follow the last thing they read.

What it copies from the original loop, at a basic level:
- One model does the whole job: it is called again and again with the
  growing conversation; every answer that has tool calls gets them run and
  their results added; the first answer without tool calls ends the turn.
- Text the model writes next to its tool calls is shown to you as it goes
  ("I'll read the file first.").
- Planning is the model's own to-do list (like a todo tool): it writes a
  checklist (- [ ] / - [x]) whenever it changes; Chummy keeps the latest one
  and puts it in the system message of every call.
- Tool errors and refused calls go back to the model as the tool's result;
  bad calls are explained and asked again (the engine does this).
- When the conversation reaches the model's compaction point (estimated
  tokens against Settings → Models: 80% of the context the server reports,
  by default), it is summarised and the work carries on from the summary
  (like auto-compaction).
- Start-up context: a short listing of the agent's folder goes into the
  system message. (No project instruction file like CLAUDE.md: the agent can
  write in its folder, so such a file would let it, or anything it reads,
  steer later runs.)
- Asking you: the model just asks in its answer, and the turn ends; your next
  message carries on.

Added for small models (the original has nothing like it by default, but it
plays the part of its stop checks and to-do reminders): if the model stops
while its to-do list still has unchecked steps, or with an empty answer, it is
told to carry on (twice at most). An answer that ends with a question is never
pushed.
"""

from loopkit import b, l, note, fn

SYSTEM = (
    "You are Chummy, a helpful assistant. You work in the user's folder using the tools you have, and you keep "
    "going until the user's request is done.\n\n"
    "# How you work\n"
    "- Text you write is shown to the user. Before you call tools, say in one short sentence what you're about "
    "to do.\n"
    "- Use tools to look things up and to make changes. Read a file before you change it. Don't guess what you "
    "can check.\n"
    "- When tool calls don't depend on each other, make them together.\n"
    "- If a tool fails or the user doesn't allow a call, read why. Don't repeat the same call: try another way, "
    "or explain what's in the way.\n"
    "- Do what was asked, no more. Change existing files rather than making new ones unless a new one is "
    "needed. To change part of a file, edit just that part (with edit_file, if you have it) instead of writing "
    "the whole file again.\n"
    "- Long files and results come in parts. If a result says there's more, read on from where it says.\n"
    "- Before anything hard to undo, like deleting or overwriting the user's work, ask the user first.\n"
    "- If the request is unclear, ask one short question and stop there.\n\n"
    "# Planning\n"
    "For work with 3 or more steps, keep a to-do list. Write it as a checklist, one step per line:\n"
    "- [ ] a step to do\n"
    "- [x] a step that's done\n"
    "Write the whole list again whenever it changes: when you make it, and each time you finish a step. Work on "
    "the first unchecked step. Make each step specific. For simple requests, skip the list and just do it.\n\n"
    "# Finishing\n"
    "When everything is done, check your work if you can (for example, read back a file you wrote). Then give "
    "your final answer, with no tool calls: short and direct, what you did and what came out. Be honest: if "
    "something failed or you couldn't check it, say so. Use Markdown when it helps; no emojis unless asked.\n\n"
    "# Your to-do list now\n{{todos}}\n\n"
    "# Your current step\n{{next}}\n"
    "Work on this step only. Stay on the user's request: no side tasks. When the step is done, stop; the next "
    "one is decided for you.\n\n"
    "{{your_notes}}"
    "# The user's folder (top level)\n{{folder}}\n\n"
    "# Conversation before this request\n{{conversation}}"
)
SUMMARIZE = (
    "Here is your work on the user's request so far:\n\n_INPUT1_\n\n"
    "It's getting long, so write a summary to carry on from. Include what the user asked for, what you've done, "
    "the key facts you found (file names, values, errors, decisions) and what's left to do, with your to-do list "
    "if you have one. Write only the summary, at most 25 short lines."
)
RESUME = (
    "The user's request:\n{{request}}\n\n"
    "Your work on it so far, summarised to save room:\n_INPUT1_\n\n"
    "Carry on from where you left off."
)
OPEN_NUDGE = (
    "The user's request:\n{{request}}\n\n"
    "Your latest work on it:\n{{progress}}\n\n"
    "You then said:\n_INPUT1_\n\n"
    "But your to-do list still has unchecked steps:\n{{todos}}\n\n"
    "If there's more to do, carry on with the next unchecked step now. If every step is actually done or isn't "
    "needed, write the list again with each step checked, then your final answer."
)
EMPTY_NUDGE = (
    "The user's request:\n{{request}}\n\n"
    "Your latest work on it:\n{{progress}}\n\n"
    "Your last reply was empty. If the work is done, give your final answer now. If not, carry on."
)
NEXT = (
    "You are directing the work on the user's request:\n{{request}}\n\n"
    "{{your_notes}}"
    "The to-do list:\n{{todos}}\n\n"
    "The step being worked on until now:\n{{next}}\n\n"
    "The latest part of the work (the newest is at the end):\n_INPUT1_\n\n"
    "Decide the ONE next step to take now to finish the user's request. If the to-do list has an unchecked item, "
    "the step is the first one. Stay on the request: no side tasks, nothing the user didn't ask for. "
    "Write the step as a direct instruction in one sentence of at most 25 words, starting with a verb and naming "
    "the file, tool or fact it's about, for example: \"Read notes.txt and find this month's total.\" "
    "If the request is fully done, write: \"Give the user the final answer now.\" Write only that sentence."
)
NEXT_FALLBACK = "Carry on with the user's request: do the first unchecked item on the to-do list, or answer if it's done."
WORK_REMINDER = (
    "(A note from your own planning, not from the user.) Your step now: {{next}}\n"
    "Do just this step: call a tool if it needs one. If the whole request is done, give the final answer."
)
REPORT_SYSTEM = (
    "You are Chummy, working on the user's request:\n{{request}}\n\n"
    "A step of the work just failed: the failure is the last message of the conversation."
)
REPORT_ASK = (
    "In one or two short sentences: what went wrong, and what will you do differently on the next try? "
    "Don't call tools, and don't apologise."
)
COMPACTED = "_(The work so far got long, so I summarised it to make room.)_"
# How the Interjections block words a note you send during the run (the same
# as the block's default).
INTERJECTION = (
    "(The user sent this while you were working. Take it into account from here on.)\n\n_INPUT_"
)
# The notes you sent during this request, as {{your_notes}}: in Work's system
# message (and Decide what's next's prompt) for the rest of the request, even
# after the conversation is started afresh or summarised. Empty until a note
# comes.
NOTES_SECTION = (
    "# Notes the user sent while you were working\n"
    "Follow them for the rest of this request. If they disagree, the newest wins.\n\n{{user_notes}}"
)

# A to-do line: "- [ ] step" or "- [x] step" (also * or +, any indent).
TODO_LINE = r"(?m)^[ \t]*[-*+] \[[ xX]\] .*\S.*$"
# An unchecked to-do line.
OPEN = r"(?m)^[ \t]*[-*+] \[ \]"
HAS_TEXT = r"\S"
ANY = r"(?s)."
# A check that found nothing wrong starts with OK.
OK = r"(?i)\A\W*ok\b"
# An answer that ends with a question waits for you.
QUESTION = r"\?[\s*_)\"'”»]*$"
# Failures so far, one x each: give up at this many.
ERRORS_SPENT = r"^x{%d}" % 3
# The first line of a text, at most 200 characters (one match only).
FIRST_LINE = r"\A\s*[^\n]{0,200}"


def head(n):
    """The first n lines (the folder listing shown to the model)."""
    return r"\A(?:[^\n]*(?:\n|\z)){1,%d}" % n


def spent(n):
    """Sent back n times already."""
    return r"x{%d}" % n

# Everything that differs between the assistants built from these functions
# (small.py and large.py change some of it).
CHUMMY = {
    "name": "Chummy assistant (medium)",
    "system": SYSTEM, "summarize": SUMMARIZE, "resume": RESUME, "open_nudge": OPEN_NUDGE,
    "empty_nudge": EMPTY_NUDGE, "next": NEXT, "next_fallback": NEXT_FALLBACK, "work_reminder": WORK_REMINDER,
    "report_system": REPORT_SYSTEM, "report_ask": REPORT_ASK, "compacted": COMPACTED,
    # Decide what's next before every Work call (steering). Without it, Work
    # plans and carries the job through itself.
    "decide_next": True,
    # Where Report what went wrong leaves its note for the next try: {{next}}
    # (Decide what's next reads it), or a key the system message shows.
    "step_key": "next", "step_start": "(not decided yet)",
    # A check of the final answer before it's given (a prompt), or None.
    "self_check": None,
    # Times an answer is sent back to carry on, at most.
    "nudges": 2,
    # How much is kept: recent chat messages read, characters stored, lines
    # of the folder listing, characters of a tool result, and the newest
    # work Decide what's next sees.
    "history": 20, "conversation_chars": 6000, "request_chars": 8000,
    "folder_lines": 60, "progress_chars": 8000, "result_chars": 12000, "recent_chars": 2500,
    # Make room at this percentage of the context (None: the model's own point).
    "compact_percent": None,
    # Every Work call has a small Decide what's next call before it, so twice the model calls.
    "limits": {"max_steps": 10000, "max_llm_calls": 400, "max_tool_calls": 150},
    "description": (
        "For mid-sized models (about 14B to 70B), and the default. One agent loop, like a coding agent's: the "
        "model works with tools, call after call, until it answers without one. It says what it's doing as it "
        "goes, plans with its own to-do list when the work has several steps, decides the one next step before "
        "each call and is told to do just that (shown in the run's pane: Sessions → the run's text button), "
        "and summarises the conversation when it gets long. If it stops with steps unchecked, it's sent back "
        "to finish (twice at most)."
    ),
    "overview": None,
}


def keep_todos_fn():
    return fn(
        "keep_todos", "Keep the to-do list",
        "Finds checklist lines (- [ ] / - [x]) in the model's text and, if there are any, saves them as "
        "{{todos}}, replacing the old list. Text without a checklist leaves the list as it was.",
        [("text", "Text", "text", "in")],
        [("after", "After", "text", "out")],
        [
            b("text", "forward", "Text", 0, 0),
            b("find", "regex", "Checklist lines", 260, 0, {"pattern": TODO_LINE}),
            b("join", "join", "As one list", 520, 0, {"separator": "\n"}),
            b("any", "branch", "Any?", 780, 0, {"pattern": HAS_TEXT},
              "No checklist in this text: keep the old list."),
            b("save", "store", "Save the to-do list", 1040, 0, {"key": "todos", "max_chars": 3000},
              "Read anywhere as {{todos}}."),
        ],
        [
            l("text", "out", "find", "in"), l("find", "out", "join", "in"),
            l("join", "out", "any", "value"), l("join", "out", "any", "test"),
            l("any", "yes", "save", "in", "a new list"),
        ],
        [note("n1", 0, 200, "The model plans with its own checklist, like a to-do tool: it writes the whole list "
                            "whenever it changes, and the latest one is kept.", 320, 110)],
    )


def keep_notes_fn():
    return fn(
        "keep_notes", "Keep your notes",
        "When Your notes adds notes you sent during the run: they're added to {{user_notes}}, and "
        "{{your_notes}} becomes a section listing them all, which Work's system message (and Decide what's "
        "next) shows for the rest of the request, so they're not forgotten when the conversation is started "
        "afresh or summarised.",
        [("notes", "Notes", "notes", "in")],
        [],
        [
            b("notes", "forward", "Notes", 0, 0),
            b("add", "combine", "Add them", 260, 0, {"inputs": 1, "format": "{{user_notes}}_INPUT1_\n\n"}),
            b("save", "store", "All your notes", 520, 0, {"key": "user_notes", "max_chars": 4000},
              "{{user_notes}}: the newest 4,000 characters."),
            b("section", "combine", "As a section", 780, 0, {"inputs": 1, "format": NOTES_SECTION}),
            b("keep", "store", "For the system message", 1040, 0, {"key": "your_notes", "max_chars": 5000},
              "{{your_notes}}: empty until you send a note."),
        ],
        [
            l("notes", "out", "add", "in1"), l("add", "out", "save", "in"),
            l("save", "out", "section", "in1"), l("section", "out", "keep", "in"),
        ],
    )


def get_ready_fn(t=None):
    t = t or CHUMMY
    return fn(
        "get_ready", "Get ready",
        "Before the first model call: remembers the request and the conversation, lists the folder's top "
        "level, and starts an empty to-do list. Ready fires once everything is saved.",
        [("message", "Message", "msg", "in"), ("conversation", "Conversation", "conv", "in")],
        [("ready", "Ready", "msg", "out")],
        [
            b("msg", "forward", "Message", 0, 0),
            b("conv", "store", "Remember the conversation", 0, 200, {"key": "conversation", "max_chars": t["conversation_chars"]},
              "{{conversation}}: the chat before this message."),
            b("req", "store", "Remember the request", 260, -200, {"key": "request", "max_chars": t["request_chars"]},
              "{{request}}"),
            # The folder
            b("top", "combine", "Top of the folder", 260, 0, {"inputs": 1, "format": "."}),
            b("ls", "list_files", "List the folder", 520, 0),
            b("lines", "join", "One per line", 780, 0, {"separator": "\n"}),
            b("head", "regex", f"First {t['folder_lines']}", 1040, 0, {"pattern": head(t["folder_lines"])}),
            b("head_text", "join", "As text", 1300, 0, {"separator": ""}),
            b("not_empty", "branch", "Anything?", 1560, 0, {"pattern": HAS_TEXT}),
            b("empty", "combine", "Empty folder", 1820, 120, {"inputs": 1, "format": "(empty)"}),
            b("no_list", "combine", "Couldn't list", 780, 150, {
                "inputs": 1, "format": "(couldn't list it: _INPUT1_)"}),
            b("folder", "store", "Remember the folder", 2080, 0, {"key": "folder", "max_chars": 3000},
              "{{folder}}"),
            # Starting values
            b("no_todos", "combine", "No to-do list yet", 260, 300, {"inputs": 1, "format": "(none yet)"}),
            b("todos", "store", "Start the to-do list", 520, 300, {"key": "todos", "max_chars": 3000}),
            b("no_progress", "combine", "No work yet", 260, 450, {"inputs": 1, "format": "(nothing yet)"}),
            b("progress", "store", "Start the progress", 520, 450,
              {"key": "progress", "max_chars": t["progress_chars"]}),
            b("no_next", "combine", "Nothing decided yet" if t["decide_next"] else "Nothing failed yet", 260, 600,
              {"inputs": 1, "format": t["step_start"]}),
            b("next", "store", "Start the next move" if t["decide_next"] else "Start the last try", 520, 600,
              {"key": t["step_key"], "max_chars": 300}),
        ],
        [
            l("msg", "out", "req", "in"),
            l("msg", "out", "top", "in1"), l("top", "out", "ls", "path"),
            l("ls", "out", "lines", "in"), l("lines", "out", "head", "in"), l("head", "out", "head_text", "in"),
            l("head_text", "out", "not_empty", "value"), l("head_text", "out", "not_empty", "test"),
            l("not_empty", "yes", "folder", "in"), l("not_empty", "no", "empty", "in1"),
            l("empty", "out", "folder", "in"),
            l("ls", "error", "no_list", "in1"), l("no_list", "out", "folder", "in"),
            l("msg", "out", "no_todos", "in1"), l("no_todos", "out", "todos", "in"),
            l("msg", "out", "no_progress", "in1"), l("no_progress", "out", "progress", "in"),
            l("msg", "out", "no_next", "in1"), l("no_next", "out", "next", "in"),
        ],
        [note("n1", 0, 750, "Like a coding agent's start-up context: a look at the folder, which stays inside "
                           "the agent's folder. No instruction file is read: the agent can write in its folder, "
                           "so one could steer later runs.", 420, 100)],
    )


def show_fn(t=None):
    t = t or CHUMMY
    blocks = [
        b("ex", "forward", "Tool call", 0, 0),
        b("read", "read_exchange", "What it said", 260, 0, {"role": "assistant"},
          "Newest message: empty when the model only called tools, so older text is never shown twice."),
        b("said", "branch", "Said anything?", 520, 0, {"pattern": HAS_TEXT}),
        b("reply", "output", "Show it", 780, -100),
        b("todos", "function", "Keep the to-do list", 780, 100, {"function": "keep_todos"}),
    ]
    links = [
        l("ex", "out", "read", "in"),
        l("read", "newest", "said", "value"), l("read", "newest", "said", "test"),
        l("said", "yes", "reply", "in"), l("said", "yes", "todos", "text"),
    ]
    return fn(
        "show", "Show what it says",
        "When the model calls tools, whatever it wrote alongside the calls (\"I'll read the file first.\") is "
        "shown to you, and any checklist in it becomes the to-do list. The exchange goes on unchanged.",
        [("exchange", "Tool call", "ex", "in")],
        [("exchange", "Tool call", "ex", "out")],
        blocks, links,
    )


def decide_next_fn(t=None):
    t = t or CHUMMY
    return fn(
        "decide_next", "Decide what's next",
        "Before each Work call: a small call without tools looks at the request, the to-do list, the step "
        "until now and the newest part of the work, and decides the ONE next step, as a direct instruction. "
        "It's shown in the run's pane (Sessions → the run's text button) and kept as {{next}}: Work's system "
        "message names it as the current step and Work's Reminder sends it last, so the model stays on task. "
        "If the call fails, {{next}} says to carry on with the to-do list. The exchange passes through "
        "unchanged.",
        [("exchange", "Exchange", "ex", "in")],
        [("exchange", "Exchange", "ex", "out")],
        [
            b("ex", "forward", "Exchange", 0, 0),
            b("read", "read_exchange", "The work so far", 260, -200,
              {"role": "any", "system_in_transcript": False}),
            b("recent", "store", "The newest part", 520, -200, {"key": "recent_work", "max_chars": t["recent_chars"]},
              f"Keeps the newest {t['recent_chars']:,} characters, so the prompt stays short."),
            b("ask", "combine", "Ask for the next step", 780, -200, {"inputs": 1, "format": t["next"]}),
            b("decide", "llm", "Decide what's next", 1040, -200, {"temperature": 0},
              "A small extra call: one instruction."),
            b("first", "regex", "First line", 1300, -200, {"pattern": FIRST_LINE}),
            b("line", "join", "As text", 1560, -200, {"separator": ""}),
            b("said", "branch", "Decided anything?", 1820, -200, {"pattern": HAS_TEXT}),
            b("pane", "pane", "Show in the pane", 2080, -300, {}, "One line in the run's pane."),
            b("keep", "store", "The step now", 2080, -100, {"key": "next", "max_chars": 300},
              "{{next}}: Work's system message and Reminder use it."),
            b("fallback", "combine", "If that fails", 1560, 0, {"inputs": 1, "format": t["next_fallback"]},
              "No step decided: carry on with the to-do list."),
        ],
        [
            l("ex", "out", "read", "in"), l("read", "all", "recent", "in"),
            l("recent", "out", "ask", "in1"), l("ask", "out", "decide", "in"),
            l("decide", "out", "first", "in"), l("first", "out", "line", "in"),
            l("line", "out", "said", "value"), l("line", "out", "said", "test"),
            l("said", "yes", "pane", "in"), l("said", "yes", "keep", "in"),
            l("said", "no", "fallback", "in1", "nothing decided"),
            l("decide", "error", "fallback", "in1", "the call failed"),
            l("fallback", "out", "keep", "in"),
        ],
        [note("n1", 0, 200, "Steers the agent: one step at a time, decided fresh before each Work call, for you "
                            "(in the pane) and for the model (as {{next}}, sent last by Work's Reminder). The "
                            "function's Exchange output fires once all of this is done, so Work always sees the "
                            "newest {{next}}.", 400, 120)],
    )


def report_error_fn(t=None):
    t = t or CHUMMY
    return fn(
        "report_error", "Report what went wrong",
        "When Work or Run tool fails, this gets the exchange with the failure as its last message. The model "
        "says in a sentence or two what went wrong and what it will do differently; that goes to the chat and "
        "the run's pane, and becomes {{" + t["step_key"] + "}} so the next try takes it into account. Then the "
        "failure is "
        "taken back out of the exchange (and any tool calls left waiting are answered as not run), and the "
        "exchange goes back to the start of the Agent loop to try again. After 3 failures in one run it gives "
        "up, and the run stops with the last error.",
        [("exchange", "Failed exchange", "ex", "in")],
        [("exchange", "Try again", "decline", "out"), ("gave_up", "Gave up", "why", "out")],
        [
            b("ex", "forward", "Failed exchange", 0, 0),
            b("err", "read_exchange", "The failure", 260, -250, {"role": "user"},
              "The last user message: the failure."),
            b("keep_err", "store", "Remember it", 520, -250, {"key": "last_error", "max_chars": 600}),
            b("count", "combine", "Count it", 780, -250, {"inputs": 1, "format": "{{errors}}x"}),
            b("save_count", "store", "Failures so far", 1040, -250, {"key": "errors", "max_chars": 100}),
            b("spent", "branch", "Failed 3 times?", 1300, 0, {"pattern": ERRORS_SPENT}),
            b("gave_up", "read_exchange", "Giving up", 1560, 300, {"role": "user"}),
            b("why", "combine", "Give up", 1820, 300, {
                "inputs": 1, "format": "It failed 3 times. The last time: {{last_error}}"}),
            b("report", "llm", "Say what went wrong", 1560, -250,
              {"system": t["report_system"], "reminder": t["report_ask"], "temperature": 0.2},
              "Sees the conversation with the failure at its end."),
            b("fallback", "combine", "If that fails too", 1820, -100, {"inputs": 1, "format": "{{last_error}}"}),
            b("show_msg", "combine", "For the chat", 2080, -400, {
                "inputs": 1, "format": "_Something went wrong: _INPUT1_ Trying again._"}),
            b("show", "output", "Show it", 2340, -400, {}, "Added to the response; the run carries on."),
            b("pane", "pane", "Show in the pane", 2340, -250),
            b("note", "combine", "For the next step", 2080, -100, {
                "inputs": 1, "format": "The last try failed: _INPUT1_ Take another way."}),
            b("keep_note", "store", "The step now" if t["decide_next"] else "The last try", 2340, -100,
              {"key": t["step_key"], "max_chars": 300},
              "{{next}}: Decide what's next sees it." if t["decide_next"]
              else "{{%s}}: Work's system message shows it." % t["step_key"]),
            b("drop", "drop_last", "Take the failure out", 1560, 100, {"count": 1}),
            b("not_run", "combine", "Why calls weren't run", 1820, 200, {
                "inputs": 1, "format": "Not run: the step failed."}),
            b("decline", "decline_calls", "Answer waiting calls", 2080, 100, {},
              "Tool calls left waiting are answered as not run, so the exchange is valid again."),
        ],
        [
            l("ex", "out", "err", "in"), l("err", "last", "keep_err", "in"),
            l("keep_err", "out", "count", "in1"), l("count", "out", "save_count", "in"),
            l("ex", "out", "spent", "value"), l("save_count", "out", "spent", "test"),
            l("spent", "yes", "gave_up", "in", "3 failures"), l("gave_up", "last", "why", "in1"),
            l("spent", "no", "report", "in", "try again"),
            l("report", "out", "show_msg", "in1"), l("report", "out", "pane", "in"),
            l("report", "out", "note", "in1"),
            l("report", "error", "fallback", "in1", "the report failed too"),
            l("fallback", "out", "show_msg", "in1"), l("fallback", "out", "pane", "in"),
            l("fallback", "out", "note", "in1"),
            l("show_msg", "out", "show", "in"), l("note", "out", "keep_note", "in"),
            l("spent", "no", "drop", "in"), l("drop", "out", "decline", "in"),
            l("keep_err", "out", "not_run", "in1"), l("not_run", "out", "decline", "reason"),
        ],
        [note("n1", 0, 250, "Failures are reported, not hidden: you see a line in the chat and the pane, the "
                            "model's next try knows what went wrong, and the exchange goes back without the "
                            "failure in it. Three failures in one run and it stops for real.", 420, 110)],
    )


def make_room_fn(t=None):
    t = t or CHUMMY
    return fn(
        "make_room", "Make room",
        "After each round of tool results: saves the latest work as {{progress}}, and if the conversation has "
        "reached the model's compaction point (Settings → Models: 80% of its context unless you change it), the "
        "model summarises it and the work carries on from the summary in a fresh exchange. If summarising "
        "fails, the conversation goes on as it was.",
        [("exchange", "Results", "ex", "in")],
        [("exchange", "Exchange", "out", "out")],
        [
            b("ex", "forward", "Results", 0, 0),
            b("read", "read_exchange", "The work so far", 260, -200,
              {"role": "any", "system_in_transcript": False}),
            b("save", "store", "Save the progress", 520, -200, {"key": "progress", "max_chars": t["progress_chars"]},
              f"{{{{progress}}}} keeps the newest {t['progress_chars']:,} characters."),
            b("check", "context_check", "Context full?", 260, 100,
              {} if t["compact_percent"] is None else {"percent": t["compact_percent"]},
              "Estimated tokens (system message included) against the model's compaction point."
              if t["compact_percent"] is None else
              f"Estimated tokens (system message included) against {t['compact_percent']}% of the model's "
              "context: early, to keep the context light."),
            b("read_full", "read_exchange", "Everything so far", 560, -50,
              {"role": "any", "system_in_transcript": False}),
            b("ask", "combine", "Ask for a summary", 820, -50, {"inputs": 1, "format": t["summarize"]}),
            b("summ", "llm", "Summarise the work", 1080, -50, {"temperature": 0.2}),
            b("resume", "combine", "Carry on from it", 1340, -50, {"inputs": 1, "format": t["resume"]}),
            b("restart", "exchange", "Fresh exchange", 1600, -50, {"system": t["system"], "roles": ["user"]},
              "The same instructions, then the summary."),
            b("say", "combine", "Tell you", 1340, -250, {"inputs": 1, "format": t["compacted"]}),
            b("show", "output", "Show that", 1600, -250),
            b("keep", "branch", "If that fails", 1340, 200, {"pattern": ANY},
              "Carry on with the long conversation."),
            b("out", "forward", "Exchange", 1860, 100),
        ],
        [
            l("ex", "out", "read", "in"), l("read", "all", "save", "in"),
            l("ex", "out", "check", "in"),
            l("check", "room", "out", "in", "has room"),
            l("check", "full", "read_full", "in", "full"), l("read_full", "all", "ask", "in1"),
            l("ask", "out", "summ", "in"),
            l("summ", "out", "resume", "in1"), l("resume", "out", "restart", "in"),
            l("restart", "out", "out", "in", "from the summary"),
            l("summ", "out", "say", "in1"), l("say", "out", "show", "in"),
            l("check", "full", "keep", "value"), l("summ", "error", "keep", "test"),
            l("keep", "yes", "out", "in", "summary failed"),
        ],
        [note("n1", 0, 350, "Like auto-compaction: a long conversation is summarised so the model's context "
                            "doesn't overflow. When it happens is set per model in Settings → Models (Make room "
                            "at), or here with Context full?'s own percentage.", 420, 130)],
    )


TIMES = {1: "once", 2: "twice"}


def times(n):
    return TIMES.get(n, f"{n} times")


def done_fn(t=None):
    t = t or CHUMMY
    n = t["nudges"]
    check = t["self_check"]
    blocks = [
        b("ans", "forward", "Answer", 0, 0),
        b("todos_fn", "function", "Keep the to-do list", 260, 0, {"function": "keep_todos"}),
        b("nudged", "recall", "Times sent back", 520, -200, {"key": "nudged"}),
        b("spent", "branch", f"Sent back {times(n)}?", 780, 0, {"pattern": spent(n)},
          f"{times(n).capitalize()} already: take this answer."),
        b("question", "branch", "Asks you?", 1040, 0, {"pattern": QUESTION},
          "Ends with a question: the turn ends and your reply carries on."),
        b("empty", "branch", "Any answer?", 1300, 0, {"pattern": HAS_TEXT}),
        b("todos", "recall", "The to-do list", 1560, -200, {"key": "todos"}),
        b("open", "branch", "Unchecked steps?", 1820, 0, {"pattern": OPEN}),
        b("open_msg", "combine", "Carry on with the list", 2080, 150, {"inputs": 1, "format": t["open_nudge"]}),
        b("show", "output", "Show what it said", 2080, -250, {}, "You still see what the model said."),
        b("empty_msg", "combine", "Carry on after nothing", 1560, 300, {"inputs": 1, "format": t["empty_nudge"]}),
        b("again", "forward", "Carry on", 2340, 250),
        b("count", "combine", "Count it", 2600, 400, {"inputs": 1, "format": "{{nudged}}x"}),
        b("save_count", "store", "Remember the count", 2860, 400, {"key": "nudged", "max_chars": 100}),
        b("done", "forward", "Final answer", 2340, -100),
    ]
    links = [
        l("ans", "out", "todos_fn", "text"),
        l("todos_fn", "after", "nudged", "in"),
        l("todos_fn", "after", "spent", "value"), l("nudged", "out", "spent", "test"),
        l("spent", "yes", "done", "in", f"sent back {times(n)}"),
        l("spent", "no", "question", "value"), l("spent", "no", "question", "test"),
        l("question", "yes", "done", "in", "a question for you"),
        l("question", "no", "empty", "value"), l("question", "no", "empty", "test"),
        l("empty", "no", "empty_msg", "in1", "empty"), l("empty_msg", "out", "again", "in"),
        l("empty", "yes", "todos", "in"),
        l("empty", "yes", "open", "value"), l("todos", "out", "open", "test"),
        l("open", "yes", "open_msg", "in1", "steps left"), l("open", "yes", "show", "in"),
        l("open_msg", "out", "again", "in"),
        l("again", "out", "count", "in1"), l("count", "out", "save_count", "in"),
    ]
    if check:
        # A tool-less call checks the answer against the request and the work.
        blocks += [
            b("chk_ask", "combine", "Ask for a check", 2080, -500, {"inputs": 1, "format": check}),
            b("chk", "llm", "Check the answer", 2340, -500, {"temperature": 0},
              "A small extra call: does the answer do what was asked?"),
            b("chk_first", "regex", "First line", 2600, -500, {"pattern": FIRST_LINE}),
            b("chk_line", "join", "As text", 2860, -500, {"separator": ""}),
            b("chk_keep", "store", "Remember the check", 3120, -500, {"key": "check", "max_chars": 300},
              "{{check}}: what the check found."),
            b("chk_pane", "pane", "Show in the pane", 3380, -650, {}, "The check's verdict, in the run's pane."),
            b("chk_ok", "branch", "Looks right?", 3380, -400, {"pattern": OK},
              "The check starts with OK: this is the final answer."),
            b("chk_msg", "combine", "Fix what the check found", 3640, -250, {"inputs": 1, "format": t["check_nudge"]}),
            b("chk_skip", "branch", "If the check fails", 2600, -300, {"pattern": ANY},
              "Couldn't check: take the answer as it is."),
        ]
        links += [
            l("open", "no", "chk_ask", "in1", "finished"),
            l("chk_ask", "out", "chk", "in"), l("chk", "out", "chk_first", "in"),
            l("chk_first", "out", "chk_line", "in"), l("chk_line", "out", "chk_keep", "in"),
            l("chk_keep", "out", "chk_pane", "in"),
            l("open", "no", "chk_ok", "value"), l("chk_keep", "out", "chk_ok", "test"),
            l("chk_ok", "yes", "done", "in", "checked"),
            l("chk_ok", "no", "chk_msg", "in1", "a problem"), l("chk_ok", "no", "show", "in"),
            l("chk_msg", "out", "again", "in"),
            l("open", "no", "chk_skip", "value"), l("chk", "error", "chk_skip", "test"),
            l("chk_skip", "yes", "done", "in", "couldn't check"),
        ]
    else:
        links.append(l("open", "no", "done", "in", "finished"))
    return fn(
        "done_check", "Done?",
        "When the model answers without tool calls. Keeps any checklist in the answer, then decides: an answer "
        "that ends with a question waits for you; an empty answer, or one given while the to-do list still has "
        f"unchecked steps, is sent back to carry on ({times(n)} at most per message)"
        + ("; otherwise a small call checks the answer against your request and the work, and if it finds a "
           "problem the model is sent back to fix it; anything else is the final answer." if check
           else "; anything else is the final answer."),
        [("answer", "Answer", "ans", "in")],
        [("done", "Final answer", "done", "out"), ("again", "Carry on", "again", "out")],
        blocks, links,
        [note("n1", 0, 300, "Not in the original loop, which simply stops when the model stops calling tools. "
                            f"Smaller models often stop half-way, so this sends them back (at most {times(n)}). "
                            "Delete the Done? block in the Agent loop and link Answer straight out to get the "
                            "original behaviour.", 420, 130)],
    )


def agent_fn(t=None):
    t = t or CHUMMY
    steer = t["decide_next"]
    work = {"retries": 3, "on_limit": "ask"}
    if t["work_reminder"]:
        work["reminder"] = t["work_reminder"]
    # Every turn starts with your notes (Interjections), then Decide what's
    # next, or straight to Work.
    first = ("next", "exchange") if steer else ("work", "in")
    turn = ("notes", "in")
    blocks = [
        b("req", "forward", "Request", 0, 0),
        b("start", "exchange", "Start the exchange", 260, 0, {"system": t["system"], "roles": ["user"]},
          "The instructions (filled in fresh at every call), then your message."),
        b("notes", "interject", "Your notes", 560, 0, {"format": INTERJECTION},
          "Anything you send during the run (pause, add a note, resume; /interject in a channel) joins the "
          "conversation here, before "
          + ("the next step is decided." if steer else "Work's next call.")),
        b("keep_notes", "function", "Keep your notes", 860, -250, {"function": "keep_notes"},
          "Also as {{your_notes}}, in Work's system message for the rest of the request."),
    ]
    if steer:
        blocks.append(b("next", "function", "Decide what's next", 860, 0, {"function": "decide_next"},
                        "The one next step, as {{next}}: to the pane, and to Work."))
    blocks += [
        b("work", "llm", "Work", 1160, 0, work,
          "Uses the tools this agent allows. The system message"
          + (" (with {{todos}} and {{next}}) is filled in fresh at every call, and the Reminder sends the step last."
             if steer else " (with {{todos}}) is filled in fresh at every call.")),
        b("show", "function", "Show what it says", 1460, 250, {"function": "show"}),
        b("run", "run_tool", "Run tool", 1760, 250, {"max_result_chars": t["result_chars"]},
          "Errors and calls you don't allow go back to the model as the result."),
        b("room", "function", "Make room", 2060, 250, {"function": "make_room"},
          "Summarises a long conversation."),
        b("check", "function", "Done?", 1460, -200, {"function": "done_check"}),
        b("restart", "exchange", "Carry on", 1760, -350, {"system": t["system"], "roles": ["user"]}),
        b("answer", "forward", "Final answer", 1760, -150),
        b("oops", "function", "Report what went wrong", 1460, 500, {"function": "report_error"},
          "Work or Run tool failed: say why, take it back out, try again (3 times at most)."),
        b("failed", "forward", "Failed", 1760, 650),
    ]
    links = [
        l("req", "out", "start", "in"), l("start", "out", *turn), l("notes", "out", *first),
        l("notes", "notes", "keep_notes", "notes", "when you sent some"),
        l("work", "tool", "show", "exchange", "tool calls"), l("show", "exchange", "run", "in"),
        l("run", "out", "room", "exchange", "results"), l("room", "exchange", *turn, "next turn"),
        l("work", "out", "check", "answer", "no tool calls"),
        l("check", "done", "answer", "in"),
        l("check", "again", "restart", "in", "not done yet"), l("restart", "out", *turn),
        l("work", "failed_exchange", "oops", "exchange", "the model call failed"),
        l("run", "failed_exchange", "oops", "exchange", "running tools failed"),
        l("oops", "exchange", *turn, "try again"),
        l("oops", "gave_up", "failed", "in", "gave up"),
    ]
    if steer:
        links.insert(4, l("next", "exchange", "work", "in"))
    return fn(
        "agent", "Agent loop",
        "The core loop: "
        + "each turn starts with Your notes, which adds anything you sent during the run to the conversation; "
        + ("then Decide what's next picks the one next step (shown in the run's pane and sent to "
           "Work as its last message); then " if steer else "then ")
        + "Work is called with the conversation so far; if it calls tools, what it said is shown, the calls run "
        "(your approvals apply) and the results go back to it; when it answers without tool calls, Done? decides "
        "whether that's the final answer. If Work or Run tool fails, Report what went wrong says why and the loop "
        "tries again from the start (3 times at most).",
        [("request", "Request", "req", "in")],
        [("answer", "Final answer", "answer", "out"), ("failed", "Failed", "failed", "out")],
        blocks, links,
        [note("n1", 0, -500, "The core cycle: Your notes ⇄ "
                             + ("Decide what's next ⇄ " if steer else "")
                             + "Work ⇄ Show what it says ⇄ Run tool ⇄ Make room, until the model answers without "
                             "tool calls. The loop's limits (model calls, tool calls) stop a model that never "
                             "finishes.", 460, 100)],
    )


def assistant(t=None):
    t = t or CHUMMY
    blocks = [
        b("message", "input", "Your message", 0, 0),
        b("history", "history", "Recent conversation", 0, 200, {"max_messages": t["history"]}),
        b("ready", "function", "Get ready", 300, 100, {"function": "get_ready"},
          "Lists the folder and starts the to-do list."),
        b("agent", "function", "Agent loop", 600, 100, {"function": "agent"},
          "The model works with tools until it's done."),
        b("reply", "final", "Final answer", 900, 0, {}, "Adds the final answer to the response and ends the run."),
        b("why", "combine", "What went wrong", 900, 250, {
            "inputs": 1, "format": "**I couldn't finish:** _INPUT1_"}),
        b("show_why", "output", "Show it", 1200, 200),
        b("stop", "stop", "Stop with error", 1200, 350, {}, "The run ends as failed, with the reason."),
    ]
    links = [
        l("message", "out", "ready", "message"), l("history", "out", "ready", "conversation"),
        l("ready", "ready", "agent", "request"),
        l("agent", "answer", "reply", "in", "final answer"),
        l("agent", "failed", "why", "in1", "the model call failed"),
        l("why", "out", "show_why", "in"), l("why", "out", "stop", "in"),
    ]
    return {
        "format": "chummy.loop", "version": 3, "name": t["name"],
        "description": t["description"],
        "limits": t["limits"],
        "blocks": blocks, "links": links,
        "functions": [keep_todos_fn(), keep_notes_fn(), get_ready_fn(t), show_fn(t)]
        + ([decide_next_fn(t)] if t["decide_next"] else [])
        + [report_error_fn(t), make_room_fn(t), done_fn(t), agent_fn(t)],
        "notes": [
            note("n1", 0, 450, t["overview"] or
                 f"{t['name']}\n\n"
                 "1. Get ready: your request, the conversation and the folder's top level.\n"
                 "2. Agent loop: one model does the work, one step at a time: before each call, Decide what's next "
                 "picks the next step (shown in the run's pane) and Work is told to do just that. Each answer with tool calls: what it "
                 "says is shown, the tools run, the results go back. Long conversations are summarised.\n"
                 "3. Planning: the model keeps its own checklist (- [ ] / - [x]) as {{todos}}.\n"
                 "4. Done? An answer without tool calls is the final answer, unless it's empty or steps are "
                 "unchecked (then it's sent back, twice at most). A question for you ends the turn.\n"
                 "5. If Work or Run tool fails, the model says what went wrong (in the chat) and the loop "
                 "tries again from the start, 3 times at most.\n"
                 "6. Your notes: pause the run, add a note, resume (or /interject in a channel), and it joins the "
                 "conversation before the next step.\n\n"
                 "Double-click a function block to see inside.", 460, 300),
        ],
    }
