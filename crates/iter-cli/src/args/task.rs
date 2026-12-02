//! Task subcommands.

use super::*;

#[derive(clap::Subcommand, Debug)]
pub enum TaskCommand {
    /// Open a new task in nvim (optionally pre-filled from a GitHub issue);
    /// saving & quitting creates it. With --name it is made at once, no
    /// editor, and its label printed
    New {
        /// Project the task belongs to (default: the project of the tmux
        /// session you're in)
        #[arg(add = ArgValueCompleter::new(project_completer))]
        project: Option<String>,

        /// Pre-fill name/description/github_issue from this issue number
        #[clap(long, conflicts_with = "name")]
        issue: Option<i64>,

        /// Make the task with this name, without the editor
        #[clap(long)]
        name: Option<String>,

        /// With --name: the description (else standard input when it is
        /// not a terminal)
        #[clap(long, short = 'd', requires = "name")]
        description: Option<String>,

        /// With --name: a tag, made if it does not exist (repeatable)
        #[clap(long = "tag", requires = "name")]
        tags: Vec<String>,

        /// With --name: queue or wip (default: the configured status)
        #[clap(long, requires = "name", value_parser = ["queue", "wip"])]
        status: Option<String>,
    },

    /// Edit an existing task in nvim; saving & quitting updates it. With
    /// --tag or --untag only its tags change, without the editor
    Edit {
        #[clap(flatten)]
        task: TaskRef,

        /// Add a tag, made if it does not exist (repeatable)
        #[clap(long = "tag")]
        tags: Vec<String>,

        /// Take a tag off; the tag itself stays (repeatable)
        #[clap(long = "untag")]
        untags: Vec<String>,
    },

    /// Delete a task (and its session-config and sessions)
    Delete {
        #[clap(flatten)]
        task: TaskRef,
    },

    /// Name, description, and every session on a day or over an interval
    /// (default: today)
    Info {
        #[clap(flatten)]
        task: TaskRef,

        #[clap(flatten)]
        report: ReportOpts,
    },

    /// List tasks, optionally filtered by project and/or status
    List {
        #[clap(long, add = ArgValueCompleter::new(project_completer))]
        project: Option<String>,

        /// What the task is doing now: queue, wip, live (its time is being
        /// recorded), running (an agent works on it), awaiting (claude waits
        /// for the user) or done
        #[clap(long)]
        status: Option<String>,

        /// Output format: each task with its state
        #[clap(long, short = 'f', value_enum, default_value_t = DataFormat::Text)]
        format: DataFormat,

        /// Print each task as this line instead: `#S` is the label
        /// `<project>/<title> #<id>` (any TASK argument takes it), `#I` the
        /// id, `#P` the project, `#T` the title, `##` a `#`. E.g. `-F
        /// 'local:#S'` for a picker script
        #[clap(long = "template", short = 'F', conflicts_with = "format")]
        template: Option<String>,
    },

    /// The plan of a task: its goal, how, and a checklist with the state of
    /// every step. Alone it opens the plan in the editor
    Plan(PlanArgs),

    /// Print the prompt that tells an agent what to do with a task, from
    /// one of the instructions: plan it, work through its plan, fix it...
    Prompt(PromptArgs),

    /// Hand a task to an agent: it works on its own, headless, in the
    /// task's worktree, and leaves a log. Opens the editor first (agent,
    /// model, effort and the description it is given), unless --yes
    Solve(SolveArgs),

    /// The runs of a task, or the log of one
    Runs(RunsArgs),

    /// What a detached `solve` runs: the harness itself, to the end
    #[clap(hide = true)]
    RunWorker {
        task_id: i64,
        run: u32,
        #[clap(last = true)]
        extra: Vec<String>,
    },

    /// Mark a task done: closes any open session, tears down its
    /// session-config (tmux session + worktree), and deletes that row
    Done {
        #[clap(flatten)]
        task: TaskRef,

        /// Land the work first: merge the project's `default_branch` into
        /// the task's worktree, then the task's branch into
        /// `default_branch`. A merge that stops is left half-done for you
        /// to finish, and the task stays as it was
        #[clap(long)]
        save: bool,
    },

    /// Bring the project's GitHub issues down as tasks: an issue nothing
    /// tracks becomes a new task, and a tracked one hands its open/closed
    /// state to the task's status
    Pull(PullArgs),

    /// Send the project's tasks up to GitHub: a task tracking no issue gets
    /// one opened for it, and a tracked issue is closed or reopened to
    /// match its task's status
    Push(PushArgs),

    /// Average hours per weekday spent on a task
    Weekday {
        #[clap(flatten)]
        task: TaskRef,
    },
}

/// How a subagent's run ended (`iter task runs --close`).
#[derive(clap::ValueEnum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunEnd {
    Done,
    Failed,
    Cancelled,
}

#[derive(clap::Args, Debug)]
pub struct PlanArgs {
    /// `<project>/<task>` (default: the task of the tmux session you're in).
    /// A name with a space needs a backslash: `app/Fix\ it`
    #[arg(add = ArgValueCompleter::new(task_completer))]
    pub task: Option<String>,

    /// Print the plan and how far along it is
    #[clap(long, short = 's', conflicts_with_all = ["stdin", "mark"])]
    pub show: bool,

    /// Replace the plan with the one on standard input. Steps get their
    /// ids; a missing Goal or Checklist is a warning, not a refusal
    #[clap(long, conflicts_with = "mark")]
    pub stdin: bool,

    /// Put one step in a state (todo, doing or done): `--mark s3 done`.
    /// Only its checkbox changes
    #[clap(long, num_args = 2, value_names = ["STEP", "STATE"])]
    pub mark: Vec<String>,

    /// Output format of --show
    #[clap(long, short = 'f', value_enum, default_value_t = DataFormat::Text)]
    pub format: DataFormat,
}

#[derive(clap::Args, Debug)]
pub struct PromptArgs {
    #[clap(flatten)]
    pub task: TaskRef,

    /// The instruction to follow: `instructions/<name>.md` in the task's
    /// folder, the project's or organization's notes, or iter's config
    /// folder (nearest first)
    #[clap(long, short = 'i', required_unless_present = "run")]
    pub instruction: Option<String>,

    /// Use this template instead of the instruction's file
    #[clap(long)]
    pub template: Option<std::path::PathBuf>,

    /// Leave out what the project's wiki knows about the task
    #[clap(long)]
    pub no_onboarding: bool,

    /// Print the prompt run N was given, as stored (what `solve --subagent`
    /// tells the subagent to fetch)
    #[clap(long, value_name = "N", conflicts_with_all = ["instruction", "template", "no_onboarding"])]
    pub run: Option<u32>,
}

#[derive(clap::Args, Debug)]
pub struct SolveArgs {
    #[clap(flatten)]
    pub task: TaskRef,

    /// The instruction the agent follows: `instructions/<name>.md` in the
    /// task's folder, the project's or organization's notes, or iter's
    /// config folder (nearest first)
    #[clap(long, short = 'i')]
    pub instruction: String,

    /// The harness that runs the agent
    #[clap(long, value_enum)]
    pub agent: Option<Harness>,

    #[clap(long)]
    pub model: Option<String>,

    /// low, medium or high
    #[clap(long)]
    pub effort: Option<String>,

    /// Skip the editor
    #[clap(long, short = 'y')]
    pub yes: bool,

    /// Stay until the agent has finished instead of leaving it running
    #[clap(long)]
    pub wait: bool,

    /// For a subagent of the session you are in: start nothing, record
    /// the run and print the line to give the subagent, which fetches the
    /// run's prompt (`iter task prompt --run <n>`). Close it with `iter task runs
    /// --close <n>` when the subagent is done. `--model` and `--effort`
    /// record what the subagent is started with (default: inherit)
    #[clap(long, conflicts_with_all = ["agent", "wait", "extra"])]
    pub subagent: bool,

    /// Passed to the harness as they are, after `--`
    #[clap(last = true)]
    pub extra: Vec<String>,
}

#[derive(clap::Args, Debug)]
pub struct RunsArgs {
    #[clap(flatten)]
    pub task: TaskRef,

    /// Print the log of this run
    #[clap(long, conflicts_with = "close")]
    pub log: Option<u32>,

    /// Close a subagent's run (`solve --subagent`) as `--status`
    #[clap(long, requires = "status")]
    pub close: Option<u32>,

    /// How the closed run ended
    #[clap(long, value_enum, requires = "close")]
    pub status: Option<RunEnd>,

    /// What the subagent reported at the end, kept as the run's log
    /// (else standard input when it is not a terminal)
    #[clap(long, short = 'm', requires = "close", allow_hyphen_values = true)]
    pub message: Option<String>,
}

#[derive(clap::Args, Debug)]
pub struct PullArgs {
    /// Project to pull into (default: the project of the tmux session
    /// you're in)
    #[arg(add = ArgValueCompleter::new(project_completer))]
    pub project: Option<String>,

    /// Pull only this one task, by name, from the issue it tracks
    /// (default: every issue in the repo)
    #[clap(long, add = ArgValueCompleter::new(task_name_completer))]
    pub task: Option<String>,

    /// Also overwrite each task's description with its issue's body
    #[clap(long)]
    pub body: bool,
}

#[derive(clap::Args, Debug)]
pub struct PushArgs {
    /// Project to push (default: the project of the tmux session you're
    /// in)
    #[arg(add = ArgValueCompleter::new(project_completer))]
    pub project: Option<String>,

    /// Push only this one task, by name (default: every task in the
    /// project)
    #[clap(long, add = ArgValueCompleter::new(task_name_completer))]
    pub task: Option<String>,

    /// Also overwrite each issue's body with its task's description
    #[clap(long)]
    pub body: bool,
}
