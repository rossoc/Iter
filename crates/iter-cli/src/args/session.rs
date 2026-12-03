//! Session subcommands.

use super::*;

#[derive(clap::Subcommand, Debug)]
pub enum SessionCommand {
    /// Set up a session for a task: creates a git worktree/branch (unless
    /// the project has no github or auto_branch is off) and, if the
    /// project has tmux enabled, a tmux session named `<project>/<task>`
    /// with the windows of `session.windows` in iter.yaml (by default a
    /// shell, and `claude` with the `complete` prompt pasted in, unsent)
    New {
        /// `<project>/<task>` (completion offers only `queue` tasks)
        #[arg(add = ArgValueCompleter::new(queued_task_completer))]
        task: String,

        /// Override the branch name (default: the task's branch_prefix
        /// followed by its slugified name)
        #[clap(short = 'b', long = "branch")]
        branch: Option<String>,

        /// Skip branch/worktree creation entirely
        #[clap(long = "no-branch")]
        no_branch: bool,

        /// Press Enter after the `complete` prompt is pasted, so it starts
        /// at once (an orchestrator starts its sessions this way)
        #[clap(long)]
        send: bool,

        /// Make the session but do not attach to it; print only its tmux
        /// name on stdout (nothing when the project has tmux off), for a
        /// script that attaches itself
        #[clap(short = 'd', long = "detached")]
        detached: bool,
    },

    /// Manually start a session for a task (for tmux-less projects, or when
    /// the tmux hooks aren't in play)
    Start {
        #[clap(flatten)]
        task: TaskRef,
    },

    /// Manually end the open session for a task
    Stop {
        #[clap(flatten)]
        task: TaskRef,

        /// Note stored alongside the closed session
        #[clap(short = 'm', long = "message", allow_hyphen_values = true)]
        message: Option<String>,
    },

    /// Time spent so far on the currently open session of the task of the
    /// tmux session you're in
    Elapse,

    /// What the claude in the task's session is waiting for: its last
    /// question, or the dialog (a permission, a menu) open in it
    Last {
        #[clap(flatten)]
        task: TaskRef,
    },

    /// Send to the claude in the task's session whenever it idles at its
    /// input: a message is pasted into its window and sent; with no message,
    /// a prompt pasted there but left unsent is sent. Checks claude started
    /// and presses Enter once more if not. Refused when a dialog is open (the
    /// user answers it in the session) or claude no longer runs there and its
    /// worktree is gone; a window back at its shell (a reboot), or missing,
    /// with its worktree gets `claude --continue` and the resume prompt first
    Say {
        #[clap(flatten)]
        task: TaskRef,

        /// The message, sent as one; leave it out to send a pasted, unsent prompt
        #[clap(short = 'm', long = "message", allow_hyphen_values = true)]
        message: Option<String>,
    },

    /// Bring the task's tmux session in front of you: switches to it inside
    /// tmux, else opens a terminal window attached to it (macOS), else prints
    /// the command that attaches
    Open {
        #[clap(flatten)]
        task: TaskRef,
    },
}
