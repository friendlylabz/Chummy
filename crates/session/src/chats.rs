//! Chats: each agent has any number of them, saved as they happen.
//!
//! The message types are shared; where chats are kept is the program's
//! choice (see [`crate::ChatStore`]). [`FileChats`] keeps them as files, the
//! way the app does. In the Chummy folder's `chats/`:
//! - `<agent id>/index.json`: the chats (id, title, times, message count)
//!   and which one is open;
//! - `<agent id>/<chat id>.json`: one chat's messages.
//!
//! Before pass 12 an agent had one chat, `chats/<agent id>.json`; it's moved
//! into the folder as the agent's first chat the first time it's read.
//!
//! Every read and write goes through one lock, so runs in different chats
//! (which may finish at the same moment) never lose each other's updates to
//! the index.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use chummy_store::JsonDoc;
use serde::{Deserialize, Serialize};

/// Chat history kept per chat; older messages are dropped.
pub const MAX_CHAT_MESSAGES: usize = 2000;

/// A chat's title until its first message gives it one.
pub const NEW_CHAT: &str = "New chat";

static LOCK: Mutex<()> = Mutex::new(());

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct RunSummary {
    /// The run's log (Logs window, and the step view under the message).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub run_id: String,
    pub status: String,
    pub steps: u32,
    pub llm_calls: u32,
    #[serde(default)]
    pub tool_calls: u32,
    /// How long the run took, start to finish, in milliseconds (0: not
    /// recorded, for replies saved before this was added).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub ms: u64,
    /// Estimated tokens this turn added to context.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub tokens: u64,
    /// Estimated tokens in the context at the end, and the model's context
    /// length (0: unknown).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub context_tokens: u64,
    #[serde(default, skip_serializing_if = "is_zero32")]
    pub context_window: u32,
    /// The model's tokens used today when the reply came, and today's
    /// allowance (`None`: no daily limit).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub daily_used: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub daily_allowed: Option<u64>,
}

fn is_zero(n: &u64) -> bool {
    *n == 0
}

fn is_zero32(n: &u32) -> bool {
    *n == 0
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ChatMessage {
    pub id: String,
    /// "user", "assistant", "notice" (errors, stops, limits), or
    /// "question" / "answer" (something a run asked, and the reply). Only
    /// "user" and "assistant" messages are the conversation the loop sees.
    pub role: String,
    pub text: String,
    pub at: u64,
    /// Who asked a question when it wasn't this chat (a job's name).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run: Option<RunSummary>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ChatLog {
    pub version: u32,
    pub messages: Vec<ChatMessage>,
}

/// One chat, as listed.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ChatMeta {
    pub id: String,
    pub title: String,
    /// Unix seconds.
    pub created_at: u64,
    pub updated_at: u64,
    #[serde(default)]
    pub messages: u32,
    /// You named it: its first message and the model don't rename it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub named: bool,
}

/// An agent's chats, newest first, and the open one.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct ChatIndex {
    pub version: u32,
    pub active: Option<String>,
    pub chats: Vec<ChatMeta>,
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn lock() -> std::sync::MutexGuard<'static, ()> {
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

fn new_id() -> String {
    format!("c-{}", chummy_store::random_id(6))
}

fn valid(id: &str) -> Result<(), String> {
    if chummy_agent::library::valid_id(id) {
        Ok(())
    } else {
        Err("Invalid id.".into())
    }
}

fn agent_dir(root: &Path, agent: &str) -> Result<PathBuf, String> {
    valid(agent)?;
    Ok(root.join(agent))
}

fn index_doc(root: &Path, agent: &str) -> Result<JsonDoc<ChatIndex>, String> {
    Ok(JsonDoc::new(agent_dir(root, agent)?.join("index.json")))
}

fn chat_doc(root: &Path, agent: &str, chat: &str) -> Result<JsonDoc<ChatLog>, String> {
    valid(chat)?;
    if chat == "index" {
        return Err("Invalid id.".into());
    }
    Ok(JsonDoc::new(
        agent_dir(root, agent)?.join(format!("{chat}.json")),
    ))
}

/// A title from a chat's first message: its first line, shortened.
pub fn title_from(text: &str) -> String {
    let line = text
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("");
    let mut t: String = line.chars().take(48).collect();
    if line.chars().count() > 48 {
        t = t.trim_end().to_string();
        t.push('…');
    }
    if t.is_empty() { NEW_CHAT.into() } else { t }
}

fn load_index(root: &Path, agent: &str) -> Result<ChatIndex, String> {
    Ok(index_doc(root, agent)?
        .load(|v| v)
        .map_err(|e| e.to_string())?
        .value)
}

fn save_index(root: &Path, agent: &str, mut ix: ChatIndex) -> Result<ChatIndex, String> {
    ix.version = 1;
    ix.chats.sort_by(|a, b| {
        b.updated_at
            .cmp(&a.updated_at)
            .then(b.created_at.cmp(&a.created_at))
    });
    std::fs::create_dir_all(agent_dir(root, agent)?).map_err(|e| e.to_string())?;
    index_doc(root, agent)?
        .save(&ix)
        .map_err(|e| e.to_string())?;
    Ok(ix)
}

fn blank(id: String) -> ChatMeta {
    let t = now();
    ChatMeta {
        id,
        title: NEW_CHAT.into(),
        created_at: t,
        updated_at: t,
        messages: 0,
        named: false,
    }
}

/// Moves a chat from before pass 12 (`chats/<agent>.json`) into the folder.
fn migrate_legacy(root: &Path, agent: &str, ix: &mut ChatIndex) -> Result<bool, String> {
    let legacy = root.join(format!("{agent}.json"));
    if !legacy.exists() {
        return Ok(false);
    }
    let log = JsonDoc::<ChatLog>::new(&legacy)
        .load(|v| v)
        .map_err(|e| e.to_string())?
        .value;
    let id = new_id();
    let doc = chat_doc(root, agent, &id)?;
    std::fs::create_dir_all(agent_dir(root, agent)?).map_err(|e| e.to_string())?;
    doc.save(&log).map_err(|e| e.to_string())?;
    let first = log.messages.iter().find(|m| m.role == "user");
    let last = log.messages.last().map(|m| m.at).unwrap_or_else(now);
    ix.chats.push(ChatMeta {
        id: id.clone(),
        title: first.map_or_else(|| NEW_CHAT.to_string(), |m| title_from(&m.text)),
        created_at: log.messages.first().map(|m| m.at).unwrap_or(last),
        updated_at: last,
        messages: log.messages.len() as u32,
        named: false,
    });
    ix.active.get_or_insert(id);
    let _ = std::fs::remove_file(&legacy);
    let mut bak = legacy.into_os_string();
    bak.push(".bak");
    let _ = std::fs::remove_file(bak);
    Ok(true)
}

/// An agent's chats. There's always at least one (a new, empty chat is made
/// if there are none), and `active` always names one of them.
pub fn index(root: &Path, agent: &str) -> Result<ChatIndex, String> {
    let _g = lock();
    index_locked(root, agent)
}

fn index_locked(root: &Path, agent: &str) -> Result<ChatIndex, String> {
    let mut ix = load_index(root, agent)?;
    let mut changed = migrate_legacy(root, agent, &mut ix)?;
    if ix.chats.is_empty() {
        let c = blank(new_id());
        ix.active = Some(c.id.clone());
        ix.chats.push(c);
        changed = true;
    }
    if !ix
        .active
        .as_ref()
        .is_some_and(|a| ix.chats.iter().any(|c| &c.id == a))
    {
        ix.active = ix
            .chats
            .iter()
            .max_by_key(|c| c.updated_at)
            .map(|c| c.id.clone());
        changed = true;
    }
    if changed {
        ix = save_index(root, agent, ix)?;
    }
    Ok(ix)
}

/// Makes a new, empty chat and opens it.
pub fn create(root: &Path, agent: &str) -> Result<(ChatMeta, ChatIndex), String> {
    let _g = lock();
    let mut ix = index_locked(root, agent)?;
    let c = blank(new_id());
    ix.active = Some(c.id.clone());
    ix.chats.push(c.clone());
    Ok((c, save_index(root, agent, ix)?))
}

/// Opens a chat.
pub fn set_active(root: &Path, agent: &str, chat: &str) -> Result<ChatIndex, String> {
    let _g = lock();
    let mut ix = index_locked(root, agent)?;
    if !ix.chats.iter().any(|c| c.id == chat) {
        return Err("That chat no longer exists.".into());
    }
    ix.active = Some(chat.to_string());
    save_index(root, agent, ix)
}

/// A chat's messages.
pub fn load(root: &Path, agent: &str, chat: &str) -> Result<Vec<ChatMessage>, String> {
    let _g = lock();
    Ok(chat_doc(root, agent, chat)?
        .load(|v| v)
        .map_err(|e| e.to_string())?
        .value
        .messages)
}

/// Adds a message to a chat (dropping the oldest past the limit) and
/// updates the chat's title, time and count. Returns the updated index.
pub fn append(
    root: &Path,
    agent: &str,
    chat: &str,
    message: &ChatMessage,
) -> Result<ChatIndex, String> {
    let _g = lock();
    let mut ix = index_locked(root, agent)?;
    let Some(meta) = ix.chats.iter_mut().find(|c| c.id == chat) else {
        return Err("That chat no longer exists.".into());
    };
    let doc = chat_doc(root, agent, chat)?;
    let mut log = doc.load(|v| v).map_err(|e| e.to_string())?.value;
    log.version = 2;
    log.messages.push(message.clone());
    if log.messages.len() > MAX_CHAT_MESSAGES {
        let extra = log.messages.len() - MAX_CHAT_MESSAGES;
        log.messages.drain(..extra);
    }
    doc.save(&log).map_err(|e| e.to_string())?;
    if meta.title == NEW_CHAT && !meta.named && message.role == "user" {
        meta.title = title_from(&message.text);
    }
    meta.updated_at = now();
    meta.messages = log.messages.len() as u32;
    save_index(root, agent, ix)
}

/// Deletes one message from a chat, so it's gone from the history the loop
/// sees too. Returns the updated index, the message and where it was, so it
/// can be put back (`restore_message`).
pub fn delete_message(
    root: &Path,
    agent: &str,
    chat: &str,
    message: &str,
) -> Result<(ChatIndex, ChatMessage, usize), String> {
    let _g = lock();
    let mut ix = index_locked(root, agent)?;
    let Some(meta) = ix.chats.iter_mut().find(|c| c.id == chat) else {
        return Err("That chat no longer exists.".into());
    };
    let doc = chat_doc(root, agent, chat)?;
    let mut log = doc.load(|v| v).map_err(|e| e.to_string())?.value;
    let Some(pos) = log.messages.iter().position(|m| m.id == message) else {
        return Err("That message is already gone.".into());
    };
    let removed = log.messages.remove(pos);
    log.version = 2;
    doc.save(&log).map_err(|e| e.to_string())?;
    meta.messages = log.messages.len() as u32;
    Ok((save_index(root, agent, ix)?, removed, pos))
}

/// Gives every message of a run the run's latest figures (a resumed run's
/// response stays one response, with figures for the whole run). Returns
/// whether any message was changed.
pub fn set_run_summary(
    root: &Path,
    agent: &str,
    chat: &str,
    summary: &RunSummary,
) -> Result<bool, String> {
    let _g = lock();
    let doc = chat_doc(root, agent, chat)?;
    let mut log = doc.load(|v| v).map_err(|e| e.to_string())?.value;
    let mut changed = false;
    for m in &mut log.messages {
        if let Some(r) = m.run.as_mut()
            && r.run_id == summary.run_id
            && r != summary
        {
            *r = summary.clone();
            changed = true;
        }
    }
    if changed {
        log.version = 2;
        doc.save(&log).map_err(|e| e.to_string())?;
    }
    Ok(changed)
}

/// Puts a deleted message back where it was (undo). `position` is clamped to
/// the chat's length. Returns the updated index and the position used.
pub fn restore_message(
    root: &Path,
    agent: &str,
    chat: &str,
    message: ChatMessage,
    position: usize,
) -> Result<(ChatIndex, usize), String> {
    let _g = lock();
    let mut ix = index_locked(root, agent)?;
    let Some(meta) = ix.chats.iter_mut().find(|c| c.id == chat) else {
        return Err("That chat no longer exists.".into());
    };
    let doc = chat_doc(root, agent, chat)?;
    let mut log = doc.load(|v| v).map_err(|e| e.to_string())?.value;
    if log.messages.iter().any(|m| m.id == message.id) {
        return Err("That message is already back.".into());
    }
    let pos = position.min(log.messages.len());
    log.messages.insert(pos, message);
    log.version = 2;
    doc.save(&log).map_err(|e| e.to_string())?;
    meta.messages = log.messages.len() as u32;
    Ok((save_index(root, agent, ix)?, pos))
}

/// Makes sure an agent has the chat `chat` (a channel's conversation, with
/// an id the channel chooses), making it with `title` if not. It isn't
/// opened. Returns the index and whether the chat was made.
pub fn ensure(
    root: &Path,
    agent: &str,
    chat: &str,
    title: &str,
) -> Result<(ChatIndex, bool), String> {
    valid(chat)?;
    let _g = lock();
    let mut ix = index_locked(root, agent)?;
    if ix.chats.iter().any(|c| c.id == chat) {
        return Ok((ix, false));
    }
    let mut meta = blank(chat.to_string());
    meta.title = title.to_string();
    ix.chats.push(meta);
    Ok((save_index(root, agent, ix)?, true))
}

/// Empties a chat, keeping its title. Returns the updated index.
pub fn clear(root: &Path, agent: &str, chat: &str) -> Result<ChatIndex, String> {
    let _g = lock();
    let mut ix = index_locked(root, agent)?;
    let Some(meta) = ix.chats.iter_mut().find(|c| c.id == chat) else {
        return Err("That chat no longer exists.".into());
    };
    let doc = chat_doc(root, agent, chat)?;
    let mut log = doc.load(|v| v).map_err(|e| e.to_string())?.value;
    log.version = 2;
    log.messages.clear();
    doc.save(&log).map_err(|e| e.to_string())?;
    meta.messages = 0;
    meta.updated_at = now();
    save_index(root, agent, ix)
}

/// Who renames a chat.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Namer {
    /// You: the name stays (see [`ChatMeta::named`]).
    You,
    /// Chummy (the model naming a chat after its first reply): not a chat
    /// you named.
    Chummy,
}

/// Renames a chat. Returns the updated index. Chummy doesn't rename a chat
/// you named (`Err`); a name of yours can't be blank.
pub fn rename(
    root: &Path,
    agent: &str,
    chat: &str,
    title: &str,
    by: Namer,
) -> Result<ChatIndex, String> {
    let _g = lock();
    let mut ix = index_locked(root, agent)?;
    let Some(meta) = ix.chats.iter_mut().find(|c| c.id == chat) else {
        return Err("That chat no longer exists.".into());
    };
    match by {
        Namer::Chummy if meta.named => return Err("You named that chat.".into()),
        Namer::You if title.trim().is_empty() => return Err("Give the chat a name.".into()),
        Namer::You => meta.named = true,
        Namer::Chummy => {}
    }
    meta.title = title_from(title);
    save_index(root, agent, ix)
}

/// Deletes a chat. If it was the last one, a new empty chat takes its place.
pub fn delete(root: &Path, agent: &str, chat: &str) -> Result<ChatIndex, String> {
    let _g = lock();
    let mut ix = index_locked(root, agent)?;
    let doc = chat_doc(root, agent, chat)?;
    ix.chats.retain(|c| c.id != chat);
    let path = doc.path().to_path_buf();
    let _ = std::fs::remove_file(&path);
    let mut bak = path.into_os_string();
    bak.push(".bak");
    let _ = std::fs::remove_file(bak);
    save_index(root, agent, ix)?;
    // Makes a new chat if that was the last one, and picks the open one.
    index_locked(root, agent)
}

/// Removes every chat of an agent (when the agent is deleted).
pub fn delete_agent(root: &Path, agent: &str) -> Result<(), String> {
    let _g = lock();
    let dir = agent_dir(root, agent)?;
    let _ = std::fs::remove_dir_all(dir);
    for name in [format!("{agent}.json"), format!("{agent}.json.bak")] {
        let _ = std::fs::remove_file(root.join(name));
    }
    Ok(())
}

/// Chats kept as files under one folder (see the top of this module).
#[derive(Debug, Clone)]
pub struct FileChats {
    pub root: PathBuf,
}

impl FileChats {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }
}

impl crate::ChatStore for FileChats {
    fn index(&self, agent: &str) -> Result<ChatIndex, String> {
        index(&self.root, agent)
    }

    fn load(&self, agent: &str, chat: &str) -> Result<Vec<ChatMessage>, String> {
        load(&self.root, agent, chat)
    }

    fn append(&self, agent: &str, chat: &str, message: &ChatMessage) -> Result<ChatIndex, String> {
        append(&self.root, agent, chat, message)
    }

    fn ensure(&self, agent: &str, chat: &str, title: &str) -> Result<Option<ChatIndex>, String> {
        let (ix, made) = ensure(&self.root, agent, chat, title)?;
        Ok(made.then_some(ix))
    }

    fn clear(&self, agent: &str, chat: &str) -> Result<ChatIndex, String> {
        clear(&self.root, agent, chat)
    }

    fn delete_message(
        &self,
        agent: &str,
        chat: &str,
        message: &str,
    ) -> Result<(ChatIndex, ChatMessage, usize), String> {
        delete_message(&self.root, agent, chat, message)
    }

    fn set_run_summary(
        &self,
        agent: &str,
        chat: &str,
        summary: &RunSummary,
    ) -> Result<bool, String> {
        set_run_summary(&self.root, agent, chat, summary)
    }
}

/// Chats kept in memory, to be saved elsewhere as a whole (chummyd seals
/// them in its state): [`MemoryChats::snapshot`] and
/// [`MemoryChats::from_snapshot`]. Each chat keeps at most `max_messages`,
/// and each agent at most `max_chats` (the least recently used go first).
pub struct MemoryChats {
    agents: Mutex<BTreeMap<String, AgentChats>>,
    max_messages: usize,
    max_chats: usize,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct AgentChats {
    index: ChatIndex,
    chats: BTreeMap<String, Vec<ChatMessage>>,
}

impl MemoryChats {
    pub fn new(max_messages: usize, max_chats: usize) -> Self {
        Self {
            agents: Mutex::new(BTreeMap::new()),
            max_messages: max_messages.max(1),
            max_chats: max_chats.max(1),
        }
    }

    /// Chats from a snapshot; something that doesn't read as one starts
    /// empty.
    pub fn from_snapshot(
        snapshot: serde_json::Value,
        max_messages: usize,
        max_chats: usize,
    ) -> Self {
        let c = Self::new(max_messages, max_chats);
        if let Ok(a) = serde_json::from_value(snapshot) {
            *c.lock() = a;
        }
        c
    }

    pub fn snapshot(&self) -> serde_json::Value {
        serde_json::to_value(&*self.lock()).unwrap_or_default()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, BTreeMap<String, AgentChats>> {
        self.agents.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn ensure_chat(&self, agent: &str, chat: &str, title: &str) -> Result<bool, String> {
        valid(agent)?;
        valid(chat)?;
        let mut all = self.lock();
        let a = all.entry(agent.to_string()).or_default();
        if a.index.chats.iter().any(|c| c.id == chat) {
            return Ok(false);
        }
        let mut meta = blank(chat.to_string());
        meta.title = title.to_string();
        a.index.chats.push(meta);
        a.chats.insert(chat.to_string(), vec![]);
        a.index.active.get_or_insert_with(|| chat.to_string());
        self.prune(a);
        Ok(true)
    }

    fn clear_chat(&self, agent: &str, chat: &str) -> Result<(), String> {
        let mut all = self.lock();
        let a = all.get_mut(agent).ok_or("That chat no longer exists.")?;
        let meta = a
            .index
            .chats
            .iter_mut()
            .find(|c| c.id == chat)
            .ok_or("That chat no longer exists.")?;
        meta.messages = 0;
        meta.updated_at = now();
        a.chats.insert(chat.to_string(), vec![]);
        Ok(())
    }

    fn prune(&self, a: &mut AgentChats) {
        while a.index.chats.len() > self.max_chats {
            let Some(oldest) = a
                .index
                .chats
                .iter()
                .min_by_key(|c| c.updated_at)
                .map(|c| c.id.clone())
            else {
                break;
            };
            a.index.chats.retain(|c| c.id != oldest);
            a.chats.remove(&oldest);
            if a.index.active.as_deref() == Some(oldest.as_str()) {
                a.index.active = a.index.chats.first().map(|c| c.id.clone());
            }
        }
    }

    fn with_chat<R>(
        &self,
        agent: &str,
        chat: &str,
        f: impl FnOnce(&mut ChatMeta, &mut Vec<ChatMessage>) -> R,
    ) -> Result<(R, ChatIndex), String> {
        let mut all = self.lock();
        let a = all.get_mut(agent).ok_or("That chat no longer exists.")?;
        let meta = a
            .index
            .chats
            .iter_mut()
            .find(|c| c.id == chat)
            .ok_or("That chat no longer exists.")?;
        let msgs = a.chats.entry(chat.to_string()).or_default();
        let r = f(meta, msgs);
        Ok((r, a.index.clone()))
    }
}

impl crate::ChatStore for MemoryChats {
    fn index(&self, agent: &str) -> Result<ChatIndex, String> {
        valid(agent)?;
        Ok(self
            .lock()
            .get(agent)
            .map(|a| a.index.clone())
            .unwrap_or_default())
    }

    fn load(&self, agent: &str, chat: &str) -> Result<Vec<ChatMessage>, String> {
        Ok(self.with_chat(agent, chat, |_, m| m.clone())?.0)
    }

    fn ensure(&self, agent: &str, chat: &str, title: &str) -> Result<Option<ChatIndex>, String> {
        self.ensure_chat(agent, chat, title)?
            .then(|| self.index(agent))
            .transpose()
    }

    fn clear(&self, agent: &str, chat: &str) -> Result<ChatIndex, String> {
        self.clear_chat(agent, chat)?;
        self.index(agent)
    }

    fn append(&self, agent: &str, chat: &str, message: &ChatMessage) -> Result<ChatIndex, String> {
        let max = self.max_messages;
        Ok(self
            .with_chat(agent, chat, |meta, msgs| {
                msgs.push(message.clone());
                if msgs.len() > max {
                    let extra = msgs.len() - max;
                    msgs.drain(..extra);
                }
                if meta.title == NEW_CHAT && !meta.named && message.role == "user" {
                    meta.title = title_from(&message.text);
                }
                meta.updated_at = now();
                meta.messages = msgs.len() as u32;
            })?
            .1)
    }

    fn delete_message(
        &self,
        agent: &str,
        chat: &str,
        message: &str,
    ) -> Result<(ChatIndex, ChatMessage, usize), String> {
        let ((removed, pos), ix) = self
            .with_chat(agent, chat, |meta, msgs| {
                let pos = msgs.iter().position(|m| m.id == message)?;
                let removed = msgs.remove(pos);
                meta.messages = msgs.len() as u32;
                Some((removed, pos))
            })
            .and_then(|(r, ix)| {
                r.map(|r| (r, ix))
                    .ok_or_else(|| "That message is already gone.".to_string())
            })?;
        Ok((ix, removed, pos))
    }

    fn set_run_summary(
        &self,
        agent: &str,
        chat: &str,
        summary: &RunSummary,
    ) -> Result<bool, String> {
        Ok(self
            .with_chat(agent, chat, |_, msgs| {
                let mut changed = false;
                for m in msgs.iter_mut() {
                    if let Some(r) = m.run.as_mut()
                        && r.run_id == summary.run_id
                        && r != summary
                    {
                        *r = summary.clone();
                        changed = true;
                    }
                }
                changed
            })?
            .0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn msg(role: &str, text: &str) -> ChatMessage {
        ChatMessage {
            id: new_id(),
            role: role.into(),
            text: text.into(),
            at: 5,
            from: None,
            run: None,
        }
    }

    fn tmp() -> PathBuf {
        let d = std::env::temp_dir().join(format!("chummy-chats-{}", new_id()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn an_agent_always_has_a_chat_and_new_ones_open() {
        let root = tmp();
        let ix = index(&root, "a1").unwrap();
        assert_eq!(ix.chats.len(), 1);
        assert_eq!(ix.chats[0].title, NEW_CHAT);
        assert_eq!(ix.active.as_deref(), Some(ix.chats[0].id.as_str()));
        // Reading again doesn't make another.
        assert_eq!(index(&root, "a1").unwrap(), ix);
        let (c, ix2) = create(&root, "a1").unwrap();
        assert_eq!(ix2.chats.len(), 2);
        assert_eq!(ix2.active.as_deref(), Some(c.id.as_str()));
        set_active(&root, "a1", &ix.chats[0].id).unwrap();
        assert_eq!(index(&root, "a1").unwrap().active, ix.active);
        assert!(set_active(&root, "a1", "c-nope").is_err());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_chat_you_name_keeps_its_name() {
        let root = tmp();
        let c = index(&root, "a1").unwrap().chats[0].id.clone();
        // Chummy may name a chat you haven't.
        let ix = rename(&root, "a1", &c, "Trip ideas", Namer::Chummy).unwrap();
        assert_eq!(
            (ix.chats[0].title.as_str(), ix.chats[0].named),
            ("Trip ideas", false)
        );
        // Yours: blank isn't a name; a name stays, whatever comes later.
        assert!(rename(&root, "a1", &c, "  ", Namer::You).is_err());
        rename(&root, "a1", &c, "New chat", Namer::You).unwrap();
        let ix = append(&root, "a1", &c, &msg("user", "Plan my trip")).unwrap();
        assert_eq!(
            (ix.chats[0].title.as_str(), ix.chats[0].named),
            ("New chat", true)
        );
        assert!(rename(&root, "a1", &c, "Something else", Namer::Chummy).is_err());
        let ix = rename(&root, "a1", &c, "  Lisbon in May\nsecond line", Namer::You).unwrap();
        assert_eq!(ix.chats[0].title, "Lisbon in May");
        // Kept as such.
        assert!(index(&root, "a1").unwrap().chats[0].named);
        // Chats saved before names were yours read as not named.
        let old: ChatMeta = serde_json::from_str(
            r#"{"id":"c1","title":"x","created_at":1,"updated_at":1,"messages":0}"#,
        )
        .unwrap();
        assert!(!old.named);
        assert!(!serde_json::to_string(&old).unwrap().contains("named"));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn messages_title_and_order() {
        let root = tmp();
        let first = index(&root, "a1").unwrap().chats[0].id.clone();
        let (second, _) = create(&root, "a1").unwrap();
        append(
            &root,
            "a1",
            &first,
            &msg("user", "\n  Plan my trip to Lisbon in May please\nmore"),
        )
        .unwrap();
        let ix = append(&root, "a1", &first, &msg("assistant", "Sure.")).unwrap();
        let c = ix.chats.iter().find(|c| c.id == first).unwrap();
        assert_eq!(c.title, "Plan my trip to Lisbon in May please");
        assert_eq!(c.messages, 2);
        assert_eq!(load(&root, "a1", &first).unwrap().len(), 2);
        assert!(load(&root, "a1", &second.id).unwrap().is_empty());
        // A later message doesn't rename it.
        let ix = append(&root, "a1", &first, &msg("user", "Another thing")).unwrap();
        assert_eq!(
            ix.chats.iter().find(|c| c.id == first).unwrap().title,
            "Plan my trip to Lisbon in May please"
        );
        assert_eq!(title_from(&"x".repeat(60)).chars().count(), 49);
        // Ids can't reach outside.
        assert!(load(&root, "a1", "../x").is_err());
        assert!(load(&root, "../a", &first).is_err());
        assert!(append(&root, "a1", "c-gone", &msg("user", "x")).is_err());
        std::fs::remove_dir_all(root).unwrap();

        // (was run_time_is_kept_and_optional)
        {
            // Replies saved before run times were recorded still load.
            let old: RunSummary =
                serde_json::from_str(r#"{"status":"completed","steps":3,"llm_calls":1}"#).unwrap();
            assert_eq!(old.ms, 0);
            assert!(serde_json::to_value(&old).unwrap().get("ms").is_none());
            let new = RunSummary { ms: 65_300, ..old };
            let v = serde_json::to_value(&new).unwrap();
            assert_eq!(v["ms"], 65_300);
            assert_eq!(serde_json::from_value::<RunSummary>(v).unwrap(), new);
        }
    }

    #[test]
    fn deleting_keeps_one_chat() {
        let root = tmp();
        let only = index(&root, "a1").unwrap().chats[0].id.clone();
        append(&root, "a1", &only, &msg("user", "hi")).unwrap();
        let ix = delete(&root, "a1", &only).unwrap();
        assert_eq!(ix.chats.len(), 1);
        assert_ne!(ix.chats[0].id, only);
        assert_eq!(ix.active.as_deref(), Some(ix.chats[0].id.as_str()));
        delete_agent(&root, "a1").unwrap();
        assert!(!root.join("a1").exists());
        std::fs::remove_dir_all(root).unwrap();

        // (was deleting_one_message)
        {
            let root = tmp();
            let c = index(&root, "a1").unwrap().chats[0].id.clone();
            let (a, b) = (msg("user", "keep me"), msg("assistant", "drop me"));
            append(&root, "a1", &c, &a).unwrap();
            append(&root, "a1", &c, &b).unwrap();
            let (ix, gone, pos) = delete_message(&root, "a1", &c, &a.id).unwrap();
            assert_eq!((ix.chats[0].messages, pos), (1, 0));
            assert_eq!(gone, a);
            assert_eq!(load(&root, "a1", &c).unwrap(), vec![b.clone()]);
            assert!(
                delete_message(&root, "a1", &c, &a.id).is_err(),
                "already gone"
            );
            assert!(delete_message(&root, "a1", "c-gone", &b.id).is_err());
            assert!(delete_message(&root, "a1", "../x", &b.id).is_err());
            // Undo puts it back where it was, once.
            let (ix, pos) = restore_message(&root, "a1", &c, gone.clone(), 0).unwrap();
            assert_eq!((ix.chats[0].messages, pos), (2, 0));
            assert_eq!(load(&root, "a1", &c).unwrap(), vec![a.clone(), b.clone()]);
            assert!(
                restore_message(&root, "a1", &c, gone, 0).is_err(),
                "already back"
            );
            // A position past the end is clamped.
            let (_, gone, _) = delete_message(&root, "a1", &c, &b.id).unwrap();
            let (_, pos) = restore_message(&root, "a1", &c, gone, 99).unwrap();
            assert_eq!(pos, 1);
            assert_eq!(load(&root, "a1", &c).unwrap(), vec![a, b]);
            std::fs::remove_dir_all(root).unwrap();
        }
    }

    #[test]
    fn chats_in_memory_carry_over_in_a_snapshot() {
        use crate::ChatStore;
        let c = MemoryChats::new(3, 2);
        assert!(c.index("a1").unwrap().chats.is_empty());
        assert!(
            c.append("a1", "c-1", &msg("user", "x")).is_err(),
            "no such chat"
        );
        assert!(c.ensure("a1", "c-1", NEW_CHAT).unwrap().is_some());
        assert!(
            c.ensure("a1", "c-1", NEW_CHAT).unwrap().is_none(),
            "only once"
        );
        assert!(c.ensure("../a", "c-1", NEW_CHAT).is_err());
        for t in ["one", "two", "three", "four"] {
            c.append("a1", "c-1", &msg("user", t)).unwrap();
        }
        let m = c.load("a1", "c-1").unwrap();
        assert_eq!(m.len(), 3, "capped");
        assert_eq!(c.index("a1").unwrap().chats[0].title, "one");
        let (_, gone, pos) = c.delete_message("a1", "c-1", &m[0].id).unwrap();
        assert_eq!((gone.text.as_str(), pos), ("two", 0));

        let again = MemoryChats::from_snapshot(c.snapshot(), 3, 2);
        assert_eq!(again.load("a1", "c-1").unwrap().len(), 2);
        again.clear("a1", "c-1").unwrap();
        assert!(again.load("a1", "c-1").unwrap().is_empty());
        // The least recently used chat goes past the limit.
        again.ensure("a1", "c-2", NEW_CHAT).unwrap();
        again.append("a1", "c-2", &msg("user", "hi")).unwrap();
        again.ensure("a1", "c-3", NEW_CHAT).unwrap();
        let ids: Vec<String> = again
            .index("a1")
            .unwrap()
            .chats
            .into_iter()
            .map(|c| c.id)
            .collect();
        assert_eq!(ids.len(), 2);
        assert!(ids.contains(&"c-3".to_string()));
        assert!(
            MemoryChats::from_snapshot(serde_json::json!(5), 3, 2)
                .snapshot()
                .as_object()
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn channel_chats_are_made_once_and_cleared_in_place() {
        let root = tmp();
        let (ix, made) = ensure(&root, "a1", "m-1", "Matrix: @a:hs").unwrap();
        assert!(made);
        assert!(ix.chats.iter().any(|c| c.id == "m-1"));
        let (_, made) = ensure(&root, "a1", "m-1", "other").unwrap();
        assert!(!made, "only once");
        assert!(ensure(&root, "a1", "../x", "t").is_err());
        append(&root, "a1", "m-1", &msg("user", "hello")).unwrap();
        let ix = clear(&root, "a1", "m-1").unwrap();
        let c = ix.chats.iter().find(|c| c.id == "m-1").unwrap();
        assert_eq!((c.messages, c.title.as_str()), (0, "Matrix: @a:hs"));
        assert!(load(&root, "a1", "m-1").unwrap().is_empty());
        assert!(clear(&root, "a1", "gone").is_err());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn the_old_single_chat_becomes_the_first() {
        let root = tmp();
        let old = ChatLog {
            version: 1,
            messages: vec![msg("user", "Hello there"), msg("assistant", "Hi.")],
        };
        JsonDoc::new(root.join("a1.json")).save(&old).unwrap();
        let ix = index(&root, "a1").unwrap();
        assert_eq!(ix.chats.len(), 1);
        assert_eq!(ix.chats[0].title, "Hello there");
        assert_eq!(ix.chats[0].messages, 2);
        assert_eq!(load(&root, "a1", &ix.chats[0].id).unwrap(), old.messages);
        assert!(!root.join("a1.json").exists());
        std::fs::remove_dir_all(root).unwrap();
    }
}
