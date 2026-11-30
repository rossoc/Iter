//! The pages, one folder per subject. Each folder's `routes` registers its handlers; ranks
//! inside `pages`: `org`, `board`, `agent`, `site`, `voice` < `project`, `chat` < `task`
//! (`chat` reads the transcripts through `voice`).

pub mod agent;
pub mod board;
pub mod chat;
pub mod org;
pub mod project;
pub mod site;
pub mod task;
pub mod voice;
