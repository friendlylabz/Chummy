//! What an agent is, and the switches that decide what it may do.
//!
//! These types are stored in the app's settings and, later, in chummyd's
//! bundle, so their JSON shape is part of both formats: every field has a
//! default, and a change of meaning needs a migration in the format that
//! holds them.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// The folder an agent is locked to.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Workspace {
    /// Canonical path, validated when chosen and again whenever it is opened.
    pub path: PathBuf,
    /// Unix time the user confirmed it.
    pub confirmed_at: u64,
}

/// An agent: a loop, a model, and a workspace folder. Agents may share a
/// folder (or have one inside another's) after the user confirmed a warning.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Agent {
    pub id: String,
    pub name: String,
    /// Loop id (file name in `loops/`).
    pub loop_id: String,
    /// Model connection id; `None` uses the default model.
    #[serde(default)]
    pub model: Option<String>,
    pub workspace: Workspace,
    pub created_at: u64,
    /// The tools this agent may use, by name, each with its own switches.
    /// Each also needs Tools on in Security and Privacy; a loop block can
    /// only turn a tool off for itself.
    #[serde(default)]
    pub tools: BTreeMap<String, AgentTool>,
    /// Changed block settings, per loop id (Agent Loop Configuration).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub loop_config: BTreeMap<String, chummy_flow::Overrides>,
    /// This agent's changes to its model's settings (temperature, longest
    /// answer, reasoning effort, sampling…); anything not set inherits the
    /// model connection's. Applies to every model call the agent makes; a
    /// model block's own setting still wins.
    #[serde(default, skip_serializing_if = "chummy_llm::ModelOverrides::is_empty")]
    pub model_options: chummy_llm::ModelOverrides,
    /// This agent's run limits (steps, model calls, tool calls); anything
    /// not set is the default. Loops have none of their own.
    #[serde(default, skip_serializing_if = "AgentLimits::is_empty")]
    pub limits: AgentLimits,
}

/// An agent's limits for one run. Loops have none of their own: every run
/// of the agent has these. Each is a whole number from 1 up, or
/// [`AgentLimits::UNLIMITED`] (-1) for no limit; anything not set is the
/// default ([`chummy_flow::RunLimits::default`]).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AgentLimits {
    /// Most block steps in one run (`None`: the default).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_steps: Option<i64>,
    /// Most model calls in one run (`None`: the default).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_llm_calls: Option<i64>,
    /// Most tool calls in one run (`None`: the default).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_tool_calls: Option<i64>,
}

impl AgentLimits {
    /// No limit.
    pub const UNLIMITED: i64 = -1;

    pub fn is_empty(&self) -> bool {
        self.max_steps.is_none() && self.max_llm_calls.is_none() && self.max_tool_calls.is_none()
    }

    /// What's wrong, if anything, in words for the user.
    pub fn problem(&self) -> Option<String> {
        for (n, what) in [
            (self.max_steps, "steps"),
            (self.max_llm_calls, "model calls"),
            (self.max_tool_calls, "tool calls"),
        ] {
            if let Some(n) = n
                && n != Self::UNLIMITED
                && !(1..=i64::from(u32::MAX)).contains(&n)
            {
                return Some(format!(
                    "The most {what} in a run must be a whole number from 1 to {}, or -1 for no limit.",
                    u32::MAX
                ));
            }
        }
        None
    }

    /// The limits a run of this agent has.
    pub fn run_limits(&self) -> chummy_flow::RunLimits {
        let d = chummy_flow::RunLimits::default();
        let pick = |mine: Option<i64>, default: Option<u32>| match mine {
            None => default,
            Some(n) => u32::try_from(n).ok().filter(|n| *n >= 1),
        };
        chummy_flow::RunLimits {
            max_steps: pick(self.max_steps, d.max_steps),
            max_llm_calls: pick(self.max_llm_calls, d.max_llm_calls),
            max_tool_calls: pick(self.max_tool_calls, d.max_tool_calls),
        }
    }
}

impl Agent {
    /// This agent's changes to the loop `loop_id`.
    pub fn overrides(&self, loop_id: &str) -> chummy_flow::Overrides {
        self.loop_config.get(loop_id).cloned().unwrap_or_default()
    }
}

/// Everything beyond the workspace is off until the user turns it on.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Permissions {
    /// Agents and tools may use the internet.
    pub network: bool,
    /// Agents may run installed tools.
    pub tools: bool,
    /// Every call to a tool that can go online waits for the user's OK. On
    /// unless the user turns it off (which asks for confirmation).
    pub confirm_online_tools: bool,
}

impl Default for Permissions {
    fn default() -> Self {
        Self {
            network: false,
            tools: false,
            confirm_online_tools: true,
        }
    }
}

/// How an agent may use one of its tools. Both switches are off until the
/// user turns them on.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AgentTool {
    /// Ask the user before every call.
    pub ask: bool,
    /// It may use the internet (only for tools that ask for it; also needs
    /// Internet access in Security and Privacy).
    pub network: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_agents_limits_are_its_runs_limits() {
        let d = chummy_flow::RunLimits::default();
        assert_eq!(
            (d.max_steps, d.max_llm_calls, d.max_tool_calls),
            (Some(10_000), Some(300), Some(300))
        );
        // No upper bound, and -1 for no limit.
        let mine = AgentLimits {
            max_steps: Some(250_000),
            max_llm_calls: Some(7),
            max_tool_calls: Some(AgentLimits::UNLIMITED),
        };
        assert!(mine.problem().is_none() && AgentLimits::default().is_empty());
        let l = mine.run_limits();
        assert_eq!(
            (l.max_steps, l.max_llm_calls, l.max_tool_calls),
            (Some(250_000), Some(7), None)
        );
        let partly = AgentLimits {
            max_llm_calls: Some(7),
            ..Default::default()
        };
        assert_eq!(partly.run_limits().max_steps, Some(10_000));
        for n in [0, -2, i64::from(u32::MAX) + 1] {
            let bad = AgentLimits {
                max_steps: Some(n),
                ..Default::default()
            };
            assert!(bad.problem().unwrap().contains("steps"), "{n}");
        }
        // Saved only when set.
        let json = serde_json::to_value(partly).unwrap();
        assert_eq!(json, serde_json::json!({ "max_llm_calls": 7 }));
        let back: AgentLimits = serde_json::from_str(r#"{ "max_tool_calls": -1 }"#).unwrap();
        assert_eq!(back.run_limits().max_tool_calls, None);
    }
}
