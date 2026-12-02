//! The user's `iter.yaml` in `$XDG_CONFIG_HOME/iter` (`$HOME/.config/iter`; `%APPDATA%\iter` off
//! unix). Every key is optional; the database sits next to it by default.

use crate::error::{IterError, Result};
use crate::models::{Settings, TaskStatus};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::{OnceLock, RwLock};

/// The config directory's name under the platform's config home, and the two files `iter` keeps
/// in it.
const APP_DIR: &str = "iter";
const CONFIG_FILE: &str = "iter.yaml";
const DB_FILE: &str = "iter.db";
const TRANSCRIPTS_DIR: &str = "transcripts";

/// Gaps between sessions of at most this many minutes count as one continuous span.
pub const DEFAULT_PAUSE_GAP_MINUTES: i64 = 17;

/// The editor opened to fill in a new/edited organization, project or task.
pub const DEFAULT_EDITOR: &str = "nvim";

fn default_pause_gap_minutes() -> i64 {
    DEFAULT_PAUSE_GAP_MINUTES
}

fn default_editor() -> String {
    DEFAULT_EDITOR.to_string()
}

/// Settings a new task starts from; `branch_prefix` comes from the project's `branch_template`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TaskDefaults {
    pub status: TaskStatus,
}

/// What a headless agent (`iter task solve`, `iter wiki ingest`) may do. Nobody can approve a
/// command, so anything not allowed here or by the harness's settings is refused.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AgentConfig {
    /// Shell commands the agent may run, in the harness's own syntax
    /// (`Bash(git *)` for Claude). A command that a hook rewrites (`rtk git
    /// status`) is matched after the rewrite: add `Bash(rtk *)` then. A run also gets its
    /// project's `agent_commands` (as `Bash(<command> *)`), and its instruction's `permission`
    /// front matter widens or narrows the list ([`crate::agent::permissions`]).
    pub allowed_tools: Vec<String>,
    /// The models a form offers, when not the harness's own list.
    pub models: Vec<String>,
}

impl Default for AgentConfig {
    fn default() -> Self {
        AgentConfig {
            models: Vec::new(),
            allowed_tools: [
                // what the prompts tell an agent to run: its plan, the wiki, the notes
                "Bash(iter task plan *)",
                "Bash(iter task prompt *)",
                // and to file a bug or new work it finds (the ingest's Sort step)
                "Bash(iter task new *)",
                "Bash(iter task list *)",
                "Bash(iter wiki find *)",
                "Bash(iter wiki grep *)",
                "Bash(iter wiki show *)",
                "Bash(iter wiki neighbors *)",
                "Bash(iter wiki check *)",
                "Bash(iter wiki schema *)",
                "Bash(iter note *)",
                "Bash(iter notes *)",
                // and git, to look at its work and commit it (not to push or rewrite)
                "Bash(git status *)",
                "Bash(git diff *)",
                "Bash(git log *)",
                "Bash(git show *)",
                "Bash(git add *)",
                "Bash(git commit *)",
            ]
            .map(String::from)
            .to_vec(),
        }
    }
}

/// The web UI's toasts: whether they show, and for how many seconds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct NotificationConfig {
    pub enabled: bool,
    pub seconds: u32,
}

/// How long a toast stays when the config says nothing.
pub const DEFAULT_NOTIFICATION_SECONDS: u32 = 5;

impl Default for NotificationConfig {
    fn default() -> Self {
        NotificationConfig {
            enabled: true,
            seconds: DEFAULT_NOTIFICATION_SECONDS,
        }
    }
}

/// One window `iter session new` opens: its name, the command it runs (the shell when none),
/// and the instruction whose prompt (`iter task prompt -i <paste>`) is pasted into it once the
/// command runs, unsent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WindowConfig {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paste: Option<String>,
}

/// What `iter session new` opens: its windows, in order; the first is the one the session
/// starts with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SessionConfig {
    pub windows: Vec<WindowConfig>,
}

impl Default for SessionConfig {
    /// A shell, and `claude` with the `complete` prompt waiting in it.
    fn default() -> Self {
        SessionConfig {
            windows: vec![
                WindowConfig {
                    name: "shell".into(),
                    command: None,
                    paste: None,
                },
                WindowConfig {
                    name: "claude".into(),
                    command: Some("claude".into()),
                    paste: Some("complete".into()),
                },
            ],
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    /// Where the SQLite file lives; `None` means `iter.db` beside the config. A leading `~` is expanded.
    #[serde(skip_serializing_if = "Option::is_none")]
    db_path: Option<String>,

    /// Where `iter listen` writes what the user said; `None` means `transcripts/` beside the
    /// config. A leading `~` is expanded.
    #[serde(skip_serializing_if = "Option::is_none")]
    transcripts_dir: Option<String>,

    #[serde(default = "default_pause_gap_minutes")]
    pub pause_gap_minutes: i64,

    #[serde(default = "default_editor")]
    pub editor: String,

    /// Whether the file names an `editor`: without one, `$VISUAL` and `$EDITOR` come before the
    /// default ([`Config::editor_named`]).
    #[serde(skip)]
    editor_set: bool,

    pub project: Settings,
    pub task: TaskDefaults,
    pub agent: AgentConfig,
    pub notifications: NotificationConfig,
    pub session: SessionConfig,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            db_path: None,
            transcripts_dir: None,
            pause_gap_minutes: default_pause_gap_minutes(),
            editor: default_editor(),
            editor_set: false,
            project: Settings::default(),
            task: TaskDefaults::default(),
            agent: AgentConfig::default(),
            notifications: NotificationConfig::default(),
            session: SessionConfig::default(),
        }
    }
}

impl Config {
    /// The `editor` the file names, if it names one (the default `nvim` is not named).
    pub fn editor_named(&self) -> Option<&str> {
        self.editor_set.then_some(self.editor.as_str())
    }

    /// Reads the config file. A missing, empty or all-comments file gives the defaults; an
    /// unparseable one is fatal, so a typo can't quietly move the database.
    pub fn load() -> Result<Self> {
        let path = config_file()?;
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Config::default()),
            Err(source) => {
                return Err(IterError::ConfigUnreadable {
                    path: path.display().to_string(),
                    source,
                });
            }
        };
        parse(&text).map_err(|source| IterError::InvalidConfig {
            path: path.display().to_string(),
            source,
        })
    }

    /// Writes every key (creating the directory), making implicit values explicit. Comments in the
    /// file are not kept.
    pub fn save(&self) -> Result<()> {
        let path = config_file()?;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let body = serde_yaml::to_string(self)
            .map_err(|e| IterError::CommandFailed(format!("could not write the config: {e}")))?;
        let text = format!(
            "# iter's config. Saved from the settings page; comments are not kept.\n{body}"
        );
        crate::files::write_atomic(&path, &text)?;
        Ok(())
    }

    pub fn db_path(&self) -> Result<PathBuf> {
        Ok(self.db_path_within(&config_dir()?, home_dir().as_deref()))
    }

    fn db_path_within(&self, config_dir: &Path, home: Option<&Path>) -> PathBuf {
        match &self.db_path {
            Some(path) => expand_tilde(path, home),
            None => config_dir.join(DB_FILE),
        }
    }

    /// The folder of `iter listen`'s transcripts (`<YYYY-MM-DD>/<HHMM>.md` inside).
    pub fn transcripts_dir(&self) -> Result<PathBuf> {
        Ok(self.transcripts_dir_within(&config_dir()?, home_dir().as_deref()))
    }

    fn transcripts_dir_within(&self, config_dir: &Path, home: Option<&Path>) -> PathBuf {
        match &self.transcripts_dir {
            Some(path) => expand_tilde(path, home),
            None => config_dir.join(TRANSCRIPTS_DIR),
        }
    }
}

/// Parses config text. Going through `Option` makes an empty or all-comments file (YAML null) the
/// defaults, not an "invalid type: unit value" error.
fn parse(text: &str) -> std::result::Result<Config, serde_yaml::Error> {
    let mut config = serde_yaml::from_str::<Option<Config>>(text)?.unwrap_or_default();
    config.editor_set = serde_yaml::from_str::<serde_yaml::Mapping>(text)
        .is_ok_and(|keys| keys.contains_key("editor"));
    Ok(config)
}

/// The process's config, replaceable by the settings page; each value is leaked once so
/// `config()` can hand out `&'static` (a few hundred bytes per save).
static CONFIG: OnceLock<RwLock<&'static Config>> = OnceLock::new();

/// Reads the config file the first time and holds it for [`config`]; later calls return what is
/// held. An unreadable or invalid file is an error for the caller to report (a library never exits
/// the process). `App::open` calls it, so every front end loads before it reads.
pub fn load() -> Result<&'static Config> {
    if let Some(cell) = CONFIG.get() {
        return Ok(held(cell));
    }
    let config = Box::leak(Box::new(Config::load()?));
    Ok(held(CONFIG.get_or_init(|| RwLock::new(config))))
}

fn held(cell: &RwLock<&'static Config>) -> &'static Config {
    *cell.read().unwrap_or_else(|e| e.into_inner())
}

/// The loaded config. Reading it before [`load`] is a bug in the caller, so it panics.
pub fn config() -> &'static Config {
    held(CONFIG.get().expect("config() before config::load()"))
}

/// Holds the defaults as the process's config, for a test that reaches `config()` without a config
/// file to arrange. A no-op once a config is held.
#[cfg(any(test, feature = "test-support"))]
pub fn load_defaults() {
    let _ = CONFIG.set(RwLock::new(Box::leak(Box::new(Config::default()))));
}

/// Makes `new` the process's config after the settings page saved it.
pub fn replace(new: Config) {
    let new = Box::leak(Box::new(new));
    match CONFIG.get() {
        Some(cell) => *cell.write().unwrap_or_else(|e| e.into_inner()) = new,
        None => {
            let _ = CONFIG.set(RwLock::new(new));
        }
    }
}

pub fn config_dir() -> Result<PathBuf> {
    Ok(config_home().ok_or(IterError::NoConfigDir)?.join(APP_DIR))
}

pub fn config_file() -> Result<PathBuf> {
    Ok(config_dir()?.join(CONFIG_FILE))
}

/// Per-user config home: `$XDG_CONFIG_HOME` or `$HOME/.config` on unix, `%APPDATA%` elsewhere.
#[cfg(unix)]
fn config_home() -> Option<PathBuf> {
    var("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| home_dir().map(|home| home.join(".config")))
}

#[cfg(not(unix))]
fn config_home() -> Option<PathBuf> {
    var("APPDATA")
        .map(PathBuf::from)
        .or_else(|| home_dir().map(|home| home.join(".config")))
}

#[cfg(unix)]
fn home_dir() -> Option<PathBuf> {
    var("HOME").map(PathBuf::from)
}

#[cfg(not(unix))]
fn home_dir() -> Option<PathBuf> {
    var("USERPROFILE").map(PathBuf::from)
}

/// An environment variable's value, treating "set but empty" as unset --
/// an empty `$HOME` names the filesystem root, never what the user meant.
fn var(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.is_empty())
}

pub fn expand_home(path: &str) -> PathBuf {
    expand_tilde(path, home_dir().as_deref())
}

/// Expands a leading `~` (the shell doesn't in a config file); a mid-path `~` is left alone.
fn expand_tilde(path: &str, home: Option<&Path>) -> PathBuf {
    let Some(home) = home else {
        return PathBuf::from(path);
    };
    match path {
        "~" => home.to_path_buf(),
        _ => match path.strip_prefix("~/") {
            Some(rest) => home.join(rest),
            None => PathBuf::from(path),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn from_yaml(yaml: &str) -> Config {
        parse(yaml).expect("config parses")
    }

    #[test]
    fn an_absent_key_keeps_its_default() {
        let config = from_yaml("pause_gap_minutes: 42\n");
        assert_eq!(config.pause_gap_minutes, 42);
        assert_eq!(config.editor, DEFAULT_EDITOR);
        assert!(config.project.tmux);
        assert_eq!(config.project.branch_template, "feat/{task}");
        assert_eq!(config.task.status, TaskStatus::Queue);
        assert_eq!(config.db_path, None);
    }

    #[test]
    fn a_nested_default_block_overrides_only_what_it_names() {
        let config = from_yaml("project:\n  github: true\n  branch_template: fix/{task}\n");
        assert!(config.project.github);
        assert_eq!(config.project.branch_template, "fix/{task}");
        assert!(config.project.tmux);
        assert!(config.project.auto_branch);
        assert_eq!(config.project.github_project, "");
    }

    #[test]
    fn a_github_project_board_can_be_defaulted() {
        let config = from_yaml("project:\n  github_project: Roadmap\n");
        assert_eq!(config.project.github_project, "Roadmap");
        let project = crate::models::Project::template(&config.project);
        assert_eq!(project.github_project, "Roadmap");
        assert_eq!(
            crate::models::Project::template(&Settings::default()).github_project,
            ""
        );
    }

    #[test]
    fn a_task_status_default_parses_by_name() {
        assert_eq!(
            from_yaml("task:\n  status: wip\n").task.status,
            TaskStatus::Wip
        );
    }

    /// A mistyped key is reported, not silently ignored.
    #[test]
    fn an_unknown_key_is_rejected() {
        assert!(parse("pause_gap: 5\n").is_err());
        assert!(parse("project:\n  tmuxx: true\n").is_err());
    }

    #[test]
    fn the_database_sits_beside_the_config_file_by_default() {
        let config = Config::default();
        assert_eq!(
            config.db_path_within(
                Path::new("/home/u/.config/iter"),
                Some(Path::new("/home/u"))
            ),
            PathBuf::from("/home/u/.config/iter/iter.db")
        );
    }

    #[test]
    fn a_configured_database_path_wins_and_expands_a_leading_tilde() {
        let config = from_yaml("db_path: ~/work/iter.db\n");
        assert_eq!(
            config.db_path_within(
                Path::new("/home/u/.config/iter"),
                Some(Path::new("/home/u"))
            ),
            PathBuf::from("/home/u/work/iter.db")
        );
        let absolute = from_yaml("db_path: /srv/iter.db\n");
        assert_eq!(
            absolute.db_path_within(
                Path::new("/home/u/.config/iter"),
                Some(Path::new("/home/u"))
            ),
            PathBuf::from("/srv/iter.db")
        );
    }

    #[test]
    fn only_a_leading_tilde_is_a_home_directory() {
        let home = Some(Path::new("/home/u"));
        assert_eq!(expand_tilde("~", home), PathBuf::from("/home/u"));
        assert_eq!(expand_tilde("~/db", home), PathBuf::from("/home/u/db"));
        assert_eq!(expand_tilde("/a/~/db", home), PathBuf::from("/a/~/db"));
        assert_eq!(expand_tilde("~notme/db", home), PathBuf::from("~notme/db"));
        // No home to expand against -- better a path that fails loudly
        // than one silently rooted somewhere else.
        assert_eq!(expand_tilde("~/db", None), PathBuf::from("~/db"));
    }

    #[test]
    fn a_comment_only_file_is_not_a_parse_error() {
        assert_eq!(
            from_yaml("# nothing set yet\n").pause_gap_minutes,
            DEFAULT_PAUSE_GAP_MINUTES
        );
        assert_eq!(from_yaml("").editor, DEFAULT_EDITOR);
    }

    /// The `notifications` block as YAML.
    fn notifications_of(config: &Config) -> serde_yaml::Value {
        serde_yaml::to_value(config).expect("writes")["notifications"].clone()
    }

    /// Toasts are on, for five seconds, when the file says nothing about them.
    #[test]
    fn notifications_default_to_on_for_five_seconds() {
        for config in [Config::default(), from_yaml(""), from_yaml("editor: vim\n")] {
            let n = notifications_of(&config);
            assert_eq!(n["enabled"], serde_yaml::Value::Bool(true), "{n:?}");
            assert_eq!(n["seconds"], serde_yaml::Value::from(5u32), "{n:?}");
        }
    }

    /// A `notifications` block is read, a key it leaves out keeps its default, and a
    /// mistyped key in it is refused like any other.
    #[test]
    fn a_notifications_block_parses_and_reads_back() {
        let config = parse("notifications:\n  enabled: false\n  seconds: 12\n")
            .expect("a notifications block parses");
        let n = notifications_of(&config);
        assert_eq!(n["enabled"], serde_yaml::Value::Bool(false));
        assert_eq!(n["seconds"], serde_yaml::Value::from(12u32));

        let text = serde_yaml::to_string(&config).expect("writes");
        let back = notifications_of(&parse(&text).expect("reads back"));
        assert_eq!(back, n, "the block survives a save:\n{text}");

        let partial = notifications_of(&from_yaml("notifications:\n  seconds: 9\n"));
        assert_eq!(partial["enabled"], serde_yaml::Value::Bool(true));
        assert_eq!(partial["seconds"], serde_yaml::Value::from(9u32));

        assert!(parse("notifications:\n  secs: 3\n").is_err());
        assert!(parse("notifications:\n  seconds: -1\n").is_err());
    }

    /// The `session.windows` list as YAML.
    fn windows_of(config: &Config) -> serde_yaml::Value {
        serde_yaml::to_value(config).expect("writes")["session"]["windows"].clone()
    }

    /// One window's `(name, command, paste)`; an absent or null key is `None`.
    fn window(w: &serde_yaml::Value) -> (Option<&str>, Option<&str>, Option<&str>) {
        (
            w["name"].as_str(),
            w["command"].as_str(),
            w["paste"].as_str(),
        )
    }

    /// R4a of task 302: with nothing said, `session new` opens a shell and a window running
    /// `claude` with the `complete` prompt pasted in.
    #[test]
    fn session_windows_default_to_a_shell_and_claude_with_complete() {
        for config in [Config::default(), from_yaml(""), from_yaml("editor: vim\n")] {
            let windows = windows_of(&config);
            let list = windows.as_sequence().expect("a list of windows");
            assert_eq!(list.len(), 2, "{windows:?}");
            assert_eq!(window(&list[0]), (Some("shell"), None, None));
            assert_eq!(
                window(&list[1]),
                (Some("claude"), Some("claude"), Some("complete"))
            );
        }
    }

    /// R4a: a `session.windows` block is read in order, a window may leave out `command` and
    /// `paste`, and the block survives a save.
    #[test]
    fn a_session_windows_block_parses_and_reads_back() {
        let config = parse(
            "session:\n  windows:\n    - name: edit\n      command: nvim\n    - name: agent\n      command: claude\n      paste: develop\n    - name: logs\n",
        )
        .expect("a session block parses");
        let windows = windows_of(&config);
        let list = windows.as_sequence().expect("a list");
        assert_eq!(
            list.iter().map(window).collect::<Vec<_>>(),
            [
                (Some("edit"), Some("nvim"), None),
                (Some("agent"), Some("claude"), Some("develop")),
                (Some("logs"), None, None),
            ]
        );
        let text = serde_yaml::to_string(&config).expect("writes");
        assert_eq!(
            windows_of(&parse(&text).expect("reads back")),
            windows,
            "the block survives a save:\n{text}"
        );
    }

    /// R4a: a mistyped key, in a window or in `session`, is refused like any other, and a
    /// window needs a name.
    #[test]
    fn a_mistyped_session_key_is_rejected() {
        assert!(parse("session:\n  windows:\n    - name: a\n      cmd: claude\n").is_err());
        assert!(parse("session:\n  window:\n    - name: a\n").is_err());
        assert!(parse("session:\n  windows:\n    - command: claude\n").is_err());
        assert!(parse("session:\n  windows: []\n").is_ok());
    }

    /// Task 184 R4: only an `editor` the file names is one; the default leaves the choice to
    /// `$VISUAL` and `$EDITOR`.
    #[test]
    fn an_editor_is_named_only_by_the_file() {
        assert_eq!(from_yaml("").editor_named(), None);
        assert_eq!(from_yaml("pause_gap_minutes: 5\n").editor_named(), None);
        assert_eq!(from_yaml("editor: vim\n").editor_named(), Some("vim"));
        assert_eq!(Config::default().editor_named(), None);
    }

    #[test]
    fn a_config_written_reads_back_the_same() {
        let mut config = Config {
            editor: "vim".into(),
            pause_gap_minutes: 30,
            ..Config::default()
        };
        config.task.status = TaskStatus::Wip;
        config.project.github = true;
        let text = serde_yaml::to_string(&config).expect("writes");
        let back = parse(&text).expect("reads");
        assert_eq!(back.editor, "vim");
        assert_eq!(back.pause_gap_minutes, 30);
        assert_eq!(back.task.status, TaskStatus::Wip);
        assert_eq!(back.project, config.project);
        assert!(
            !text.contains("db_path"),
            "an unset database path is not written"
        );
    }

    /// `load` returns what it read, `config()` then hands out the same value.
    #[test]
    fn load_reads_the_file_once_and_config_returns_it() {
        let name = "load_reads_the_file_once_and_config_returns_it";
        if crate::fixtures::in_scratch_config(module_path!(), name, Some("pause_gap_minutes: 42\n"))
        {
            return;
        }
        let loaded = load().expect("loads");
        assert_eq!(loaded.pause_gap_minutes, 42);
        assert!(std::ptr::eq(loaded, config()));
    }

    /// A bad file is an error value (`InvalidConfig`), never an exit.
    #[test]
    fn load_reports_an_invalid_file_instead_of_exiting() {
        let name = "load_reports_an_invalid_file_instead_of_exiting";
        if crate::fixtures::in_scratch_config(module_path!(), name, Some("pause_gap: 5\n")) {
            return;
        }
        assert!(matches!(load(), Err(IterError::InvalidConfig { .. })));
    }

    /// Reading the config before `load` is a bug in the caller, and says so by panicking.
    #[test]
    fn config_before_load_is_a_bug_that_panics() {
        let name = "config_before_load_is_a_bug_that_panics";
        if crate::fixtures::in_scratch_config(module_path!(), name, None) {
            return;
        }
        assert!(std::panic::catch_unwind(config).is_err());
    }

    /// V1 of task 344: `iter listen` writes its transcripts to `transcripts/` beside the config
    /// when the file says nothing.
    #[test]
    fn transcripts_sit_beside_the_config_file_by_default() {
        for config in [Config::default(), from_yaml(""), from_yaml("editor: vim\n")] {
            assert_eq!(
                config.transcripts_dir_within(
                    Path::new("/home/u/.config/iter"),
                    Some(Path::new("/home/u"))
                ),
                PathBuf::from("/home/u/.config/iter/transcripts")
            );
        }
    }

    /// V1: `transcripts_dir` in iter.yaml wins, with a leading `~` expanded like `db_path`.
    #[test]
    fn a_configured_transcripts_dir_wins_and_expands_a_leading_tilde() {
        let home = Some(Path::new("/home/u"));
        let dir = Path::new("/home/u/.config/iter");
        assert_eq!(
            from_yaml("transcripts_dir: ~/Notes/talk\n").transcripts_dir_within(dir, home),
            PathBuf::from("/home/u/Notes/talk")
        );
        assert_eq!(
            from_yaml("transcripts_dir: /srv/talk\n").transcripts_dir_within(dir, home),
            PathBuf::from("/srv/talk")
        );
    }

    /// V1: the settings page saves the config whole (unknown keys are refused), so the key must
    /// survive a save; unset, it is not written, like `db_path`.
    #[test]
    fn transcripts_dir_survives_a_save() {
        let config = from_yaml("transcripts_dir: ~/talk\neditor: vim\n");
        let text = serde_yaml::to_string(&config).expect("writes");
        assert!(text.contains("transcripts_dir"), "{text}");
        let back = parse(&text).expect("reads back");
        let (dir, home) = (Path::new("/c"), Some(Path::new("/home/u")));
        assert_eq!(
            back.transcripts_dir_within(dir, home),
            PathBuf::from("/home/u/talk")
        );
        let unset = serde_yaml::to_string(&Config::default()).expect("writes");
        assert!(!unset.contains("transcripts_dir"), "{unset}");
        assert!(
            parse("transcript_dir: ~/talk\n").is_err(),
            "a typo is refused"
        );
    }

    /// V1: the public path function reads the process's config dir, as `db_path` does.
    #[test]
    fn transcripts_dir_is_under_the_config_dir() {
        let name = "transcripts_dir_is_under_the_config_dir";
        if crate::fixtures::in_scratch_config(module_path!(), name, None) {
            return;
        }
        assert_eq!(
            Config::default().transcripts_dir().expect("a config dir"),
            config_dir().unwrap().join("transcripts")
        );
    }

    /// R4 of task 303: an agent may create tasks (the ingest sorts bugs and new work into tasks)
    /// and list them (to look for duplicates first), with nothing to approve.
    #[test]
    fn the_default_allowlist_lets_an_agent_create_and_list_tasks() {
        let allowed = AgentConfig::default().allowed_tools;
        for tool in ["Bash(iter task new *)", "Bash(iter task list *)"] {
            assert!(allowed.iter().any(|t| t == tool), "{tool}: {allowed:?}");
        }
        // and a config that says nothing about the agent keeps them
        let config = from_yaml("pause_gap_minutes: 42\n");
        assert!(
            config
                .agent
                .allowed_tools
                .iter()
                .any(|t| t == "Bash(iter task new *)"),
            "{:?}",
            config.agent.allowed_tools
        );
    }
}
