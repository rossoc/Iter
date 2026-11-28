//! [`TaskState`]: what a task is doing now, derived on top of the stored [`TaskStatus`] from
//! facts that are not stored (an open tmux session, a working agent run, the claude in the
//! session waiting for the user). Only [`TaskStatus`] reaches the database.

use super::TaskStatus;
use serde::{Serialize, Serializer};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TaskState {
    Queue,
    Wip,
    /// Its tmux session is open.
    Live,
    /// An agent run works on it.
    Running,
    /// The claude in its live session waits for the user.
    Awaiting,
    Done,
}

impl TaskState {
    pub const ALL: [TaskState; 6] = [
        TaskState::Queue,
        TaskState::Wip,
        TaskState::Live,
        TaskState::Running,
        TaskState::Awaiting,
        TaskState::Done,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            TaskState::Queue => "queue",
            TaskState::Wip => "wip",
            TaskState::Live => "live",
            TaskState::Running => "running",
            TaskState::Awaiting => "awaiting",
            TaskState::Done => "done",
        }
    }

    /// Spelled out for the web chip and report headings; the stored ones keep
    /// [`TaskStatus::label`].
    pub fn label(self) -> &'static str {
        match self {
            TaskState::Queue => TaskStatus::Queue.label(),
            TaskState::Wip => TaskStatus::Wip.label(),
            TaskState::Done => TaskStatus::Done.label(),
            TaskState::Live => "session open",
            TaskState::Running => "agent running",
            TaskState::Awaiting => "awaiting input",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|state| state.as_str() == s)
    }

    /// The precedence: a stored `Done` wins, then `Awaiting` (only while the session is live, so
    /// a stale marker is ignored), then `Running`, then `Live`, then the stored `Wip`/`Queue`.
    pub fn derive(stored: TaskStatus, live: bool, running: bool, awaiting: bool) -> TaskState {
        match stored {
            TaskStatus::Done => TaskState::Done,
            _ if awaiting && live => TaskState::Awaiting,
            _ if running => TaskState::Running,
            _ if live => TaskState::Live,
            TaskStatus::Wip => TaskState::Wip,
            TaskStatus::Queue => TaskState::Queue,
        }
    }
}

impl From<TaskStatus> for TaskState {
    fn from(stored: TaskStatus) -> Self {
        TaskState::derive(stored, false, false, false)
    }
}

impl std::fmt::Display for TaskState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl Serialize for TaskState {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}
