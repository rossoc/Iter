//! The command line as clap derives it: one module per entity, plus the shared `ReportOpts`,
//! `TaskRef` and the top-level `Cli`.

use crate::complete::{
    board_completer, organization_completer, project_completer, queued_task_completer,
    tag_completer, task_completer, task_name_completer,
};
use crate::output::Format as DataFormat;
use clap::Parser;
use clap_complete::engine::ArgValueCompleter;
use iter_core::agent::run::Harness;
use iter_core::reporting::Format;
use iter_core::wiki::retrieve::Depth;

mod board;
mod instruction;
mod internal;
mod note;
mod organization;
mod project;
mod session;
mod tag;
mod task;
mod wiki;

pub use board::*;
pub use instruction::*;
pub use internal::*;
pub use note::*;
pub use organization::*;
pub use project::*;
pub use session::*;
pub use tag::*;
pub use task::*;
pub use wiki::*;

/// The period an `info` report covers, and how it's printed.
///
/// Two mutually exclusive ways to say which days: `--date` for a single one
/// (the default, today), or `--from`/`--to` for an interval. Either bound of
/// the interval may be left off -- `--from` alone runs up to today, `--to`
/// alone reaches back over every session there is.
#[derive(clap::Args, Debug)]
pub struct ReportOpts {
    /// A single day to report on, YYYY-MM-DD (default: today)
    #[clap(long, conflicts_with_all = ["from", "to"])]
    pub date: Option<String>,

    /// First day of an interval, YYYY-MM-DD (default: no lower bound)
    #[clap(long)]
    pub from: Option<String>,

    /// Last day of an interval, YYYY-MM-DD (default: today)
    #[clap(long)]
    pub to: Option<String>,

    /// Output format
    #[clap(long, short = 'f', value_enum, default_value_t = Format::Text)]
    pub format: Format,
}

impl ReportOpts {
    /// The days the options cover, `now` being the end of an open range.
    pub fn range(
        &self,
        now: chrono::NaiveDateTime,
    ) -> iter_core::error::Result<iter_core::reporting::DateRange> {
        iter_core::reporting::DateRange::resolve(
            self.date.as_deref(),
            self.from.as_deref(),
            self.to.as_deref(),
            now.date(),
        )
    }
}

/// `--from-file` of every `new` and `edit` that opens the editor (task, project, organization).
#[derive(clap::Args, Debug)]
pub struct FromFile {
    /// Take the whole buffer (front matter and description, as the
    /// editor shows it) from this file, `-` for standard input, instead
    /// of opening the editor
    #[clap(long, value_name = "PATH")]
    pub from_file: Option<String>,
}

/// An `edit`'s round trip without the editor: `--print` the buffer, hand it back `--from-file`.
#[derive(clap::Args, Debug)]
pub struct EditBuffer {
    #[clap(flatten)]
    pub from_file: FromFile,

    /// Print the buffer the editor would open (front matter and
    /// description) and change nothing: edit it and hand it back with
    /// --from-file
    #[clap(long, conflicts_with = "from_file")]
    pub print: bool,
}

/// A task named on the command line: `<project>/<task>`, else the one of the tmux session you are in.
#[derive(clap::Args, Debug)]
pub struct TaskRef {
    /// `<project>/<task>` (default: the task of the tmux session you're in)
    #[arg(add = ArgValueCompleter::new(task_completer))]
    task: Option<String>,
}

impl TaskRef {
    pub fn name(&self) -> Option<&str> {
        self.task.as_deref()
    }
}

/// A project/task/session time tracker, with tmux + GitHub integration.
#[derive(Parser, Debug)]
#[clap(author, version, about, long_about = None)]
pub struct Args {
    #[clap(subcommand)]
    pub command: Command,
}

#[derive(clap::Subcommand, Debug)]
pub enum Command {
    /// Create a project from the current directory (cwd becomes base_path)
    Init {
        /// Organization to put the project in; its settings become the
        /// project's starting defaults (optional -- a project need not
        /// belong to one)
        #[clap(long = "organization", short = 'o',
               add = ArgValueCompleter::new(organization_completer))]
        organization: Option<String>,
    },

    /// Create a project from scratch in a new folder
    New {
        /// Directory to create; becomes the project's base_path
        path: String,

        /// Organization to put the project in; its settings become the
        /// project's starting defaults (optional -- a project need not
        /// belong to one)
        #[clap(long = "organization", short = 'o',
               add = ArgValueCompleter::new(organization_completer))]
        organization: Option<String>,
    },

    /// Create a project from a template project (copies its fields) or a
    /// git/GitHub repo (like `git clone`)
    Clone {
        /// An existing project's name, or a git remote URL / local repo
        /// path if no such project exists
        #[arg(add = ArgValueCompleter::new(project_completer))]
        source: String,

        /// Organization to put the project in; its settings become the
        /// project's starting defaults (optional -- a project need not
        /// belong to one)
        #[clap(long = "organization", short = 'o',
               add = ArgValueCompleter::new(organization_completer))]
        organization: Option<String>,

        /// Bind the new project to this board (when cloning a project, the
        /// clone otherwise lands on that project's board, if any)
        #[clap(long, short = 'b', add = ArgValueCompleter::new(board_completer))]
        board: Option<String>,

        /// Leave the new project on no board, even if the project it was
        /// cloned from is on one
        #[clap(long, conflicts_with = "board")]
        no_board: bool,
    },

    /// Manage tags: coloured labels shared by every task
    Tag {
        #[clap(subcommand)]
        action: TagCommand,
    },

    /// Manage boards: calendars that hold projects
    Board {
        #[clap(subcommand)]
        action: BoardCommand,
    },

    /// Manage organizations: groups of projects that share defaults
    #[clap(visible_alias = "org")]
    Organization {
        #[clap(subcommand)]
        action: OrganizationCommand,
    },

    /// Manage projects; with no subcommand, lists every project by name
    Project {
        #[clap(subcommand)]
        action: Option<ProjectCommand>,
    },

    /// Manage tasks; with no subcommand, lists every unfinished (queue or
    /// wip) task
    Task {
        #[clap(subcommand)]
        action: Option<TaskCommand>,
    },

    /// Read the wiki built from the notes: find the pages worth loading,
    /// follow their relations, query the graph, keep it consistent
    Wiki {
        #[clap(subcommand)]
        action: WikiCommand,
    },

    /// Notes: today's daily note (alone), daily notes, a task's notes and sketches, wiki pages
    #[clap(alias = "notes")]
    Note {
        #[clap(subcommand)]
        action: Option<NoteCommand>,
    },

    /// The instructions an agent can be given (`instructions/<name>.md` in
    /// the task's folder, the notes, or iter's config folder): list, show
    Instruction {
        #[clap(subcommand)]
        action: InstructionCommand,
    },

    /// Set up and track a task's session (tmux + git worktree/branch, and
    /// time spent)
    Session {
        #[clap(subcommand)]
        action: SessionCommand,
    },

    /// Post a message as a comment on a task's linked GitHub issue
    Comment {
        #[clap(flatten)]
        task: TaskRef,

        /// The comment body
        #[clap(short = 'm', long = "message", allow_hyphen_values = true)]
        message: String,
    },

    /// Print `<project>/<task>` for the tmux session you're currently in
    T,

    /// Browse and edit organizations, projects and tasks in the browser
    /// (a local server over the same database the CLI uses)
    #[cfg(feature = "web")]
    Serve {
        /// Port to listen on (127.0.0.1 only)
        #[clap(long, short = 'p', default_value_t = 3000)]
        port: u16,

        /// Don't open the browser
        #[clap(long)]
        no_open: bool,
    },

    /// Serve iter to an agent over the Model Context Protocol, on standard input and output:
    /// tools to read and write projects, tasks, plans and runs, and to watch what changes
    #[cfg(feature = "mcp")]
    Mcp,

    /// Talk to iter: the microphone is transcribed with whisper (locally)
    /// into the transcripts folder, and a Claude session answers aloud: it
    /// lists tasks, creates them, starts sessions, hands tasks to the planner
    #[cfg(feature = "voice")]
    Listen {
        /// Only write the transcripts: no agent answers
        #[clap(long)]
        no_agent: bool,

        /// Print the replies without speaking them
        #[clap(long)]
        quiet: bool,

        /// The model of the voice agent
        #[clap(long, default_value = "haiku")]
        agent_model: String,

        /// A WAV file instead of the microphone (to try it without one)
        #[clap(long, hide = true)]
        wav: Option<String>,
    },

    /// Commands invoked by tmux hooks -- not meant to be run by hand
    #[clap(hide = true)]
    Internal {
        #[clap(subcommand)]
        action: InternalCommand,
    },
}
