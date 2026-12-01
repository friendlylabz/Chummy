//! Shared app state. Rust is the single source of truth; windows read it
//! through commands and hear about changes through events.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use chummy_log::crypt::LogKey;
use chummy_log::runs::LogOptions;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, OnceLock, RwLock};

use chummy_local::engine::Engine;
use chummy_local::runtime::RuntimePaths;
use chummy_sandbox::Protected;
use chummy_scheduler::Manager;
use chummy_store::access::{Access, Secrets};
use chummy_store::secrets::SecretStore;
use chummy_store::{ChummyDirs, JsonDoc, Recovery};
use chummy_tools::sandbox::{ContainerSandbox, NativeSandbox, OpenShellSandbox};
use chummy_tools::{Health, SandboxBackend, SandboxKind, SandboxSettings, ToolHost, ToolPaths};
use serde::Serialize;
use tauri::{AppHandle, Emitter};

use crate::commands::jobs::AppJobs;
use crate::events;
use crate::settings::{self, Settings};
use crate::trust::TrustStore;
use chummy_agent::library::{Library, LoopSummary};
use chummy_flow::LoopFile;

/// Keychain service name for Chummy's secrets (or the vault's master key).
#[cfg_attr(test, allow(dead_code))]
pub const KEYCHAIN_SERVICE: &str = "com.friendlylabz.chummy";
/// The keychain entry holding the run log key.
pub const LOG_KEY_SECRET: &str = "log-key";
/// Keychain entry for the Hugging Face token.
pub const HF_TOKEN_KEY: &str = "huggingface";

pub use chummy_session::RunInfo;

pub struct AppState {
    pub dirs: ChummyDirs,
    pub protected: Protected,
    /// Every secret: in the vault (opened with a master key in the
    /// keychain, or a password) or each in the keychain.
    pub secrets: Arc<Secrets>,
    pub runtime: RuntimePaths,
    pub engine: Engine,
    pub library: Library,
    /// The loops that may run and be opened without a review. Opened
    /// again once Chummy is unlocked (its key is a secret).
    trust: RwLock<TrustStore>,
    /// Loops waiting in the Review window, by token.
    reviews: Mutex<crate::commands::review::Reviews>,
    settings: Mutex<Settings>,
    doc: JsonDoc<Settings>,
    /// Set if settings had to be recovered at startup.
    pub recovery: Option<Recovery>,
    /// Cancel flags for downloads in progress, by repo.
    pub downloads: Mutex<HashMap<String, Arc<AtomicBool>>>,
    /// Cancel flag for a runtime install in progress.
    pub runtime_install: Mutex<Option<Arc<AtomicBool>>>,
    /// Folders the user picked and confirmed, waiting to be attached to an
    /// agent, by one-time token. The UI only ever holds the token.
    pub picked_workspaces: Mutex<HashMap<String, PathBuf>>,
    /// Runs, paused runs, questions and the day's model use (shared with
    /// chummyd's way of running agents; see [`crate::platform`]).
    pub session: chummy_session::Session,
    /// Every agent's chats, in `chats/`.
    pub chats: chummy_session::FileChats,
    /// Paused chat runs, sealed in `paused/` (see [`chummy_store::paused`]).
    pub vault: chummy_store::paused::PauseVault,
    pub tool_paths: ToolPaths,
    /// The tool sandbox, created (Python compiled) on first use.
    tool_host: tokio::sync::Mutex<Option<Arc<ToolHost>>>,
    /// Set while the tool runtime is being set up.
    pub tools_installing: Mutex<bool>,
    /// The Container or OpenShell sandbox, built for the settings it was
    /// made with (rebuilt when they change). Native is built from the tool
    /// host each time.
    sandbox: Mutex<Option<(SandboxSettings, Arc<dyn SandboxBackend>)>>,
    /// The last check of the Container or OpenShell sandbox, for the
    /// settings it was made with.
    sandbox_health: Mutex<Option<(SandboxSettings, Health)>>,
    /// Set while a sandbox check runs.
    pub sandbox_checking: AtomicBool,
    /// `logs/runs`: one log per run of a loop.
    pub run_logs: PathBuf,
    /// The run log key, once read from (or made in) the keychain.
    log_key: Mutex<Option<chummy_log::crypt::LogKey>>,
    /// The job scheduler, started once the app is up.
    pub jobs: OnceLock<Manager<AppJobs>>,
    /// The channels (Settings → Channels), started once the app is up.
    pub channels: OnceLock<crate::channels::Channels>,
    /// Set once the user chose to quit, so closing windows really quits.
    pub quitting: AtomicBool,
    /// Whether the tray icon could be created (some Linux desktops have none).
    pub tray_ready: AtomicBool,
    /// Held while this copy of Chummy runs, so a second copy can't run the
    /// same jobs or write the same files.
    _instance: std::fs::File,
}

/// Returned by [`AppState::open`] when another copy of Chummy is running.
pub const ALREADY_RUNNING: &str = "Chummy is already running.";

/// What the main window needs to know before it unlocks chat.
#[derive(Debug, Clone, Copy, Serialize)]
pub struct SetupStatus {
    pub model_configured: bool,
    pub loop_configured: bool,
    pub agent_configured: bool,
}

impl AppState {
    /// Opens (creating if needed) the Chummy folder and loads settings.
    pub fn open(data_dir: &Path, extra_protected: &[&Path]) -> Result<Self, String> {
        let dirs = ChummyDirs::at(data_dir);
        dirs.create()
            .map_err(|e| format!("couldn't create the Chummy folder: {e}"))?;

        // The single-instance plugin normally stops a second copy first;
        // this lock is the backstop (e.g. without a session bus on Linux).
        let instance = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(dirs.root.join("chummy.lock"))
            .map_err(|e| format!("couldn't open the Chummy folder's lock: {e}"))?;
        if let Err(e) = instance.try_lock() {
            return Err(match e {
                std::fs::TryLockError::WouldBlock => ALREADY_RUNNING.to_string(),
                std::fs::TryLockError::Error(e) => format!("couldn't lock the Chummy folder: {e}"),
            });
        }

        let mut chummy: Vec<&Path> = vec![&dirs.root];
        chummy.extend_from_slice(extra_protected);
        let protected = Protected::for_current_user(&chummy);

        let doc = JsonDoc::<Settings>::new(&dirs.settings_file);
        // Version on disk before migration, so an upgraded file is rewritten.
        let disk_version = std::fs::read(&dirs.settings_file)
            .ok()
            .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
            .and_then(|v| v["version"].as_u64());
        let loaded = doc.load(settings::migrate).map_err(|e| e.to_string())?;
        let mut s = loaded.value;
        if s.active_agent
            .as_ref()
            .is_some_and(|a| s.agent(a).is_none())
        {
            s.active_agent = s.agents.first().map(|a| a.id.clone());
        }
        let outdated = disk_version.is_some_and(|v| v < settings::VERSION as u64);
        if loaded.recovery.is_some() || outdated || s.version != settings::VERSION {
            s.version = settings::VERSION;
            let _ = doc.save(&s);
        }

        let runtime = RuntimePaths::new(&dirs.runtime);
        let engine = Engine::new(&runtime.python, &runtime.engine_dir);
        let library = Library::new(&dirs.loops);
        library.upgrade_builtins();
        let secrets = Arc::new(Secrets::open(os_keychain(), &dirs.root, s.secret_access));
        // The vault says how it's locked; the settings follow.
        let access = secrets.access();
        if s.secret_access != access {
            s.secret_access = access;
            let _ = doc.save(&s);
        }
        let trust = TrustStore::open(
            &dirs.root.join("trusted-loops.json"),
            secrets.as_ref(),
            || library.prints(),
        );
        Ok(Self {
            secrets,
            library,
            trust: RwLock::new(trust),
            reviews: Mutex::new(HashMap::new()),
            engine,
            runtime,
            protected,
            settings: Mutex::new(s),
            doc,
            recovery: loaded.recovery,
            downloads: Mutex::new(HashMap::new()),
            runtime_install: Mutex::new(None),
            picked_workspaces: Mutex::new(HashMap::new()),
            session: chummy_session::Session::new(Arc::new(
                chummy_runner::usage::UsageLedger::open(&dirs.root.join("usage.json")),
            )),
            chats: chummy_session::FileChats::new(&dirs.chats),
            vault: chummy_store::paused::PauseVault::new(&dirs.paused),
            tool_paths: ToolPaths::new(&dirs.tools),
            tool_host: tokio::sync::Mutex::new(None),
            tools_installing: Mutex::new(false),
            sandbox: Mutex::new(None),
            sandbox_health: Mutex::new(None),
            sandbox_checking: AtomicBool::new(false),
            run_logs: dirs.logs.join("runs"),
            log_key: Mutex::new(None),
            jobs: OnceLock::new(),
            channels: OnceLock::new(),
            quitting: AtomicBool::new(false),
            tray_ready: AtomicBool::new(false),
            _instance: instance,
            dirs,
        })
    }

    pub fn settings(&self) -> Settings {
        lock(&self.settings).clone()
    }

    /// The loop library, with whether each loop is trusted.
    pub fn loops(&self) -> Vec<LoopSummary> {
        let mut list = self.library.list();
        for l in &mut list {
            l.trusted = !l.fingerprint.is_empty() && self.trust().is_trusted(&l.fingerprint);
        }
        list
    }

    /// The list of trusted loops.
    pub fn trust(&self) -> std::sync::RwLockReadGuard<'_, TrustStore> {
        self.trust.read().unwrap_or_else(|e| e.into_inner())
    }

    /// Opens the list of trusted loops again (once its key can be read).
    pub fn reopen_trust(&self) {
        let t = TrustStore::open(
            &self.dirs.root.join("trusted-loops.json"),
            self.secrets.as_ref(),
            || self.library.prints(),
        );
        *self.trust.write().unwrap_or_else(|e| e.into_inner()) = t;
    }

    /// The names of every secret Chummy keeps, worked out from the settings
    /// and the paused runs: how the secrets in the keychain are found when
    /// they're moved (the keychain can't list them).
    pub fn secret_names(&self) -> Vec<String> {
        let s = self.settings();
        let mut names: Vec<String> = vec![
            LOG_KEY_SECRET.into(),
            crate::trust::TRUST_KEY_SECRET.into(),
            HF_TOKEN_KEY.into(),
        ];
        names.extend(s.providers.iter().map(|p| p.secret_key()));
        for c in &s.channels {
            names.extend(crate::channels::secret_names(c));
        }
        names.extend(
            self.vault
                .list()
                .iter()
                .map(|(agent, chat)| chummy_store::paused::key_name(agent, chat)),
        );
        names.sort();
        names.dedup();
        names
    }

    /// Moves every secret to `to` (see [`Secrets::switch`]) and records the
    /// choice in the settings. Slow in password mode: call it off the main
    /// thread.
    pub fn switch_secrets(
        &self,
        app: &AppHandle,
        to: Access,
        password: Option<&str>,
    ) -> Result<usize, String> {
        let names = self.secret_names();
        let moved = self.secrets.switch(to, password, &names)?;
        *lock(&self.log_key) = None;
        chummy_log::system::log(
            chummy_log::system::Level::Warn,
            "security",
            "Secrets are now kept another way",
            &[
                ("access", &format!("{to:?}")),
                ("moved", &moved.to_string()),
            ],
        );
        self.update(app, |s| s.secret_access = to)?;
        Ok(moved)
    }

    pub fn lock_reviews(&self) -> std::sync::MutexGuard<'_, crate::commands::review::Reviews> {
        lock(&self.reviews)
    }

    /// Whether a loop may run and be opened without a review.
    pub fn trusted(&self, file: &LoopFile) -> bool {
        self.trust().is_trusted(&chummy_flow::fingerprint(file))
    }

    /// A library loop, refused if it isn't trusted.
    pub fn trusted_loop(&self, id: &str) -> Result<LoopFile, String> {
        let file = self.library.load(id)?;
        if !self.trusted(&file) {
            return Err(format!(
                "“{}” hasn't been reviewed, so it can't run or be edited yet. Open the loop editor and review it first.",
                file.name
            ));
        }
        Ok(file)
    }

    /// Applies `f` to the settings, saves them atomically, and tells every window.
    pub fn update<R>(
        &self,
        app: &AppHandle,
        f: impl FnOnce(&mut Settings) -> R,
    ) -> Result<R, String> {
        let (r, snapshot) = {
            let mut guard = lock(&self.settings);
            let mut next = guard.clone();
            let r = f(&mut next);
            self.doc.save(&next).map_err(|e| e.to_string())?;
            crate::settings::log_changes(&guard, &next);
            *guard = next.clone();
            (r, next)
        };
        let _ = app.emit(
            events::SETTINGS_CHANGED,
            crate::commands::general::settings_view(self, &snapshot),
        );
        self.broadcast_setup(app);
        Ok(r)
    }

    pub fn broadcast_setup(&self, app: &AppHandle) {
        let _ = app.emit(events::SETUP_CHANGED, self.setup_status());
    }

    pub fn setup_status(&self) -> SetupStatus {
        let s = lock(&self.settings);
        SetupStatus {
            model_configured: !s.providers.is_empty(),
            loop_configured: !self.library.list().is_empty(),
            agent_configured: !s.agents.is_empty(),
        }
    }

    /// The tool sandbox. The first call compiles the WebAssembly Python
    /// (cached on disk, so later starts are quick).
    pub async fn tool_host(&self) -> Result<Arc<ToolHost>, String> {
        let mut guard = self.tool_host.lock().await;
        if let Some(h) = guard.as_ref() {
            return Ok(h.clone());
        }
        if !chummy_tools::bundled::tools_were_set_up(&self.tool_paths)
            && chummy_tools::python_status(&self.tool_paths).is_none()
        {
            return Err("Tools aren't set up yet. Set them up in Settings → Tools.".into());
        }
        let paths = self.tool_paths.clone();
        let host = tokio::task::spawn_blocking(move || {
            // After an update, the app's own (newer) Python replaces the old one.
            chummy_tools::bundled::install(&paths)?;
            ToolHost::new(&paths, tools_http())
                .map_err(|e| format!("The tool sandbox couldn't start: {e}"))
        })
        .await
        .map_err(|e| e.to_string())??;
        let host = Arc::new(host);
        *guard = Some(host.clone());
        Ok(host)
    }

    /// The sandbox tool calls run in, for the current settings.
    pub async fn sandbox(&self) -> Result<Arc<dyn SandboxBackend>, String> {
        let s = self.settings().sandbox;
        if s.kind == SandboxKind::Native {
            // What the previous sandbox kept running goes.
            if let Some((_, old)) = lock(&self.sandbox).take() {
                tauri::async_runtime::spawn(async move { old.close().await });
            }
            return Ok(Arc::new(NativeSandbox::new(self.tool_host().await?)));
        }
        let mut cached = lock(&self.sandbox);
        if let Some((made_for, b)) = cached.as_ref()
            && *made_for == s
        {
            return Ok(b.clone());
        }
        let b = self.build_sandbox(&s)?;
        if let Some((_, old)) = cached.replace((s, b.clone())) {
            tauri::async_runtime::spawn(async move { old.close().await });
        }
        Ok(b)
    }

    /// Removes what the sandbox keeps running between calls (when Chummy
    /// quits): the containers kept for agents' folders.
    pub async fn close_sandbox(&self) {
        let old = lock(&self.sandbox).take();
        let limit = std::time::Duration::from_secs(20);
        if let Some((_, b)) = old {
            let _ = tokio::time::timeout(limit, b.close()).await;
        }
        let s = self.settings().sandbox;
        if s.kind == SandboxKind::Container
            && let Ok(c) = ContainerSandbox::new(s.container, self.tool_paths.clone())
        {
            let _ = tokio::time::timeout(limit, c.remove_all_kept()).await;
        }
    }

    fn build_sandbox(&self, s: &SandboxSettings) -> Result<Arc<dyn SandboxBackend>, String> {
        let e = |e: chummy_tools::ToolError| e.to_string();
        Ok(match s.kind {
            SandboxKind::Native => unreachable!("native is built from the tool host"),
            SandboxKind::Container => Arc::new(
                ContainerSandbox::new(s.container.clone(), self.tool_paths.clone()).map_err(e)?,
            ),
            SandboxKind::Openshell => Arc::new(
                OpenShellSandbox::new(
                    s.openshell.clone(),
                    self.tool_paths.clone(),
                    self.tool_paths.cache.join("openshell"),
                )
                .map_err(e)?,
            ),
        })
    }

    /// Drops the cached Container or OpenShell sandbox (after its sandboxes
    /// were removed), so the next call starts fresh.
    pub fn forget_sandbox(&self) {
        *lock(&self.sandbox) = None;
        *lock(&self.sandbox_health) = None;
    }

    /// A Container sandbox for `opts` (to get its image).
    pub fn container(
        &self,
        opts: chummy_tools::sandbox::ContainerOptions,
    ) -> Result<ContainerSandbox, String> {
        ContainerSandbox::new(opts, self.tool_paths.clone()).map_err(|e| e.to_string())
    }

    /// The OpenShell sandbox for the current settings.
    pub fn openshell(&self) -> Result<OpenShellSandbox, String> {
        OpenShellSandbox::new(
            self.settings().sandbox.openshell,
            self.tool_paths.clone(),
            self.tool_paths.cache.join("openshell"),
        )
        .map_err(|e| e.to_string())
    }

    /// What's known about the sandbox now, without checking again. Native
    /// is always current; the others are as last checked (or "not checked
    /// yet", which offers no tools until a check passes).
    pub fn sandbox_health(&self, s: &SandboxSettings) -> Health {
        if s.kind == SandboxKind::Native {
            return NativeSandbox::health(&self.tool_paths);
        }
        match lock(&self.sandbox_health).as_ref() {
            Some((made_for, h)) if made_for == s => h.clone(),
            _ => Health::unknown(s.kind),
        }
    }

    /// Checks the sandbox now and remembers the answer.
    pub async fn check_sandbox(&self) -> Health {
        let s = self.settings().sandbox;
        if s.kind == SandboxKind::Native {
            return NativeSandbox::health(&self.tool_paths);
        }
        let h = match self.sandbox().await {
            Ok(b) => b.check().await,
            Err(e) => Health::problem(s.kind, e),
        };
        // Only keep it if the settings didn't change meanwhile.
        if self.settings().sandbox == s {
            *lock(&self.sandbox_health) = Some((s, h.clone()));
        }
        h
    }

    /// Whether a secret is set, without reading it (cheap: see
    /// `Secrets::has`).
    pub fn has_secret(&self, key: &str) -> bool {
        self.secrets.has(key)
    }

    /// The run log key from the keychain. With `create`, a new one is made
    /// (and saved there) if there's none yet.
    pub fn log_key(&self, create: bool) -> Result<Option<LogKey>, String> {
        let mut cached = lock(&self.log_key);
        if let Some(k) = cached.as_ref() {
            return Ok(Some(k.clone()));
        }
        let stored = self
            .secrets
            .get(LOG_KEY_SECRET)
            .map_err(|e| format!("Your secrets couldn't be read: {e}"))?;
        let key = match stored {
            Some(s) => LogKey::from_base64(&s)?,
            None if create => {
                let k = LogKey::generate()?;
                self.secrets
                    .set(LOG_KEY_SECRET, &k.to_base64())
                    .map_err(|e| format!("The log key couldn't be saved: {e}"))?;
                chummy_log::system::log(
                    chummy_log::system::Level::Info,
                    "security",
                    "Made a new log key and saved it with your secrets",
                    &[("fingerprint", &k.fingerprint())],
                );
                k
            }
            None => return Ok(None),
        };
        *cached = Some(key.clone());
        Ok(Some(key))
    }

    /// Replaces the run log key (after an import).
    pub fn set_log_key(&self, key: LogKey) -> Result<(), String> {
        self.secrets
            .set(LOG_KEY_SECRET, &key.to_base64())
            .map_err(|e| format!("The log key couldn't be saved: {e}"))?;
        *lock(&self.log_key) = Some(key);
        Ok(())
    }

    /// How to write a new run's log, or `None` for no log. A log that should
    /// be encrypted but can't be (no keychain) isn't written at all.
    pub fn run_log_options(&self) -> Option<LogOptions> {
        let logging = self.settings().logging;
        let detail = logging.runs.detail()?;
        let key = if logging.encrypt {
            match self.log_key(true) {
                Ok(k) => k,
                Err(e) => {
                    chummy_log::system::log(
                        chummy_log::system::Level::Warn,
                        "security",
                        "This run isn't logged: its log should be encrypted, but there's no log key",
                        &[("error", &e)],
                    );
                    return None;
                }
            }
        } else {
            None
        };
        Some(LogOptions { detail, key })
    }
}

/// Paused chat runs are sealed in `paused/` with a key per run that's kept
/// only with the secrets (never next to the run).
impl chummy_session::PausedStore for AppState {
    fn seal(&self, agent: &str, chat: &str, bytes: &[u8]) -> Result<(), String> {
        self.vault
            .seal(self.secrets.as_ref(), agent, chat, bytes)
            .map_err(|e| e.to_string())
    }

    fn open(
        &self,
        agent: &str,
        chat: &str,
    ) -> Result<Option<zeroize::Zeroizing<Vec<u8>>>, chummy_session::PausedOpenError> {
        use chummy_session::PausedOpenError;
        use chummy_store::paused::PauseError;
        self.vault
            .open(self.secrets.as_ref(), agent, chat)
            .map_err(|e| match e {
                PauseError::Untrusted(why) => PausedOpenError::Untrusted(why),
                e => PausedOpenError::Unavailable(e.to_string()),
            })
    }

    fn take(&self, agent: &str, chat: &str) -> Result<Option<zeroize::Zeroizing<Vec<u8>>>, String> {
        self.vault
            .take(self.secrets.as_ref(), agent, chat)
            .map_err(|e| e.to_string())
    }

    fn discard(&self, agent: &str, chat: &str) -> Result<(), String> {
        self.vault
            .discard(self.secrets.as_ref(), agent, chat)
            .map_err(|e| e.to_string())
    }

    fn discard_agent(&self, agent: &str) {
        self.vault.discard_agent(self.secrets.as_ref(), agent);
    }

    fn list(&self) -> Vec<(String, String)> {
        self.vault.list()
    }
}

/// The OS keychain (in tests, one in memory, so they never touch yours).
fn os_keychain() -> Arc<dyn SecretStore> {
    #[cfg(not(test))]
    {
        Arc::new(chummy_store::secrets::Keychain::new(KEYCHAIN_SERVICE))
    }
    #[cfg(test)]
    {
        Arc::new(chummy_store::secrets::MemorySecrets::default())
    }
}

/// The HTTP client for the tool runtime's downloads.
pub fn tools_http() -> reqwest::Client {
    chummy_http::builder()
        .connect_timeout(std::time::Duration::from_secs(15))
        .user_agent(concat!("Chummy/", env!("CARGO_PKG_VERSION")))
        .build()
        .unwrap_or_default()
}

/// Locks a mutex, recovering the data if a previous holder panicked.
pub fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_launch_is_not_ready_and_creates_the_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let state = AppState::open(&tmp.path().join("chummy"), &[]).unwrap();
        let status = state.setup_status();
        assert!(!status.agent_configured && !status.model_configured && !status.loop_configured);
        assert!(tmp.path().join("chummy/models").is_dir());
        assert!(tmp.path().join("chummy/chats").is_dir());
        assert!(state.recovery.is_none());
    }

    #[test]
    fn a_new_folder_keeps_secrets_in_a_vault_and_an_older_one_in_the_keychain() {
        let tmp = tempfile::tempdir().unwrap();
        let state = AppState::open(&tmp.path().join("new"), &[]).unwrap();
        assert_eq!(state.secrets.access(), Access::MasterKey);
        assert_eq!(state.settings().secret_access, Access::MasterKey);
        assert!(tmp.path().join("new/secrets.vault").exists());
        state.secrets.set(LOG_KEY_SECRET, "k").unwrap();
        assert!(state.secret_names().contains(&LOG_KEY_SECRET.to_string()));

        // A folder from before the setting: its secrets are in the keychain.
        let old = tmp.path().join("old");
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join("settings.json"), r#"{"version": 4}"#).unwrap();
        let state = AppState::open(&old, &[]).unwrap();
        assert_eq!(state.secrets.access(), Access::AllKeys);
        assert!(!old.join("secrets.vault").exists());
    }

    #[test]
    fn only_one_copy_opens_the_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let data = tmp.path().join("chummy");
        let first = AppState::open(&data, &[]).unwrap();
        assert_eq!(
            AppState::open(&data, &[]).err().as_deref(),
            Some(ALREADY_RUNNING)
        );
        drop(first);
        assert!(AppState::open(&data, &[]).is_ok());
    }

    #[test]
    fn v1_settings_upgrade_on_open() {
        let tmp = tempfile::tempdir().unwrap();
        let data = tmp.path().join("chummy");
        std::fs::create_dir_all(&data).unwrap();
        let v1 =
            serde_json::json!({ "version": 1, "workspace": { "path": "/tmp", "confirmed_at": 1 } });
        std::fs::write(data.join("settings.json"), v1.to_string()).unwrap();
        let state = AppState::open(&data, &[]).unwrap();
        assert_eq!(state.settings().version, settings::VERSION);
        let saved = std::fs::read_to_string(data.join("settings.json")).unwrap();
        assert!(!saved.contains("workspace"));
    }
}
