//! What an agent works with on a task: its folder, plan, prompts and runs.
//! See `doc/architecture_agent_wiki.md`.

pub mod exec;
#[cfg(test)]
mod finish_tests;
pub mod ingest_job;
pub mod instruction;
pub mod orchestrator;
pub mod permissions;
#[cfg(test)]
mod permissions_tests;
pub mod plan;
pub mod prompt;
pub mod run;
pub mod solve;
pub mod state;
#[cfg(test)]
mod state_tests;
pub mod task;
pub mod task_prompt;
pub mod taskdir;
