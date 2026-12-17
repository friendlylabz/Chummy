/**
 * Typed bridge to the Rust backend. Every command and event the UI uses goes
 * through this file, so the IPC surface stays in one place.
 *
 * Keep in sync with src-tauri/src/commands/ and src-tauri/src/events.rs.
 *
 * Outside Tauri (plain `npm run dev` in a browser) calls fall back to
 * first-launch defaults, so the UI can be worked on without the Rust side.
 */
import { invoke, isTauri } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type { Generation, ModelOverrides } from "./generation";
export type { Generation, ModelOverrides } from "./generation";

// ---------------------------------------------------------------- types

export type Theme = "system" | "dark" | "light";
export type AppWindow = "editor" | "settings" | "automation" | "chummyd" | "logs" | "review";
export type ProviderKind =
  | "open_ai_compatible"
  | "open_ai"
  | "ollama"
  | "anthropic"
  | "gemini"
  | "local";
export type Precision = "half" | "int8" | "int4";


export interface LocalModel {
  repo: string;
  revision: string;
  dir_name: string;
  parser: string;
  precision: Precision;
}

export interface ProviderConfig {
  id: string;
  name: string;
  kind: ProviderKind;
  base_url: string;
  model: string;
  local?: LocalModel | null;
  temperature?: number | null;
  /** Tokens this model may use per day; `null` means no limit. */
  daily_tokens?: number | null;
  /** Longest answer, unless a model block sets its own. */
  max_tokens?: number;
  /** Context length the server reports for the model (`null`: it doesn't say). */
  context_max?: number | null;
  /** Context length set by the user (capped at `context_max`). */
  context_tokens?: number | null;
  /** When loops make room, in tokens (`null`: 80% of the context). */
  compact_at?: number | null;
  /** "Use model within app": Chummy may use it outside loops (chat titles…). Off by default. */
  use_in_app?: boolean;
  /** Reasoning effort, sampling, penalties, seed and stop sequences (unset: the server's default). */
  generation?: Generation;
}

export const DEFAULT_CONTEXT = 8192;
export const DEFAULT_COMPACT_PERCENT = 80;
export const MIN_CONTEXT = 512;

/** The context length in use (mirrors `ProviderConfig::context_window`). */
export function contextWindow(p: Pick<ProviderConfig, "context_max" | "context_tokens">): number {
  const max = p.context_max && p.context_max > 0 ? p.context_max : null;
  const mine = p.context_tokens && p.context_tokens > 0 ? p.context_tokens : null;
  // The user's setting wins, even past what the server reports.
  return mine ?? max ?? DEFAULT_CONTEXT;
}

/** When loops make room (mirrors `ProviderConfig::compact_threshold`). */
export function compactThreshold(p: Pick<ProviderConfig, "context_max" | "context_tokens" | "compact_at">): number {
  const w = contextWindow(p);
  return p.compact_at && p.compact_at > 0 ? Math.min(p.compact_at, w) : Math.floor((w * DEFAULT_COMPACT_PERCENT) / 100);
}

export const DEFAULT_DAILY_TOKENS = 1_000_000;
export const DEFAULT_MAX_TOKENS = 1024;

export interface ProviderView extends ProviderConfig {
  has_key: boolean;
}

export interface Workspace {
  path: string;
  confirmed_at: number;
}

export interface Agent {
  id: string;
  name: string;
  loop_id: string;
  model: string | null;
  workspace: Workspace;
  created_at: number;
  /** The agent's tool switchboard: the tools it may use, by name. */
  tools?: Record<string, AgentTool>;
  /** Per-loop block settings that replace the loop file's, by loop id. */
  loop_config?: Record<string, Overrides>;
  /** Changes to its model's settings; anything missing inherits the model's. */
  model_options?: ModelOverrides;
  /** Its run limits; anything missing is the default. Loops have none. */
  limits?: AgentLimits;
}

/** An agent's limits for one run: a whole number from 1 up, or `UNLIMITED` (missing: `DEFAULT_LIMITS`). */
export interface AgentLimits {
  max_steps?: number;
  max_llm_calls?: number;
  max_tool_calls?: number;
}
/** No limit (as Rust's `AgentLimits::UNLIMITED`). */
export const UNLIMITED = -1;
/** What a run gets when the agent doesn't say (as Rust's `RunLimits::default`). */
export const DEFAULT_LIMITS: Required<AgentLimits> = { max_steps: 10_000, max_llm_calls: 300, max_tool_calls: 300 };
/** The most a limit may be (the engine counts in 32 bits). */
export const LIMIT_MAX = 4_294_967_295;

/** One tool switched on for an agent. */
export interface AgentTool {
  /** Every use waits for the user's OK. */
  ask: boolean;
  /** It may go online (needs Internet access in Security and Privacy too). */
  network: boolean;
}

/** Block settings by block id (or `function/block`); `null` removes a key. */
export type Overrides = Record<string, Record<string, unknown>>;

export interface Settings {
  theme: Theme;
  agents: Agent[];
  active_agent: string | null;
  permissions: { network: boolean; tools: boolean; confirm_online_tools: boolean };
  providers: ProviderView[];
  default_provider: string | null;
  local: { device: string };
  hf_token_set: boolean;
  general: General;
  logging: Logging;
  sandbox: SandboxSettings;
}

/** How secrets are kept (Security and Privacy → Secrets). */
export type SecretAccess = "all_keys" | "master_key" | "password";
export interface SecretsStatus {
  access: SecretAccess;
  /** Waiting for the password. */
  locked: boolean;
  /** Why the secrets can't be used, if they can't. */
  problem: string | null;
  /** The secrets file was damaged or replaced and its backup was used. */
  recovered: boolean;
  /** How many secrets there are (not known for All keys in keychain). */
  count: number | null;
}

export type CloseAction = "ask" | "quit" | "tray";
export interface General {
  close: CloseAction;
  notifications: boolean;
  max_job_runs: number;
  /** Format replies as Markdown. */
  markdown: boolean;
  /** Show LaTeX math in replies. */
  math: boolean;
}

export type RunLogLevel = "off" | "summary" | "standard" | "verbose";
export type SystemLogLevel = "off" | "errors" | "warnings" | "info" | "debug";
export interface Logging {
  runs: RunLogLevel;
  encrypt: boolean;
  system: SystemLogLevel;
}
export interface LogKeyStatus {
  fingerprint: string | null;
  error: string | null;
}

/** What's going on, when the user closes or quits. */
export interface Activity {
  runs: number;
  waiting: number;
  scheduled: number;
  paused: boolean;
  tray: boolean;
  reason: "close" | "quit";
}

export interface SetupStatus {
  model_configured: boolean;
  loop_configured: boolean;
  agent_configured: boolean;
}

export interface AppInfo {
  version: string;
  data_dir: string;
  /** Chosen with --data-dir instead of the default. */
  data_dir_custom: boolean;
  /** Only you can open it. */
  data_dir_locked: boolean;
  /** Windows with --data-dir: others on the computer may be able to open it. */
  data_dir_maybe_shared: boolean;
  recovery: { kind: "used_backup" | "used_defaults"; reason: string } | null;
}

export interface Preset {
  id: string;
  label: string;
  kind: ProviderKind;
  base_url: string;
  needs_key: boolean;
  local: boolean;
  hint: string;
}

export type StepStatus = "pass" | "warn" | "fail" | "skipped";
export interface ProbeStep {
  name: string;
  status: StepStatus;
  detail: string;
  ms: number;
}
export interface ProbeReport {
  steps: ProbeStep[];
  models: string[];
  ok: boolean;
  /** The context length the server reports, if it does. */
  context?: number | null;
}
export interface TestOutcome {
  needs_runtime: boolean;
  report: ProbeReport | null;
}

export interface Gpu {
  name: string;
  vram_bytes: number;
}
export interface Hardware {
  os: string;
  arch: string;
  ram_bytes: number;
  nvidia: Gpu[];
  apple_silicon: boolean;
}

export interface Cell {
  precision: Precision;
  context: number;
  bytes: number;
}
export interface Fit {
  label: string;
  kind: "nvidia_gpu" | "apple_silicon" | "cpu_only";
  usable_bytes: number;
  best: Cell | null;
  this_computer: boolean;
}
export interface Estimates {
  shape: { params: number; layers: number; kv_heads: number; head_dim: number; max_context: number };
  table: Cell[];
  fits: Fit[];
}
export interface Check {
  label: string;
  status: "pass" | "warn" | "fail";
  detail: string;
}
export interface Inspection {
  repo: string;
  revision: string;
  architecture: string | null;
  parser: string | null;
  parser_label: string | null;
  params: number | null;
  context_length: number | null;
  files: { path: string; size: number }[];
  download_bytes: number;
  checks: Check[];
  ok: boolean;
  estimates: Estimates | null;
  recommended_precision: Precision;
  hardware: Hardware;
}

export interface RuntimeInfo {
  python: string;
  torch: string;
  transformers: string;
  device: string;
  gpu: string | null;
  cuda: string | null;
  installed_at: number;
}

export type EngineStatus =
  | { state: "stopped" }
  | { state: "loading"; model: string }
  | { state: "ready"; model: string; device: string }
  | { state: "failed"; error: string };

export interface InstalledModel {
  dir_name: string;
  manifest: { repo: string; revision: string; parser: string; files: string[]; bytes: number; downloaded_at: number };
}

export interface LocalStatus {
  runtime: RuntimeInfo | null;
  runtime_installing: boolean;
  runtime_download_gb: number;
  hardware: Hardware;
  hardware_summary: string;
  engine: EngineStatus;
  models: InstalledModel[];
  downloading: string[];
  hf_token_set: boolean;
  device: string;
}

export interface Progress {
  repo: string;
  file: string;
  file_index: number;
  file_count: number;
  done_bytes: number;
  total_bytes: number;
  bytes_per_sec: number;
}

export type DownloadEvent =
  | { kind: "progress"; progress: Progress }
  | { kind: "done"; repo: string; provider_id: string }
  | { kind: "failed"; repo: string; error: string }
  | { kind: "cancelled"; repo: string };

export interface RuntimeStep {
  index: number;
  count: number;
  phase: string;
  line: string | null;
}
export type RuntimeEvent =
  | { kind: "step"; step: RuntimeStep }
  | { kind: "done"; info: RuntimeInfo }
  | { kind: "failed"; error: string }
  | { kind: "cancelled" };

// ---- loops

export type ValueKind = "text" | "list" | "exchange" | "any";
export interface PortSpec {
  name: string;
  label: string;
  kind: ValueKind;
}
export interface Position {
  x: number;
  y: number;
}
export interface Block {
  id: string;
  type: string;
  label: string;
  position: Position;
  params: Record<string, unknown>;
  /** A note for people about what the block is for. */
  comment?: string;
}
/** A free-standing note on the canvas. */
export interface Note {
  id: string;
  text: string;
  position: Position;
  width?: number;
  height?: number;
}
export interface PortRef {
  block: string;
  port: string;
}
export interface Link {
  from: PortRef;
  to: PortRef;
  /** A short label shown on the path. */
  label?: string;
}
export interface FunctionInput {
  name: string;
  label: string;
  to: PortRef;
}
export interface FunctionOutput {
  name: string;
  label: string;
  from: PortRef;
}
export interface FunctionDef {
  id: string;
  name: string;
  description: string;
  inputs: FunctionInput[];
  outputs: FunctionOutput[];
  blocks: Block[];
  links: Link[];
  notes?: Note[];
}
export interface LoopFile {
  format: "chummy.loop";
  version: number;
  name: string;
  description: string;
  blocks: Block[];
  links: Link[];
  functions?: FunctionDef[];
  notes?: Note[];
}
export interface Issue {
  severity: "error" | "warning";
  block: string | null;
  /** The function the block is in, if any. */
  function?: string;
  message: string;
}
export interface BlockPorts {
  inputs: PortSpec[];
  outputs: PortSpec[];
}
export interface Analysis {
  ports: Record<string, BlockPorts>;
  functions: Record<string, { ports: BlockPorts; blocks: Record<string, BlockPorts> }>;
  issues: Issue[];
  ok: boolean;
}
export type ParamKind =
  | { kind: "text" }
  | { kind: "multiline" }
  | { kind: "number"; min: number; max: number; step: number }
  | { kind: "integer"; min: number; max: number }
  | { kind: "bool" }
  | { kind: "model" }
  | { kind: "choice"; options: { value: string; label: string }[] }
  | { kind: "roles" }
  | { kind: "tools" }
  | { kind: "generation" };
export type ParamSpec = ParamKind & { key: string; label: string; help: string; optional: boolean };
export type Category = "start" | "think" | "you" | "exchange" | "text" | "flow" | "workspace" | "memory" | "finish";
export interface BlockInfo {
  kind: string;
  label: string;
  category: Category;
  description: string;
  params: ParamSpec[];
  default_params: Record<string, unknown>;
  palette: boolean;
}
export interface Template {
  id: string;
  name: string;
  description: string;
  file: LoopFile;
}
export interface LoopSummary {
  id: string;
  name: string;
  description: string;
  blocks: number;
  ok: boolean;
  modified: number;
  /** SHA-256 of the loop as Chummy saves it (empty if it can't be opened). */
  fingerprint: string;
  /** On the list of trusted loops: may run and open without a review. */
  trusted: boolean;
}

// ---- loop reviews (mirror chummy_flow::review and commands/review.rs)

export type Origin = "you" | "history" | "author" | "model" | "files" | "tools" | "answers" | "errors";
export type FlagLevel = "serious" | "warning" | "note";

export interface ReviewBlock {
  id: string;
  label: string;
  kind: string;
  kind_label: string;
  function: string | null;
  comment: string;
}
export interface ReviewFlag {
  level: FlagLevel;
  kind: string;
  title: string;
  detail: string;
  blocks: number[];
  texts: number[];
}
export interface ReviewText {
  block: number | null;
  what: string;
  /** Hidden characters are shown as [U+…]. */
  text: string;
  flows: boolean;
  hidden: { at: number; code: string; name: string }[];
  urls: string[];
}
export interface ReviewCapability {
  key: string;
  title: string;
  detail: string;
  active: boolean;
}
export interface ReviewModel {
  block: number;
  system: string;
  prompt: string;
  reminder: string;
  model: string | null;
  tools: string;
  calls_tools: boolean;
  online: boolean;
  sees: Origin[];
  texts: number[];
  memory: string[];
}
export interface FlowStep {
  block: number;
  port: string;
  origins: Origin[];
  inputs: { port: string; label: string; from: number[] }[];
}
export interface LoopReview {
  name: string;
  description: string;
  fingerprint: string;
  block_count: number;
  function_count: number;
  blocks: ReviewBlock[];
  flags: ReviewFlag[];
  capabilities: ReviewCapability[];
  models: ReviewModel[];
  texts: ReviewText[];
  flows: { title: string; step: number }[];
  steps: FlowStep[];
  complete: boolean;
}
export interface ConfigChange {
  block: string;
  label: string;
  param: string;
  from: string | null;
  to: string | null;
}
export type ReviewSource =
  | { kind: "import"; file_name: string }
  | { kind: "library"; id: string }
  | { kind: "loop_config"; agent_id: string; agent_name: string; loop_id: string; changes: ConfigChange[] };
export interface ReviewView {
  token: string;
  source: ReviewSource;
  review: LoopReview;
  models: { id: string; name: string | null; base_url: string | null }[];
}

// ---- chat and runs

export interface ChatMessage {
  id: string;
  role: "user" | "assistant" | "notice" | "question" | "answer" | "interjection";
  text: string;
  at: number;
  /** A job's name, for questions that came from a job. */
  from?: string;
  run?: RunSummary;
}
/** A running run as a window needs it after opening or reloading. */
export interface RunLive {
  /** What it has said so far: replies, and questions with their answers. */
  said: { role: "assistant" | "question" | "answer" | "interjection"; text: string }[];
  /** The block running now, and its label. */
  block: string | null;
  label: string;
  /** What the current block's model call has written so far (its end). */
  streaming: string;
  /** A block is waiting for your answer. */
  waiting: boolean;
  blocks: Record<string, BlockState>;
  /** Asked to pause after its current block. */
  pausing: boolean;
  /** Its figures so far. */
  progress: Progress;
}

export interface RunInfo {
  run_id: string;
  agent_id: string | null;
  /** A chat run's chat, and its title. */
  chat_id?: string;
  chat_title?: string;
  title: string;
  source: "chat" | "test" | "job";
  job_id?: string;
  started_at: number;
  /** Whether it can be paused (chat runs). */
  pausable: boolean;
  /** For a resumed run: how long it worked before pausing, in ms. */
  resumed_ms?: number;
  /** Its loop has an Interjections block, so notes can be sent to it while it runs. */
  takes_notes: boolean;
}

/** A run that finished lately (three are kept for each agent). */
export interface RecentRun extends RunInfo {
  /** Unix seconds. */
  finished_at: number;
  status: "completed" | "failed" | "stopped" | "limit" | "paused" | "ended";
}

// ---- channels

/** How a channel field is answered. */
export type ChannelInput =
  | { input: "text" }
  | { input: "url" }
  | { input: "secret" }
  | { input: "lines" }
  | { input: "number"; min: number; max: number }
  | { input: "toggle" };

/** Something a kind of channel asks when one is set up. */
export type ChannelField = ChannelInput & {
  key: string;
  label: string;
  hint: string;
  placeholder: string;
  default: unknown;
  required: boolean;
  /** For addresses: there's a check that the server answers. */
  probe: string;
};

/** A kind of channel (Matrix, Telegram…): everything the forms need to know of it. */
export interface ChannelKindInfo {
  id: string;
  label: string;
  about: string;
  fields: ChannelField[];
  /** One channel can talk for several agents. */
  many_agents: boolean;
  /** People join by invitation: the button's words. */
  invites: string | null;
  /** People let in can be removed here. */
  removes_people: boolean;
}

/** A channel: a way to talk to agents from outside Chummy. */
export interface ChannelConfig {
  id: string;
  name: string;
  enabled: boolean;
  /** Its kind's id. */
  type: string;
  agents: string[];
  /** Tool approvals may be answered in the channel. */
  approvals: boolean;
  /** Its options, by field key (never secrets). */
  options: Record<string, unknown>;
}

/** Something a channel asks to check, then answer yes or no. */
export interface ChannelVerify {
  n: number;
  who: string;
  ask: string;
  items: [string, string][];
  yes: string;
  no: string;
  /** Saying yes is asked again natively, with this. */
  confirm: string | null;
}

/** An invitation code, how to use it, and when it stops working (Unix ms). */
export interface ChannelInvite {
  code: string;
  text: string;
  expires_at: number;
}

export interface ChannelLive {
  state: "" | "off" | "connecting" | "connected" | "problem";
  message: string | null;
  pending: ChannelVerify[];
  note: string | null;
  /** Its account, as people find it ("@helper_bot"). */
  account: string | null;
  invite: ChannelInvite | null;
}

/** Someone who may talk through a channel. */
export interface ChannelPerson {
  id: string;
  name: string;
  since: number;
}

export type ChannelView = ChannelConfig & {
  /** Its secret fields with something saved. */
  saved_secrets: string[];
  people: ChannelPerson[];
  /** One line about it, as its kind says it. */
  summary: string;
  live: ChannelLive;
};

/** A paused chat run, kept until its chat resumes or discards it. */
export interface PausedInfo {
  agent_id: string;
  chat_id: string;
  /** The run it carries on as: its response in the chat. */
  run_id: string;
  chat_title: string;
  /** Unix seconds. */
  paused_at: number;
  /** Why it paused itself (a model it couldn't reach); null: you paused it. */
  reason: string | null;
  /** Kept in the Chummy folder; false: in memory only (no system keychain). */
  saved: boolean;
  /** Its loop has an Interjections block, so notes can be sent to it. */
  takes_notes: boolean;
  /** Notes waiting for it, oldest first. */
  notes: string[];
}

/** Where a note went: to the running run, or kept for the paused one. */
export type Interjected = { to: "running" } | { to: "paused"; waiting: number };
export type BlockState = "waiting" | "running" | "done" | "failed";
export type FlowEvent =
  | { type: "block_state"; block: string; label: string; state: BlockState }
  | { type: "block_output"; block: string; port: string; preview: string }
  | { type: "llm_text"; block: string; text: string }
  | { type: "tool_call"; block: string; tool: string; arguments: string }
  | { type: "tool_result"; block: string; tool: string; preview: string; is_error: boolean }
  | { type: "notice"; block: string; text: string }
  | { type: "reply"; block: string; text: string }
  | { type: "pane"; block: string; text: string }
  | { type: "asked"; block: string; text: string }
  | { type: "answered"; block: string }
  | { type: "interjected"; block: string; notes: string[] }
  | ({ type: "step" } & StepLog)
  | ({ type: "model_call" } & ModelLog)
  | ({ type: "progress" } & Progress);

/** A run's figures so far, sent whenever one changes. */
export interface Progress {
  steps: number;
  llm_calls: number;
  tool_calls: number;
  /** Estimated tokens in the latest model call's context, and that model's
   *  context length (0: no model has answered yet). */
  context_tokens: number;
  context_window: number;
}

// ---------------------------------------------------------------- logs

/** A value as a log shows it (cut to a readable size). */
export interface LoggedValue {
  kind: "text" | "list" | "exchange";
  text: string;
  /** Characters in the whole value. */
  chars: number;
  /** Characters left out of `text`. */
  cut?: number;
  /** Items in a list, or messages in an exchange. */
  items?: number;
}
export interface PortLog {
  port: string;
  value: LoggedValue;
}
export type RunStepStatus = "done" | "caught" | "failed" | "stopped";
export interface StepLog {
  n: number;
  block: string;
  label: string;
  kind: string;
  function?: string;
  inputs: PortLog[];
  outputs: PortLog[];
  status: RunStepStatus;
  error?: string;
  started_at: number;
  ms: number;
}
export interface ModelLog {
  block: string;
  attempt: number;
  model?: string;
  tool_mode: string;
  tools?: string[];
  sent: LoggedValue;
  answer: LoggedValue;
  reasoning?: string;
  calls?: string[];
  started_at: number;
  ms: number;
}
export interface RunHeader {
  run_id: string;
  title: string;
  source: "chat" | "job" | "test";
  agent_id?: string;
  agent_name?: string;
  job_id?: string;
  loop_name: string;
  model?: string;
  message: string;
  started_at: number;
}
export interface RunEnd {
  ended_at: number;
  status: string;
  error?: string;
  block?: string;
  steps: number;
  llm_calls: number;
  tool_calls: number;
  replies: number;
  /** Estimated tokens the turn added to context. */
  tokens_added?: number;
  /** Estimated tokens in the latest model call's context, and its length. */
  context_tokens?: number;
  context_window?: number;
  /** The model's tokens used today, and today's allowance (none: no limit). */
  daily_used?: number;
  daily_allowed?: number | null;
}

/** One of an agent's chats. */
export interface ChatMeta {
  id: string;
  title: string;
  created_at: number;
  updated_at: number;
  messages: number;
  /** You named it: its first message and the model don't rename it. */
  named?: boolean;
}

/** An agent's chats (newest first) and the open one. */
export interface ChatIndex {
  version: number;
  active: string | null;
  chats: ChatMeta[];
}

/** A finished run, as kept with its chat message. */
export interface RunSummary {
  run_id?: string;
  status: string;
  steps: number;
  llm_calls: number;
  tool_calls?: number;
  /** How long the run took, in ms (missing on older replies). */
  ms?: number;
  /** Estimated tokens this turn added to context. */
  tokens?: number;
  /** Estimated tokens in the context at the end, and the model's context length. */
  context_tokens?: number;
  context_window?: number;
  /** The model's tokens used today when the reply came, and today's allowance. */
  daily_used?: number;
  daily_allowed?: number | null;
}
export type LogEntry =
  | ({ type: "start" } & RunHeader)
  | ({ type: "step" } & StepLog)
  | ({ type: "model" } & ModelLog)
  | { type: "tool_call"; at: number; block: string; tool: string; arguments: string }
  | { type: "tool_result"; at: number; block: string; tool: string; text: string; is_error: boolean }
  | { type: "notice"; at: number; block: string; text: string }
  | { type: "asked"; at: number; block: string; text: string }
  | { type: "answered"; at: number; block: string }
  | { type: "reply"; at: number; block: string; text: string }
  | { type: "interjected"; at: number; block: string; notes: string[] }
  | ({ type: "end" } & RunEnd)
  | { type: "unreadable"; lines: number; reason: string };
export interface RunListItem {
  header: RunHeader;
  end: RunEnd | null;
  bytes: number;
  day: string;
  encrypted: boolean;
  /** Why it can't be read here, if it can't. */
  locked: string | null;
  /** "completed", "stopped", "failed", "limit", "paused", "interrupted" or "running". */
  status: string;
}
export interface RunQuery {
  text?: string;
  full_text?: boolean;
  source?: string;
  status?: string;
  agent_id?: string;
  from_day?: string;
  to_day?: string;
  limit?: number;
}
export type LogLevel = "debug" | "info" | "warn" | "error";
export interface SysEntry {
  at: number;
  level: LogLevel;
  source: string;
  message: string;
  fields?: Record<string, string>;
}
export type RunStatus =
  | { status: "completed" }
  | { status: "stopped" }
  | { status: "limit_reached"; message: string }
  | { status: "failed"; block: string | null; error: string }
  | { status: "paused"; reason: string | null };
export interface RunOutcome {
  status: RunStatus;
  replies: string[];
  steps: number;
  llm_calls: number;
  tool_calls: number;
  waiting: string[];
}

// ---- tools

export interface ToolView {
  name: string;
  title: string;
  version: string;
  description: string;
  parameters: { properties?: Record<string, { type?: string; description?: string }>; required?: string[] };
  network: boolean;
  /** Marked "potentially unsafe" (the command tool). */
  risky: boolean;
  timeout_secs: number;
  dependencies: string[];
  packages: { name: string; version: string }[];
  builtin: boolean;
  /** Names of the agents that have it switched on. */
  agents: string[];
  /** What it needs from the sandbox beyond Python ("programs", "direct-network"). */
  needs: string[];
  requires_python: string | null;
  /** Why the chosen sandbox can't run it (shown greyed out). */
  unusable: string | null;
}
export interface ToolsStatus {
  runtime: { version: string; sha256: string } | null;
  python_version: string;
  python_bundled: boolean;
  installing: boolean;
  tools: ToolView[];
  builtin_count: number;
  sandbox: SandboxHealth;
}

// ---- sandbox

export type SandboxKind = "native" | "container" | "openshell";
export type ContainerEngine = "docker" | "podman";
/** How long a container lives: each call, each run, or while Chummy runs. */
export type Persistence = "none" | "run" | "app";
export interface SandboxSettings {
  kind: SandboxKind;
  container: {
    engine: ContainerEngine;
    /** Empty: Chummy finds it. Set only through the native picker. */
    program: string;
    image: string;
    /** The image ID Chummy runs, once you got the image. */
    approved_id: string | null;
    memory_mb: number;
    cpus: number;
    persistence: Persistence;
  };
  openshell: { program: string; image: string };
}
export interface SandboxHealth {
  kind: SandboxKind;
  ready: boolean;
  message: string;
  python: string | null;
  programs: boolean;
  details: string[];
  /** 0: not checked yet. */
  checked_at: number;
}
export interface SandboxStatus {
  settings: SandboxSettings;
  health: SandboxHealth;
  checking: boolean;
  kinds: { kind: SandboxKind; label: string; programs: boolean }[];
  default_image: string;
}
export type ProgramFor = "container" | "openshell";
export type ToolsProgress =
  | { type: "step"; message: string }
  | { type: "finished" }
  | { type: "failed"; error: string };
// ---- questions for the user

export type AskKind =
  | { kind: "question" }
  | { kind: "tool_approval"; tool: string; arguments: Record<string, unknown> }
  | { kind: "budget"; model: string; used: number; limit: number; extra: number };

export interface AgentLoopConfig {
  loop_id: string;
  file: LoopFile;
  overrides: Overrides;
  /** Overridden blocks the loop no longer has. */
  missing: string[];
}
export interface UsageView {
  provider_id: string;
  name: string;
  used: number;
  extra: number;
  calls: number;
  limit: number | null;
}
export type Ask = AskKind & { block: string; label: string; text: string };
export interface Pending {
  id: string;
  origin: {
    run_id: string;
    kind: "chat" | "test" | "job";
    agent_id?: string;
    chat_id?: string;
    job_id?: string;
    title: string;
  };
  ask: Ask;
  asked_at: number;
}
export type Answer = { kind: "text"; text: string } | { kind: "allow" } | { kind: "deny"; text: string };

// ---- jobs

export type Day = "mon" | "tue" | "wed" | "thu" | "fri" | "sat" | "sun";
export type Trigger =
  | { kind: "once"; at: string }
  | { kind: "every"; minutes: number }
  | { kind: "daily"; time: string; days: Day[] }
  | { kind: "folder"; path: string };
export interface Job {
  format: "chummy.job";
  version: number;
  id: string;
  name: string;
  description?: string;
  enabled: boolean;
  agent: string;
  loop?: string | null;
  message: string;
  file?: string | null;
  triggers: Trigger[];
  missed: "skip" | "run_once";
  time_limit_minutes: number;
  save_reply_to?: string | null;
  notify: "always" | "problems" | "never";
}
export type Cause =
  | { kind: "schedule"; due: number }
  | { kind: "catch_up"; due: number }
  | { kind: "manual" }
  | { kind: "file"; path: string };
export interface RunRecord {
  run_id: string;
  cause: Cause;
  status: "completed" | "failed" | "stopped" | "limit" | "missed" | "skipped";
  started_at: number;
  finished_at?: number;
  reply?: string;
  note?: string;
  llm_calls: number;
  tool_calls: number;
}
export interface JobView {
  job: Job;
  state: "running" | "queued" | "idle";
  run_id?: string;
  next_run?: number;
  last?: RunRecord;
  schedule: string[];
  watch_error?: string;
}
export interface JobsOverview {
  jobs: JobView[];
  paused: boolean;
  bad_files: { file: string; error: string }[];
}

export interface PickedWorkspace {
  token: string;
  path: string;
}

// ---- chummyd (mirror commands/chummyd.rs and chummy-bundle)

export interface ChummydAgentSource {
  id: string;
  name: string;
  loop_name: string;
  model: string | null;
  /** Its model is the built-in engine, which chummyd doesn't have. */
  builtin_engine: boolean;
  tools: string[];
  network: boolean;
}

export interface ChummydSources {
  agents: ChummydAgentSource[];
  jobs: { id: string; name: string; agent: string }[];
  time_zone: string;
}

export interface ChummydDraft {
  name: string;
  time_zone: string;
  max_runs: number;
  /** Messages each chat keeps (older ones are dropped). */
  chat_messages: number;
  /** Chats each agent keeps (the least recently used go first). */
  chats: number;
  agents: string[];
  jobs: string[];
  terminal: boolean;
  /** Approvals may be answered in the terminal. */
  terminal_approvals: boolean;
  /** Channels outside chummyd, of any kind. */
  channels: ChummydChannel[];
  message_text: boolean;
  /** An opened bundle this one replaces. */
  base?: string | null;
}

/** A channel in the bundle, as the window edits it. */
export interface ChummydChannel {
  id: string;
  name: string;
  type: string;
  agents: string[];
  approvals: boolean;
  options: Record<string, unknown>;
  /** Typed here, by field; empty keeps the opened bundle's. Never sent back. */
  secrets: Record<string, string>;
  /** The secret fields the opened bundle has. */
  saved_secrets: string[];
  /** Who each job reports to (job id → a person's id in the channel). */
  reports: Record<string, string>;
}

export interface ChummydReport {
  errors: string[];
  warnings: string[];
}

export interface ChummydOpened {
  draft: ChummydDraft;
  missing: string[];
}

// ---------------------------------------------------------------- browser fallback

const inTauri = isTauri();

const mock = {
  settings: {
    theme: "system",
    permissions: { network: false, tools: false, confirm_online_tools: true },
    providers: [],
    default_provider: null,
    local: { device: "auto" },
    hf_token_set: false,
    agents: [],
    active_agent: null,
    tools: {},
    general: { close: "ask", notifications: true, max_job_runs: 1, markdown: true, math: true },
    logging: { runs: "verbose", encrypt: true, system: "info" },
    sandbox: {
      kind: "native",
      container: { engine: "docker", program: "", image: "python:3.14-slim", approved_id: null, memory_mb: 1024, cpus: 2, persistence: "none" },
      openshell: { program: "", image: "" },
    },
  } as Settings,
  listeners: new Set<(s: Settings) => void>(),
};

function mockHealth(): SandboxHealth {
  return {
    kind: "native",
    ready: true,
    message: "Tools run in WebAssembly, built into Chummy.",
    python: "3.14.7",
    programs: false,
    details: ["Python 3.14.7 for WebAssembly"],
    checked_at: Date.now(),
  };
}

function call<T>(cmd: string, args?: Record<string, unknown>, fallback?: () => T): Promise<T> {
  if (inTauri) return invoke<T>(cmd, args);
  if (fallback) return Promise.resolve(fallback());
  return Promise.reject(new Error(`${cmd} needs the desktop app`));
}

/** Turns whatever a command threw into a readable message. */
export function errorText(e: unknown): string {
  const s = typeof e === "string" ? e : e instanceof Error ? e.message : String(e);
  return s.charAt(0).toUpperCase() + s.slice(1);
}

// ---------------------------------------------------------------- commands

export const commands = {
  setupStatus: () =>
    call<SetupStatus>("setup_status", undefined, () => ({
      model_configured: false,
      loop_configured: false,
      agent_configured: false,
    })),
  openWindow: (window: AppWindow, section: string | null = null) =>
    call<void>("open_window", { window, section }, () => undefined),
  getSettings: () => call<Settings>("get_settings", undefined, () => mock.settings),
  setTheme: (theme: Theme) =>
    call<void>("set_theme", { theme }, () => {
      mock.settings = { ...mock.settings, theme };
      mock.listeners.forEach((cb) => cb(mock.settings));
    }),
  appInfo: () =>
    call<AppInfo>("app_info", undefined, () => ({
      version: "dev",
      data_dir: "(browser preview)",
      data_dir_custom: false,
      data_dir_locked: true,
      data_dir_maybe_shared: false,
      recovery: null,
    })),
  revealDataDir: () => call<void>("reveal_data_dir"),

  pickWorkspace: (agentId: string | null) =>
    call<PickedWorkspace | null>("pick_workspace", { agentId }, () => null),
  saveAgent: (
    agent: { id: string; name: string; loop_id: string; model: string | null },
    workspaceToken: string | null,
  ) => call<string>("save_agent", { agent, workspaceToken }),
  deleteAgent: (id: string) => call<boolean>("delete_agent", { id }),
  setActiveAgent: (id: string) => call<void>("set_active_agent", { id }),
  /** Saves an agent's tool switchboard; returns what was saved (less where a
   *  confirmation was declined). */
  setAgentAccess: (agentId: string, tools: Record<string, AgentTool>, approvals: string[] = []) =>
    call<Record<string, AgentTool>>("set_agent_access", { agentId, tools, approvals }, () => tools),
  /** For an agent being created: asks for what changing one tool's switches
   *  needs, when the switch is flipped. Returns what may be kept (null:
   *  leave it off) and approvals for `setAgentAccess` once it's created. */
  confirmTemplateTool: (agentName: string, workspace: string | null, tool: string, had: AgentTool | null, want: AgentTool) =>
    call<{ tool: AgentTool | null; approvals: string[] }>(
      "confirm_template_tool",
      { change: { agent_name: agentName, workspace, tool, had, want } },
      () => ({ tool: want, approvals: [] }),
    ),
  agentLoopConfig: (agentId: string) => call<AgentLoopConfig>("agent_loop_config", { agentId }),
  setAgentBlockConfig: (agentId: string, block: string, params: Record<string, unknown> | null) =>
    call<void>("set_agent_block_config", { agentId, block, params }),
  /** Saves an agent's changes to its model's settings (`{}`: inherit all). */
  setAgentModelOptions: (agentId: string, options: ModelOverrides) =>
    call<void>("set_agent_model_options", { agentId, options }),
  setAgentLimits: (agentId: string, limits: AgentLimits) => call<void>("set_agent_limits", { agentId, limits }),
  exportAgentLoopConfig: (agentId: string) =>
    call<boolean>("export_agent_loop_config", { agentId }, () => false),
  importAgentLoopConfig: (agentId: string) =>
    call<number | null>("import_agent_loop_config", { agentId }, () => null),
  usageToday: () => call<UsageView[]>("usage_today", undefined, () => []),

  blockCatalog: () => call<BlockInfo[]>("block_catalog", undefined, () => []),
  loopTemplates: () => call<Template[]>("loop_templates", undefined, () => []),
  listLoops: () => call<LoopSummary[]>("list_loops", undefined, () => []),
  loadLoop: (id: string) => call<LoopFile>("load_loop", { id }),
  analyzeLoop: (file: LoopFile) => call<Analysis>("analyze_loop", { file }),
  saveLoop: (id: string | null, file: LoopFile) => call<string>("save_loop", { id, file }),
  /** Adds the recommended loop (Chummy assistant), or finds it. Returns its id. */
  addRecommendedLoop: () => call<string>("add_recommended_loop", undefined, () => "chummy-assistant"),
  deleteLoop: (id: string) => call<boolean>("delete_loop", { id }),
  /** The new loop's id; null if cancelled, or if the loop opened in the Review window first. */
  importLoop: () => call<string | null>("import_loop", undefined, () => null),
  /** Opens the Review window on a loop in the library that isn't trusted. */
  reviewLibraryLoop: (id: string) => call<void>("review_library_loop", { id }),
  getReview: (token: string) => call<ReviewView>("get_review", { token }),
  /** Asks natively, then trusts; closes the window. False if the user said no. */
  acceptReview: (token: string) => call<boolean>("accept_review", { token }, () => false),
  /** Drops the review and closes the window. */
  discardReview: (token: string) => call<void>("discard_review", { token }, () => undefined),
  exportLoop: (id: string) => call<boolean>("export_loop", { id }),

  listChats: (agentId: string) =>
    call<ChatIndex>("list_chats", { agentId }, () => {
      const c = { id: "c-demo", title: "New chat", created_at: 0, updated_at: 0, messages: 0 };
      return { version: 1, active: c.id, chats: [c] };
    }),
  newChat: (agentId: string) => call<ChatMeta>("new_chat", { agentId }),
  setActiveChat: (agentId: string, chatId: string) => call<void>("set_active_chat", { agentId, chatId }),
  deleteChat: (agentId: string, chatId: string) => call<boolean>("delete_chat", { agentId, chatId }),
  /** Names a chat (it keeps that name). */
  renameChat: (agentId: string, chatId: string, title: string) =>
    call<void>("rename_chat", { agentId, chatId, title }, () => undefined),
  deleteChatMessage: (agentId: string, chatId: string, messageId: string) =>
    call<void>("delete_chat_message", { agentId, chatId, messageId }),
  restoreChatMessage: (agentId: string, chatId: string, messageId: string) =>
    call<void>("restore_chat_message", { agentId, chatId, messageId }),
  getChat: (agentId: string, chatId: string) => call<ChatMessage[]>("get_chat", { agentId, chatId }, () => []),
  sendMessage: (agentId: string, chatId: string, text: string) =>
    call<string>("send_message", { agentId, chatId, text }),
  testRun: (file: LoopFile, agentId: string | null, message: string, overrides: Record<string, string>) =>
    call<string>("test_run", { file, agentId, message, overrides }),
  stopRun: (runId: string) => call<void>("stop_run", { runId }),
  /** Pauses a chat run after its current block. */
  pauseRun: (runId: string) => call<void>("pause_run", { runId }),
  /** Carries on a chat's paused run; returns the new run's id. */
  resumeRun: (agentId: string, chatId: string) => call<string>("resume_run", { agentId, chatId }),
  /** Sends a note to a chat's run (running or paused); its Interjections block adds it to the conversation. */
  interject: (agentId: string, chatId: string, note: string) =>
    call<Interjected>("interject", { agentId, chatId, note }),
  /** Throws away a chat's paused run, after asking; returns whether it did. */
  discardPaused: (agentId: string, chatId: string) => call<boolean>("discard_paused", { agentId, chatId }),
  listPaused: () => call<PausedInfo[]>("list_paused", undefined, () => []),
  searchRuns: (query: RunQuery) => call<RunListItem[]>("search_runs", { query }, () => []),
  /** A run's log; with `recent`, only what the chat shows (see `CHAT_STEPS`). */
  readRunLog: (runId: string, recent = false) => call<LogEntry[]>("read_run_log", { runId, recent }, () => []),
  systemLogDays: () => call<string[]>("system_log_days", undefined, () => []),
  readSystemLog: (day: string) => call<SysEntry[]>("read_system_log", { day }, () => []),
  revealLogs: () => call<void>("reveal_logs"),
  setLogging: (logging: Logging) => call<Logging>("set_logging", { logging }, () => logging),
  logKeyStatus: () =>
    call<LogKeyStatus>("log_key_status", undefined, () => ({ fingerprint: null, error: null })),
  exportLogKey: (passphrase: string) => call<boolean>("export_log_key", { passphrase }, () => false),
  importLogKey: (passphrase: string) => call<string | null>("import_log_key", { passphrase }, () => null),
  chummydSources: () =>
    call<ChummydSources>("chummyd_sources", undefined, () => ({ agents: [], jobs: [], time_zone: "UTC" })),
  chummydCheck: (draft: ChummydDraft) =>
    call<ChummydReport>("chummyd_check", { draft }, () => ({ errors: [], warnings: [] })),
  secretsStatus: () =>
    call<SecretsStatus>("secrets_status", undefined, () => ({
      access: "master_key",
      locked: false,
      problem: null,
      recovered: false,
      count: 0,
    })),
  /** Unlocks Chummy with its password. */
  unlockSecrets: (password: string) => call<void>("unlock_secrets", { password }),
  /** Keeps secrets another way (or with a new password); how many were moved. */
  saveSecrets: (access: SecretAccess, password: string | null) =>
    call<number>("save_secrets", { access, password }, () => 0),
  chummydPasswordProblem: (password: string) =>
    call<string | null>("chummyd_password_problem", { password }, () => null),
  chummydGeneratePassword: () => call<string>("chummyd_generate_password", undefined, () => "abcde-fghij-kmnpq-rstuv-wxyz2"),
  /** Picks a bundle and opens it with `password`; `null` if no file was picked. */
  chummydOpenBundle: (password: string) =>
    call<ChummydOpened | null>("chummyd_open_bundle", { password }, () => null),
  /** Exports the bundle (Rust warns and asks where); its path, or `null` if stopped. */
  chummydExport: (draft: ChummydDraft, password: string) =>
    call<string | null>("chummyd_export", { draft, password }, () => null),
  /** Opens a link from a reply, after Rust asks. */
  openLink: (url: string) => call<void>("open_link", { url }),
  listRuns: () => call<RunInfo[]>("list_runs", undefined, () => []),
  /** What a running run's Pane output blocks have shown, newest first. */
  runPane: (runId: string) => call<string[]>("run_pane", { runId }, () => []),
  /** What a running run has said and is doing now (null once it's over). */
  runLive: (runId: string) => call<RunLive | null>("run_live", { runId }, () => null),
  recentRuns: () => call<RecentRun[]>("recent_runs", undefined, () => []),

  /** Every kind of channel, for the forms. */
  channelKinds: () => call<ChannelKindInfo[]>("channel_kinds", undefined, () => []),
  /** Whether the server in an address field answers. */
  channelProbe: (kind: string, field: string, url: string) =>
    call<string>("channel_probe", { kind, field, url }, () => "It answers."),
  listChannels: () => call<ChannelView[]>("list_channels", undefined, () => []),
  /** Adds or changes a channel; `secrets` typed by field (empty keeps what's saved). Returns its id, or null if declined. */
  saveChannel: (channel: ChannelConfig, secrets: Record<string, string>) =>
    call<string | null>("save_channel", { channel, secrets }),
  /** Turning one on asks natively. Returns whether it's on. */
  setChannelEnabled: (id: string, enabled: boolean) => call<boolean>("set_channel_enabled", { id, enabled }),
  /** Asks natively first. False: cancelled. */
  deleteChannel: (id: string) => call<boolean>("delete_channel", { id }),
  /** The answer to what a channel asks (yes may be asked again natively). False: cancelled. */
  answerChannelPending: (channel: string, n: number, yes: boolean) =>
    call<boolean>("answer_channel_pending", { channel, n, yes }),
  channelInvite: (channel: string) => call<ChannelInvite>("channel_invite", { channel }),
  removeChannelPerson: (channel: string, person: string) =>
    call<void>("remove_channel_person", { channel, person }),
  setPermission: (kind: "network" | "tools" | "confirm_online_tools", enabled: boolean) =>
    call<boolean>("set_permission", { kind, enabled }, () => false),

  listPresets: () => call<Preset[]>("list_presets", undefined, () => []),
  saveProvider: (config: ProviderConfig, apiKey: string | null) =>
    call<string>("save_provider", { config, apiKey }),
  deleteProvider: (id: string) => call<void>("delete_provider", { id }),
  setDefaultProvider: (id: string) => call<void>("set_default_provider", { id }),
  listModels: (config: ProviderConfig, apiKey: string | null) =>
    call<string[]>("list_models", { config, apiKey }),
  testProvider: (config: ProviderConfig, apiKey: string | null) =>
    call<TestOutcome>("test_provider", { config, apiKey }),

  localStatus: () => call<LocalStatus>("local_status"),
  inspectModel: (repo: string) => call<Inspection>("inspect_model", { repo }),
  downloadModel: (repo: string, precision: Precision) => call<void>("download_model", { repo, precision }),
  cancelDownload: (repo: string) => call<void>("cancel_download", { repo }),
  deleteLocalModel: (dirName: string) => call<boolean>("delete_local_model", { dirName }),
  installRuntime: () => call<boolean>("install_runtime"),
  cancelRuntimeInstall: () => call<void>("cancel_runtime_install"),
  removeRuntime: () => call<boolean>("remove_runtime"),
  setHfToken: (token: string | null) => call<void>("set_hf_token", { token }),
  setLocalDevice: (device: string) => call<void>("set_local_device", { device }),
  stopEngine: () => call<void>("stop_engine"),
  engineLog: () => call<string[]>("engine_log", undefined, () => []),

  toolsStatus: () =>
    call<ToolsStatus>("tools_status", undefined, () => ({
      runtime: null,
      python_version: "3.14.10",
      python_bundled: true,
      installing: false,
      tools: [],
      builtin_count: 11,
      sandbox: mockHealth(),
    })),
  setupTools: () => call<boolean>("setup_tools", undefined, () => false),

  sandboxStatus: () =>
    call<SandboxStatus>("sandbox_status", undefined, () => ({
      settings: mock.settings.sandbox,
      health: mockHealth(),
      checking: false,
      kinds: [
        { kind: "native", label: "Native (WebAssembly)", programs: false },
        { kind: "container", label: "Container (Docker or Podman)", programs: true },
        { kind: "openshell", label: "NVIDIA OpenShell", programs: true },
      ],
      default_image: "python:3.14-slim",
    })),
  checkSandbox: () => call<SandboxHealth>("check_sandbox", undefined, mockHealth),
  /** Asks natively when switching to Container or OpenShell. False: cancelled. */
  setSandboxKind: (kind: SandboxKind) => call<boolean>("set_sandbox_kind", { kind }, () => true),
  setContainerOptions: (choice: { engine: ContainerEngine; image: string; memory_mb: number; cpus: number; persistence: Persistence }) =>
    call<void>("set_container_options", { choice }),
  /** Downloads the image (pull) or uses the local copy; asks first. */
  getContainerImage: (pull: boolean) => call<boolean>("get_container_image", { pull }, () => false),
  setOpenshellImage: (image: string) => call<void>("set_openshell_image", { image }),
  chooseSandboxProgram: (which: ProgramFor) => call<boolean>("choose_sandbox_program", { which }, () => false),
  clearSandboxProgram: (which: ProgramFor) => call<void>("clear_sandbox_program", { which }),
  removeOpenshellSandboxes: () => call<number | null>("remove_openshell_sandboxes", undefined, () => null),
  setGeneral: (general: General) => call<void>("set_general", { general }),

  listAsks: () => call<Pending[]>("list_asks", undefined, () => []),
  answerAsk: (id: string, answer: Answer) => call<void>("answer_ask", { id, answer }),
  closeActivity: () => call<Activity>("close_activity"),
  closeChoice: (choice: CloseAction, remember: boolean) => call<void>("close_choice", { choice, remember }),

  listJobs: () => call<JobsOverview>("list_jobs", undefined, () => ({ jobs: [], paused: false, bad_files: [] })),
  saveJob: (job: Job) => call<string>("save_job", { job }),
  deleteJob: (id: string) => call<void>("delete_job", { id }),
  setJobEnabled: (id: string, enabled: boolean) => call<void>("set_job_enabled", { id, enabled }),
  runJobNow: (id: string) => call<void>("run_job_now", { id }),
  stopJob: (id: string) => call<void>("stop_job", { id }),
  jobHistory: (id: string) => call<RunRecord[]>("job_history", { id }, () => []),
  setJobsPaused: (paused: boolean) => call<void>("set_jobs_paused", { paused }),
  importJob: () => call<string | null>("import_job", undefined, () => null),
  exportJob: (id: string) => call<boolean>("export_job", { id }),
};

// ---------------------------------------------------------------- events

function on<T>(name: string, cb: (payload: T) => void): Promise<UnlistenFn> {
  if (inTauri) return listen<T>(name, (e) => cb(e.payload));
  return Promise.resolve(() => {});
}

export const events = {
  onSettingsChanged(cb: (s: Settings) => void): Promise<UnlistenFn> {
    if (inTauri) return on("settings:changed", cb);
    mock.listeners.add(cb);
    return Promise.resolve(() => mock.listeners.delete(cb));
  },
  onSetupChanged: (cb: (s: SetupStatus) => void) => on("setup:changed", cb),
  onDownload: (cb: (e: DownloadEvent) => void) => on("local:download", cb),
  onRuntime: (cb: (e: RuntimeEvent) => void) => on("local:runtime", cb),
  onEngine: (cb: (e: EngineStatus) => void) => on("local:engine", cb),
  onLoopsChanged: (cb: (l: LoopSummary[]) => void) => on("loops:changed", cb),
  onRunStarted: (cb: (r: RunInfo) => void) => on("run:started", cb),
  onRunEvent: (cb: (e: { run_id: string; event: FlowEvent }) => void) => on("run:event", cb),
  onRunFinished: (cb: (e: { run_id: string; agent_id: string | null; outcome: RunOutcome }) => void) =>
    on("run:finished", cb),
  /** A chat run will pause after its current block. */
  onRunPausing: (cb: (e: { run_id: string }) => void) => on("run:pausing", cb),
  onPausedChanged: (cb: (p: PausedInfo[]) => void) => on("paused:changed", cb),
  /** Channels' connection state and verifications, by channel id. */
  onChannelsChanged: (cb: (live: Record<string, ChannelLive>) => void) => on("channels:changed", cb),
  /** A question and your answer, added to a running chat run's response. */
  onRunSaid: (cb: (e: { run_id: string; role: "question" | "answer" | "interjection"; text: string }) => void) =>
    on("run:said", cb),
  onChatMessage: (cb: (e: { agent_id: string; chat_id: string; message: ChatMessage }) => void) =>
    on("chat:message", cb),
  /** A run's figures changed on its messages (a resumed run is one response). */
  onChatRunUpdated: (cb: (e: { agent_id: string; chat_id: string; summary: RunSummary }) => void) =>
    on("chat:run_updated", cb),
  onChatMessageDeleted: (cb: (e: { agent_id: string; chat_id: string; message_id: string }) => void) =>
    on("chat:message_deleted", cb),
  onChatMessageRestored: (
    cb: (e: { agent_id: string; chat_id: string; message: ChatMessage; position: number }) => void,
  ) => on("chat:message_restored", cb),
  onChatsChanged: (cb: (e: { agent_id: string; index: ChatIndex }) => void) => on("chats:changed", cb),
  onToolsChanged: (cb: (s: ToolsStatus) => void) => on("tools:changed", cb),
  onSandboxChanged: (cb: (s: SandboxStatus) => void) => on("sandbox:changed", cb),
  onSecretsChanged: (cb: (s: SecretsStatus) => void) => on("secrets:changed", cb),
  onToolsProgress: (cb: (p: ToolsProgress) => void) => on("tools:progress", cb),
  onAsksChanged: (cb: (p: Pending[]) => void) => on("asks:changed", cb),
  onJobsChanged: (cb: (o: JobsOverview) => void) => on("jobs:changed", cb),
  /** The main window only: the user closed it or chose Quit. */
  onCloseRequested: (cb: (a: Activity) => void) => on("app:close-requested", cb),
  /** Another window asked this one to show a section. */
  onGoto: (cb: (section: string) => void) => on("window:goto", cb),
  onSystemLog: (cb: (e: SysEntry) => void) => on("log:system", cb),
};
