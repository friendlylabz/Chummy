//! Tools: setting up the sandbox and listing what's installed.
//!
//! Tools are off by default. Using one needs the Tools permission (Security
//! and Privacy) and the tool switched on for the agent (see
//! `agent_setup::set_agent_access`). A tool that asks for the internet also
//! needs the Internet permission and its internet switch for that agent.
//! There is no way to run a tool outside the sandbox.

use serde::Serialize;
use tauri::{AppHandle, Emitter, State, WebviewWindow};

use super::{CmdResult, err};
use crate::dialogs;
use crate::events;
use crate::state::{AppState, lock};

#[derive(Debug, Clone, Serialize)]
pub struct ToolView {
    #[serde(flatten)]
    pub manifest: chummy_tools::ToolManifest,
    /// Names of the agents that have this tool switched on.
    pub agents: Vec<String>,
    /// Why the chosen sandbox can't run it (shown greyed out), if it can't.
    pub unusable: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ToolsStatus {
    /// The WebAssembly Python, once installed.
    pub runtime: Option<chummy_tools::PythonInfo>,
    pub python_version: &'static str,
    /// This copy of Chummy includes the tools' Python (development builds may not).
    pub python_bundled: bool,
    pub installing: bool,
    pub tools: Vec<ToolView>,
    /// How many tools ship with Chummy.
    pub builtin_count: usize,
    /// The sandbox tools run in, as last checked.
    pub sandbox: chummy_tools::Health,
}

pub fn status(state: &AppState) -> ToolsStatus {
    let s = state.settings();
    let health = state.sandbox_health(&s.sandbox);
    ToolsStatus {
        runtime: chummy_tools::python_status(&state.tool_paths),
        python_version: chummy_tools::PYTHON_VERSION,
        python_bundled: chummy_tools::bundled::zip().is_ok(),
        installing: *lock(&state.tools_installing),
        tools: chummy_tools::installed(&state.tool_paths)
            .into_iter()
            .map(|m| ToolView {
                agents: s
                    .agents
                    .iter()
                    .filter(|a| a.tools.contains_key(&m.name))
                    .map(|a| a.name.clone())
                    .collect(),
                unusable: chummy_tools::unusable(&m, &health),
                manifest: m,
            })
            .collect(),
        builtin_count: chummy_tools::builtins().len(),
        sandbox: health,
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ToolsProgress {
    Step { message: String },
    Finished,
    Failed { error: String },
}

#[tauri::command(async)]
pub fn tools_status(state: State<'_, AppState>) -> ToolsStatus {
    status(&state)
}

/// Tells every window about the tools, and the sandbox (whose health
/// depends on the tool runtime too).
pub fn changed(app: &AppHandle, state: &AppState) {
    let _ = app.emit(events::TOOLS_CHANGED, status(state));
    let _ = app.emit(events::SANDBOX_CHANGED, super::sandbox::status(state));
}

/// At start-up, once tools are set up: installs built-in tools that are new
/// in this version of Chummy and reinstalls ones whose file changed, so an
/// update brings its tools without setting up again. Their switches stay as
/// they were, and new tools start off like every tool.
pub fn refresh_builtins(app: &AppHandle) {
    use tauri::Manager;
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let state = app.state::<AppState>();
        if chummy_tools::python_status(&state.tool_paths).is_none()
            && !chummy_tools::bundled::tools_were_set_up(&state.tool_paths)
        {
            return;
        }
        {
            let mut busy = lock(&state.tools_installing);
            if *busy {
                return;
            }
            *busy = true;
        }
        let result = async {
            let host = state.tool_host().await?;
            chummy_tools::install_builtins(&host, &mut |m| {
                let _ = app.emit(
                    events::TOOLS_PROGRESS,
                    ToolsProgress::Step { message: m.into() },
                );
            })
            .await
            .map_err(err)
        }
        .await;
        *lock(&state.tools_installing) = false;
        match result {
            Ok(_) => {
                let _ = app.emit(events::TOOLS_PROGRESS, ToolsProgress::Finished);
            }
            Err(e) => chummy_log::system::warn(
                "tools",
                format!("Couldn't update the built-in tools: {e}"),
            ),
        }
        changed(&app, &state);
    });
}

/// Unpacks the bundled WebAssembly Python and installs the built-in tools.
/// Asks first. Returns false if the user said no.
#[tauri::command]
pub async fn setup_tools(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, AppState>,
) -> CmdResult<bool> {
    if *lock(&state.tools_installing) {
        return Err("Tools are already being set up.".into());
    }
    chummy_tools::bundled::zip()?;
    let msg = format!(
        "Chummy will set up the Python {} for WebAssembly that comes with it, and download the few packages \
         its built-in tools need from PyPI (pinned, and checked against their hashes). Everything goes in the \
         Chummy folder.\n\nTools run in a sandbox that can only see the agent's workspace folder. Each tool \
         stays off until you switch it on for an agent.",
        chummy_tools::PYTHON_VERSION
    );
    if !dialogs::confirm(
        &app,
        window.label(),
        "Set up tools?",
        &msg,
        "Set up tools",
        false,
    )
    .await
    {
        return Ok(false);
    }
    *lock(&state.tools_installing) = true;
    changed(&app, &state);

    let app2 = app.clone();
    tauri::async_runtime::spawn(async move {
        use tauri::Manager;
        let state = app2.state::<AppState>();
        let emit = |p: ToolsProgress| {
            let _ = app2.emit(events::TOOLS_PROGRESS, p);
        };
        let result: Result<(), String> = async {
            emit(ToolsProgress::Step {
                message: "Unpacking Python".into(),
            });
            let paths = state.tool_paths.clone();
            tokio::task::spawn_blocking(move || chummy_tools::bundled::install(&paths))
                .await
                .map_err(|e| e.to_string())??;
            emit(ToolsProgress::Step {
                message: "Preparing the sandbox (only slow the first time)".into(),
            });
            let host = state.tool_host().await?;
            chummy_tools::install_builtins(&host, &mut |m| {
                emit(ToolsProgress::Step { message: m.into() })
            })
            .await
            .map_err(err)?;
            Ok(())
        }
        .await;
        *lock(&state.tools_installing) = false;
        match result {
            Ok(()) => emit(ToolsProgress::Finished),
            Err(e) => emit(ToolsProgress::Failed {
                // By character: an error can start with “ or be empty.
                error: {
                    let mut c = e.chars();
                    c.next()
                        .map(|f| f.to_uppercase().chain(c).collect())
                        .unwrap_or_else(|| "Setting up tools failed.".to_string())
                },
            }),
        }
        changed(&app2, &state);
    });
    Ok(true)
}
