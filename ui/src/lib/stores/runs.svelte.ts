/**
 * Loop runs in progress, shared by the chat window and the editor. Rust
 * streams `run:*` events; this keeps per-run block states and live text.
 */
import { commands, events, type BlockState, type LogEntry, type Progress, type RunInfo, type RunOutcome } from "$lib/ipc";
import { CHAT_STEPS, entryOf, inChat } from "$lib/logs";

export interface RunView {
  info: RunInfo;
  /** Latest state of every block that has done anything. */
  blocks: Record<string, BlockState>;
  /** Block currently running, if any. */
  current: string | null;
  /** Its label. */
  currentLabel: string;
  /** Text streamed by the current model call. */
  streaming: string;
  /** Short previews of each block's last output. */
  outputs: Record<string, string>;
  replies: string[];
  /** Tool calls, their results and notices, in order. */
  activity: { kind: "call" | "result" | "error" | "notice"; block: string; text: string }[];
  outcome: RunOutcome | null;
  /** A block is waiting for the user. */
  waitingForYou: boolean;
  /** How many entries the chat's Agent logs have had so far: read it to
   *  follow them, and `runs.recent(id)` for the entries themselves. */
  logged: number;
  /** When the run started, in Unix ms (for the live timer). */
  startedMs: number;
  /** What its Pane output blocks have shown, newest first (at most PANE_LINES). */
  pane: string[];
  /** Its response so far, in order: replies, and questions with your answers. */
  parts: Part[];
  /** Asked to pause: it will after its current block. */
  pausing: boolean;
  /** Its figures so far (steps, calls, context), a few times a second;
   *  null until the first come. */
  progress: Progress | null;
}

/** One part of a run's response (as chat message roles). */
export interface Part {
  role: "assistant" | "question" | "answer" | "interjection" | "notice";
  text: string;
}

/** Adds a part, joining it to the last one when both are replies (as Rust does). */
export function addPart(parts: Part[], role: Part["role"], text: string) {
  const last = parts.at(-1);
  if (role === "assistant" && last?.role === "assistant") last.text += `\n\n${text}`;
  else parts.push({ role, text });
}

/** Lines a run's pane keeps (as in Rust). */
export const PANE_LINES = 500;

/** A block that started (and maybe finished), queued for the Sessions panel. */
interface StatusUpdate {
  run: string;
  block: string;
  label: string;
  start: number;
  end?: number;
}

class RunsStore {
  runs = $state<Record<string, RunView>>({});
  private started = false;
  /** Status updates for the Sessions panel. Not reactive on purpose: block
   *  events only add here, and the panel reads it on its own clock. */
  private statusQueue: StatusUpdate[] = [];
  /** What the panel was last told for each run. */
  private shown = new Map<string, string>();
  /** For runs being caught up: which kinds of event came meanwhile (those
   *  are newer than what catching up brings). */
  private seenSince = new Map<string, Set<string>>();
  /** Runs' latest figures not shown yet. */
  private newProgress = new Map<string, Progress>();
  /** Each run's last `CHAT_STEPS` entries the chat shows, oldest first. Not
   *  reactive on purpose (a long run logs thousands of entries, and deep
   *  state made every one costly): `logged` says when it changed. */
  private logs = new Map<string, LogEntry[]>();

  /** A run's last entries the chat shows, oldest first. Reading it follows
   *  them (through `logged`); it's the same array as it grows. */
  recent(runId: string): LogEntry[] {
    void this.runs[runId]?.logged;
    return this.logs.get(runId) ?? [];
  }

  private log(r: RunView, entry: LogEntry) {
    if (!inChat(entry)) return;
    const id = r.info.run_id;
    const list = this.logs.get(id) ?? [];
    list.push(entry);
    if (list.length > CHAT_STEPS) list.splice(0, list.length - CHAT_STEPS);
    this.logs.set(id, list);
    r.logged++;
  }

  /** Shows the runs' latest figures. */
  private showProgress() {
    for (const [id, p] of this.newProgress) {
      const r = this.runs[id];
      if (r) r.progress = p;
    }
    this.newProgress.clear();
  }

  /**
   * Starts following runs. `live`: also catch up on runs already going
   * (what they've said, the step they're on, their log so far), for windows
   * that show a run's progress, such as the chat after a reload.
   */
  async init({ live = false }: { live?: boolean } = {}) {
    if (this.started) return;
    this.started = true;
    // Runs already going when this window opened: their start is known to
    // the second; new ones are timed from the moment they're announced.
    setInterval(() => this.newProgress.size && this.showProgress(), 250);
    const going = await commands.listRuns().catch(() => []);
    for (const info of going) this.add(info, info.started_at * 1000);
    if (live) for (const info of going) this.seenSince.set(info.run_id, new Set());
    await events.onRunStarted((info) => this.add(info, Date.now()));
    await events.onRunEvent(({ run_id, event }) => {
      const r = this.runs[run_id];
      if (!r) return;
      this.seenSince.get(run_id)?.add(event.type);
      if (event.type === "progress") {
        // Shown a few times a second (see `showProgress`), so the figures
        // can be read while a fast loop runs.
        const { type: _t, ...p } = event;
        this.newProgress.set(run_id, p);
        return;
      }
      const entry = entryOf(event);
      if (entry) this.log(r, entry);
      switch (event.type) {
        case "block_state":
          r.blocks[event.block] = event.state;
          this.queueStatus(run_id, event.block, event.state === "running" ? event.label : null);
          if (event.state === "running") {
            r.current = event.block;
            r.currentLabel = event.label;
            r.streaming = "";
          } else if (r.current === event.block) {
            r.current = null;
          }
          break;
        case "llm_text":
          r.streaming += event.text;
          break;
        case "block_output":
          r.outputs[event.block] = event.preview;
          break;
        case "reply":
          r.replies.push(event.text);
          addPart(r.parts, "assistant", event.text);
          break;
        case "pane":
          r.pane.unshift(event.text);
          if (r.pane.length > PANE_LINES) r.pane.length = PANE_LINES;
          break;
        case "tool_call":
          r.activity.push({ kind: "call", block: event.block, text: `${event.tool} ${event.arguments}` });
          break;
        case "tool_result":
          r.activity.push({ kind: event.is_error ? "error" : "result", block: event.block, text: `${event.tool}: ${event.preview}` });
          break;
        case "notice":
          r.activity.push({ kind: "notice", block: event.block, text: event.text });
          break;
        case "asked":
          r.waitingForYou = true;
          r.activity.push({ kind: "notice", block: event.block, text: "Waiting for your answer…" });
          break;
        case "answered":
          r.waitingForYou = false;
          break;
      }
    });
    await events.onRunPausing(({ run_id }) => {
      const r = this.runs[run_id];
      if (r) r.pausing = true;
    });
    await events.onRunSaid(({ run_id, role, text }) => {
      const r = this.runs[run_id];
      if (r) addPart(r.parts, role, text);
    });
    await events.onRunFinished(({ run_id, outcome }) => {
      const r = this.runs[run_id];
      if (!r) return;
      r.outcome = outcome;
      this.showProgress();
      r.current = null;
      // Keep finished runs briefly so views can show the result.
      setTimeout(
        () => {
          delete this.runs[run_id];
          this.logs.delete(run_id);
        },
        r.info.source === "test" ? 600_000 : 1500,
      );
    });
    // Only now that events come in: anything after this is in them.
    if (live) await Promise.all(going.map((info) => this.catchUp(info.run_id)));
  }

  /**
   * Fills in a run that was already going when this window opened (or
   * reloaded): what it has said, the step it's on and what that step has
   * written, whether it waits for you, and its log so far. What events
   * brought meanwhile is newer, so it wins.
   */
  private async catchUp(runId: string) {
    const [now, log] = await Promise.all([
      commands.runLive(runId).catch(() => null),
      commands.readRunLog(runId, true).catch(() => null),
    ]);
    const r = this.runs[runId];
    const seen = this.seenSince.get(runId) ?? new Set<string>();
    this.seenSince.delete(runId);
    if (!r || r.outcome) return;
    if (now) {
      const size = (ps: { text: string }[]) => ps.reduce((n, p) => n + p.text.length, 0);
      // Rust's copy is everything said up to when it was read; events
      // since are in this window's copy too.
      if (size(now.said) >= size(r.parts)) r.parts = now.said.map((p) => ({ role: p.role, text: p.text }));
      for (const [block, state] of Object.entries(now.blocks)) r.blocks[block] ??= state;
      if (!seen.has("block_state") && now.block) {
        r.current = now.block;
        r.currentLabel = now.label;
        r.streaming = now.streaming + r.streaming;
        this.queueStatus(runId, now.block, now.label);
      }
      if (!seen.has("asked") && !seen.has("answered")) r.waitingForYou = now.waiting;
      if (now.pausing) r.pausing = true;
      if (!seen.has("progress") && now.progress.steps > 0) r.progress = now.progress;
      if (now.waiting && !seen.has("answered")) {
        r.activity.push({ kind: "notice", block: now.block ?? "", text: "Waiting for your answer…" });
      }
    }
    // Rust's copy has everything logged up to when it was read.
    const logged = log?.filter(inChat) ?? [];
    if (logged.length && logged.length >= (this.logs.get(runId)?.length ?? 0)) {
      this.logs.set(runId, logged.slice(-CHAT_STEPS));
      r.logged++;
    }
  }

  private add(info: RunInfo, startedMs: number) {
    this.runs[info.run_id] = {
      info,
      blocks: {},
      current: null,
      currentLabel: "",
      streaming: "",
      outputs: {},
      replies: [],
      activity: [],
      outcome: null,
      waitingForYou: false,
      logged: 0,
      // A resumed run's timer goes on from where it paused.
      startedMs: startedMs - (info.resumed_ms ?? 0),
      pane: [],
      parts: [],
      pausing: false,
      progress: null,
    };
  }

  /** Asks a chat run to pause after its current block. */
  async pause(runId: string) {
    const r = this.runs[runId];
    if (r) r.pausing = true;
    try {
      await commands.pauseRun(runId);
    } catch (e) {
      if (r) r.pausing = false;
      throw e;
    }
  }

  private queueStatus(run: string, block: string, label: string | null) {
    const now = performance.now();
    if (label !== null) {
      this.statusQueue.push({ run, block, label, start: now });
      return;
    }
    for (let i = this.statusQueue.length - 1; i >= 0; i--) {
      const u = this.statusQueue[i];
      if (u.run === run && u.block === block && u.end === undefined) {
        u.end = now;
        break;
      }
    }
  }

  /**
   * Reads the queued status updates (the Sessions panel calls this every
   * half second): for each working run, the step that ran longest in the
   * last `windowMs`. Blocks that come and go in a moment never show, and a
   * run between steps keeps its last status, so the panel stays calm.
   */
  takeStatus(windowMs = 500): Map<string, string> {
    const now = performance.now();
    const from = now - windowMs;
    const best = new Map<string, { label: string; time: number }>();
    for (const u of this.statusQueue) {
      const running = u.end === undefined;
      const time = Math.min(u.end ?? now, now) - Math.max(u.start, from);
      if (!running && time < 50) continue;
      const b = best.get(u.run);
      if (!b || time >= b.time) best.set(u.run, { label: u.label, time });
    }
    this.statusQueue = this.statusQueue.filter((u) => (u.end === undefined || u.end > from) && this.runs[u.run]);
    const out = new Map<string, string>();
    for (const r of this.active) {
      const id = r.info.run_id;
      const label = r.pausing
        ? "Pausing"
        : r.waitingForYou
          ? "Waiting for you"
          : (best.get(id)?.label ?? this.shown.get(id) ?? "Working");
      out.set(id, label);
    }
    this.shown = new Map([...out].filter(([, l]) => l !== "Waiting for you"));
    return out;
  }

  /**
   * Fills in a run's pane from Rust's copy (`run_pane`), for a window that
   * opened after the run had already shown lines. Rust's copy always has
   * at least what this window got from events.
   */
  seedPane(runId: string, lines: string[]) {
    const r = this.runs[runId];
    if (r && lines.length > r.pane.length) r.pane = lines;
  }

  get active(): RunView[] {
    return Object.values(this.runs).filter((r) => !r.outcome);
  }

  /** A scheduled job running as this agent, if any. */
  /** The agent's jobs that are running (in the background, beside its chats). */
  jobsForAgent(agentId: string | null): RunView[] {
    return Object.values(this.runs).filter((r) => r.info.agent_id === agentId && r.info.source === "job" && !r.outcome);
  }

  /** A chat of this agent that's working, if any. */
  forAgent(agentId: string | null): RunView | undefined {
    return Object.values(this.runs).find((r) => r.info.agent_id === agentId && r.info.source === "chat" && !r.outcome);
  }

  /** The run of this chat, if it's working. */
  forChat(chatId: string | null): RunView | undefined {
    if (!chatId) return undefined;
    return Object.values(this.runs).find((r) => r.info.chat_id === chatId && !r.outcome);
  }
}

export const runs = new RunsStore();
