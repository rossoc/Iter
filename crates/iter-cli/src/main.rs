//! The `iter` binary: the command line (`args`), one module per group of subcommands, shell
//! completion, and the pieces they are built from (`entity`, `output`, `editor`). The only
//! crate that names `clap`, and, through the `web`, `mcp` and `voice` features, the one that starts
//! `iter-web`, `iter-mcp` and `iter-voice`.

mod agent;
mod args;
#[cfg(test)]
mod argv_tests;
mod board;
mod claude_hooks;
mod complete;
#[cfg(test)]
mod config_instructions_tests;
mod editor;
mod entity;
#[cfg(test)]
mod help_tests;
mod ingest;
mod instruction;
mod misc;
mod note;
mod organization;
mod output;
mod project;
mod run;
mod session;
mod solve;
mod sync;
mod tag;
mod task;
mod wiki;

use iter_core::app::App;
use iter_core::error::IterError;
use run::{Run, parse};
use std::process::ExitCode;

/// `iter mcp`: the server over this process's standard input and output. Each tool call opens its
/// own app; nothing else is written to standard output.
#[cfg(feature = "mcp")]
fn serve_mcp() -> iter_core::error::Result<()> {
    let ctx = iter_mcp::Ctx::new(App::open, || {
        Box::new(iter_core::tmux::TmuxClient::system()) as Box<dyn iter_core::tmux::Multiplexer>
    });
    iter_mcp::serve(
        std::io::BufReader::new(std::io::stdin()),
        std::io::stdout(),
        ctx,
    )?;
    Ok(())
}

fn main() -> ExitCode {
    // before anything can spawn a process (or a thread): no child is handed the platform key
    iter_core::secret::take_env_key();
    let args = parse();
    let app = &match App::open() {
        Ok(app) => app,
        Err(e @ IterError::OpenDb { .. }) => {
            eprintln!("{e}");
            return ExitCode::FAILURE;
        }
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::FAILURE;
        }
    };
    let result = match &args.command {
        #[cfg(feature = "web")]
        args::Command::Serve { port, no_open } => iter_web::serve(*port, !*no_open),
        #[cfg(feature = "mcp")]
        args::Command::Mcp => serve_mcp(),
        #[cfg(feature = "voice")]
        args::Command::Listen {
            no_agent,
            quiet,
            agent_model,
            wav,
        } => iter_voice::listen(
            app,
            iter_voice::Options {
                no_agent: *no_agent,
                quiet: *quiet,
                agent_model: agent_model.clone(),
                wav: wav.as_ref().map(std::path::PathBuf::from),
            },
        ),
        _ => run::run(&args, app),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        // the command said what did not change; 2 tells a script nothing was saved
        Err(IterError::Unchanged) => ExitCode::from(2),
        Err(e) => {
            output::report_error(&e);
            ExitCode::FAILURE
        }
    }
}
