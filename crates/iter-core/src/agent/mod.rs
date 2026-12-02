//! What an agent works with on a task: its folder, plan, prompts and runs.
//! See `doc/architecture_agent_wiki.md`.

pub mod claude_hooks;
#[cfg(test)]
mod claude_hooks_tests;
pub mod exec;
pub mod ingest_job;
pub mod instruction;
pub mod orchestrator;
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
