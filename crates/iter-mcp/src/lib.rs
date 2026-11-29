//! `iter mcp`: a Model Context Protocol server over stdio, on the iter core (task 346).
//!
//! JSON-RPC 2.0, one message per line, written by hand. Each request runs on a thread of its own
//! and one writer behind a mutex writes the output, so a `watch` that waits holds nothing up.
//! Each tool does what the CLI command of the same name does, through the same core call; none
//! takes "the current" task or project. Observing (`watch`, `resources/subscribe`) reads the
//! events iter's own writes put on the core's bus.
//!
//! Standard output is the protocol: nothing here prints.

mod observe;
mod resources;
mod rpc;
mod tools;

pub use rpc::{Ctx, serve};
