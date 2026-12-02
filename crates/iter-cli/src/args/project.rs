//! Project subcommands.

use super::*;

/// A project named on the command line, else the one of the tmux session you are in.
#[derive(clap::Args, Debug)]
pub struct ProjectRef {
    /// Default: the project of the tmux session you're in
    #[arg(add = ArgValueCompleter::new(project_completer))]
    name: Option<String>,
}

impl ProjectRef {
    pub fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }
}

#[derive(clap::Subcommand, Debug)]
pub enum ProjectCommand {
    /// Open a blank project in the editor; saving & quitting creates it
    New {
        /// Organization to put the project in; its settings become the
        /// project's starting defaults (optional -- a project need not
        /// belong to one)
        #[clap(long = "organization", short = 'o',
               add = ArgValueCompleter::new(organization_completer))]
        organization: Option<String>,

        /// Board to bind the project to (optional)
        #[clap(long, short = 'b', add = ArgValueCompleter::new(board_completer))]
        board: Option<String>,

        #[clap(flatten)]
        from_file: FromFile,
    },

    /// Edit an existing project in the editor; saving & quitting updates it
    Edit {
        #[clap(flatten)]
        name: ProjectRef,

        /// Move the project into this organization (its current
        /// organization, if any, is kept when this isn't given)
        #[clap(long = "organization", short = 'o', conflicts_with = "print",
               add = ArgValueCompleter::new(organization_completer))]
        organization: Option<String>,

        /// Bind the project to this board (its current board, if any, is
        /// kept when this isn't given)
        #[clap(long, short = 'b', conflicts_with = "print",
               add = ArgValueCompleter::new(board_completer))]
        board: Option<String>,

        /// Unbind the project from its board
        #[clap(long, conflicts_with_all = ["board", "print"])]
        no_board: bool,

        #[clap(flatten)]
        buffer: EditBuffer,
    },

    /// Delete a project (and its tasks, session-configs and sessions)
    Delete {
        #[clap(flatten)]
        name: ProjectRef,
    },

    /// Name, description, and time spent (union of all its tasks) over a
    /// day or an interval, broken down per task
    Info {
        #[clap(flatten)]
        name: ProjectRef,

        #[clap(flatten)]
        report: ReportOpts,
    },

    /// List every project
    List,

    /// Start the orchestrator of the project: a claude that holds the vision
    /// of the whole project, schedules its open tasks, starts a session per
    /// task and answers their questions. With `--wait`, report instead the
    /// next event (`question`, `result`, `awaiting`, `ended`) and exit
    Orchestrate {
        #[clap(flatten)]
        name: ProjectRef,

        /// Block until the next event and print it as one line
        #[clap(long)]
        wait: bool,

        /// With `--wait`: give up after this many seconds and print `timeout`
        #[clap(long, requires = "wait", default_value_t = 540)]
        timeout: u64,
    },

    /// Ask the project's orchestrator a question from a task's session: its
    /// answer is printed; when it cannot answer, the question is queued for
    /// the user and you are told to end your turn
    Ask {
        /// The project (default: the project of the current task)
        #[arg(long, add = ArgValueCompleter::new(project_completer))]
        project: Option<String>,

        /// The question
        #[clap(short = 'm', long = "message", allow_hyphen_values = true)]
        message: String,
    },
}
