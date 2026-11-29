//! Runs in progress.

use std::collections::VecDeque;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use serde::Serialize;

/// A loop run in progress.
#[derive(Debug, Clone, Serialize)]
pub struct RunInfo {
    pub run_id: String,
    pub agent_id: Option<String>,
    /// The chat a chat run belongs to, and its title.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chat_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chat_title: Option<String>,
    pub title: String,
    /// "chat", "test" or "job".
    pub source: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub job_id: Option<String>,
    pub started_at: u64,
    #[serde(skip)]
    pub cancel: Arc<AtomicBool>,
    /// Set to pause the run after its current block; only chat runs can
    /// pause.
    #[serde(skip)]
    pub pause: Option<Arc<AtomicBool>>,
    /// Whether it can pause (chat runs).
    pub pausable: bool,
    /// For a resumed run: how long it had already worked before it paused,
    /// in ms (the timer goes on from there).
    #[serde(default)]
    pub resumed_ms: u64,
    /// What the run's Pane output blocks have shown, oldest first (at most
    /// [`PANE_LINES`]).
    #[serde(skip)]
    pub pane: Arc<Mutex<VecDeque<String>>>,
    /// What a chat run has said and been told, in order: its replies (one
    /// part per stretch of replies), and questions with their answers.
    /// Saved to the chat as one response when the run ends.
    #[serde(skip)]
    pub said: Arc<Mutex<Vec<Said>>>,
    /// What it's doing now, for a window that opens (or reloads) while it
    /// runs.
    #[serde(skip)]
    pub live: Arc<Mutex<Live>>,
    /// Its loop has an Interjections block (a chat run), so notes can be
    /// sent to it while it runs.
    pub takes_notes: bool,
    /// Notes sent to it that its Interjections block hasn't taken yet.
    #[serde(skip)]
    pub notes: chummy_runner::Interjections,
}

/// What a run is doing now (see [`RunInfo::live`]).
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Live {
    /// The block running now, and its label.
    pub block: Option<String>,
    pub label: String,
    /// What the current block's model call has written so far (its last
    /// [`STREAM_KEEP`] bytes or so).
    pub streaming: String,
    /// A block is waiting for the user's answer.
    pub waiting: bool,
    /// The latest state of every block that has done anything.
    pub blocks: std::collections::BTreeMap<String, chummy_flow::BlockState>,
    /// The run's figures so far (steps, calls, context).
    pub progress: chummy_flow::Progress,
}

/// About how much streamed text [`Live`] keeps.
pub const STREAM_KEEP: usize = 4000;

impl Live {
    /// Takes in a run's event.
    pub fn see(&mut self, event: &chummy_flow::Event) {
        use chummy_flow::{BlockState, Event};
        match event {
            Event::BlockState {
                block,
                label,
                state,
            } => {
                self.blocks.insert(block.clone(), *state);
                if *state == BlockState::Running {
                    self.block = Some(block.clone());
                    self.label = label.clone();
                    self.streaming.clear();
                } else if self.block.as_deref() == Some(block) {
                    self.block = None;
                }
            }
            Event::LlmText { text, .. } => {
                self.streaming.push_str(text);
                if self.streaming.len() > STREAM_KEEP * 2 {
                    let mut cut = self.streaming.len() - STREAM_KEEP;
                    while !self.streaming.is_char_boundary(cut) {
                        cut += 1;
                    }
                    self.streaming.drain(..cut);
                }
            }
            Event::Progress(p) => self.progress = *p,
            Event::Asked { .. } => self.waiting = true,
            Event::Answered { .. } => self.waiting = false,
            _ => {}
        }
    }
}

/// A running run as a window needs it after opening or reloading: what it
/// has said so far, and what it's doing now.
#[derive(Debug, Clone, Serialize)]
pub struct RunLive {
    pub said: Vec<Said>,
    #[serde(flatten)]
    pub live: Live,
    /// It was asked to pause after its current block.
    pub pausing: bool,
}

/// One part of a chat run's response.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Said {
    /// "assistant", "question", "answer" or "interjection" (a note the
    /// user sent during the run, once the run took it), as chat message
    /// roles.
    pub role: String,
    pub text: String,
}

impl Said {
    /// Adds a part, joining it to the last one when both are replies.
    pub fn push(parts: &mut Vec<Said>, role: &str, text: &str) {
        match parts.last_mut() {
            Some(last) if role == "assistant" && last.role == "assistant" => {
                last.text.push_str("\n\n");
                last.text.push_str(text);
            }
            _ => parts.push(Said {
                role: role.into(),
                text: text.into(),
            }),
        }
    }
}

/// Lines a run's pane keeps; older ones are dropped.
pub const PANE_LINES: usize = 500;

#[cfg(test)]
mod tests {
    use super::*;
    use chummy_flow::{BlockState, Event};

    fn state(block: &str, state: BlockState) -> Event {
        Event::BlockState {
            block: block.into(),
            label: format!("Doing {block}"),
            state,
        }
    }

    #[test]
    fn live_follows_the_run() {
        let mut l = Live::default();
        l.see(&state("a", BlockState::Running));
        l.see(&Event::LlmText {
            block: "a".into(),
            text: "Hel".into(),
        });
        l.see(&Event::LlmText {
            block: "a".into(),
            text: "lo".into(),
        });
        assert_eq!(
            (l.block.as_deref(), l.label.as_str(), l.streaming.as_str()),
            (Some("a"), "Doing a", "Hello")
        );
        l.see(&Event::Asked {
            block: "a".into(),
            text: "Which?".into(),
        });
        assert!(l.waiting);
        l.see(&Event::Answered { block: "a".into() });
        assert!(!l.waiting);
        let p = chummy_flow::Progress {
            steps: 3,
            llm_calls: 1,
            tool_calls: 0,
            context_tokens: 120,
            context_window: 8192,
        };
        l.see(&Event::Progress(p));
        assert_eq!(l.progress, p);
        // Another block starting: its own text from scratch.
        l.see(&state("b", BlockState::Running));
        assert_eq!((l.block.as_deref(), l.streaming.as_str()), (Some("b"), ""));
        // A block finishing that isn't the current one changes nothing.
        l.see(&state("a", BlockState::Done));
        assert_eq!(l.block.as_deref(), Some("b"));
        l.see(&state("b", BlockState::Done));
        assert_eq!(l.block, None);
        assert_eq!(l.blocks.get("a"), Some(&BlockState::Done));

        // Long streams keep about their last STREAM_KEEP bytes, cut at a
        // character.
        l.see(&state("c", BlockState::Running));
        for _ in 0..STREAM_KEEP {
            l.see(&Event::LlmText {
                block: "c".into(),
                text: "é…".into(),
            });
        }
        assert!(
            l.streaming.len() <= STREAM_KEEP * 2,
            "{}",
            l.streaming.len()
        );
        assert!(l.streaming.len() >= STREAM_KEEP);
        assert!(l.streaming.ends_with("é…"));
    }
}
