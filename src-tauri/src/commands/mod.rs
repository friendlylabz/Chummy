//! IPC commands. Every command must also be listed in `build.rs` and allowed in
//! the capability file of each window that may call it.
//!
//! Errors cross to the UI as plain, user-readable strings.

pub mod agent_setup;
pub mod agents;
pub mod asks;
pub mod channels;
pub mod chat;
pub mod chummyd;
pub mod general;
pub mod jobs;
pub mod local;
pub mod logs;
pub mod loops;
pub mod providers;
pub mod review;
pub mod sandbox;
pub mod secrets;
pub mod tools;

pub type CmdResult<T> = Result<T, String>;

pub(crate) fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

pub(crate) fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}
