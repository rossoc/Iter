//! [`TaskState`]: what a task is doing now, derived on top of the stored [`TaskStatus`] from
//! facts that are not stored (its time being recorded, a working agent run, the claude in its
//! tmux session waiting for the user). Only [`TaskStatus`] reaches the database.

use super::TaskStatus;
use serde::{Serialize, Serializer};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TaskState {
    Queue,
    Wip,
    /// Its time is being recorded: an open time session (someone is attached to its tmux
    /// session).
    Live,
    /// An agent run works on it.
    Running,
    /// The claude in its tmux session waits for the user, attached or not.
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
            TaskState::Live => "live",
            TaskState::Running => "running",
            TaskState::Awaiting => "waiting",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|state| state.as_str() == s)
    }

    /// The precedence: a stored `Done` wins, then `Awaiting`, then `Running`, then `Live` (its
    /// time is being recorded), then the stored `Wip`/`Queue`. `awaiting` is the caller's: the
    /// marker counts only while the task's tmux session exists, so a stale one is ignored.
    pub fn derive(stored: TaskStatus, live: bool, running: bool, awaiting: bool) -> TaskState {
        match stored {
            TaskStatus::Done => TaskState::Done,
            _ if awaiting => TaskState::Awaiting,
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
