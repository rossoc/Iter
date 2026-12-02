//! `--help` of every subcommand, pinned ("the same commands and `--help`"). The
//! reorganisation moves the argument types between modules and crates; none of that may change
//! what a person reads. The snapshot is `crates/iter-cli/src/help_snapshot.txt`; after a change to the help on
//! purpose, `ITER_UPDATE_HELP=1 cargo test help_tests` rewrites it.
//!
//! `serve` exists only with the `web` feature, `listen` only with `voice` and `mcp` only with
//! `mcp`, so all three ([`FEATURE_GATED`]) are left out of the snapshot: it is the same with and
//! without them.

use clap::Command;

/// The commands a cargo feature gates (`serve`: web, `listen`: voice, `mcp`: mcp), left out of
/// the snapshot so it is the same with and without default features.
const FEATURE_GATED: [&str; 3] = ["serve", "listen", "mcp"];

/// Whether `name` is a command a cargo feature gates.
fn gated(name: &str) -> bool {
    FEATURE_GATED.contains(&name)
}

fn render(command: &mut Command, path: &str, out: &mut String) {
    let help = command.render_long_help().to_string();
    out.push_str(&format!("===== {path}\n"));
    for line in help
        .lines()
        .filter(|l| !l.split_whitespace().next().is_some_and(gated))
    {
        out.push_str(line.trim_end());
        out.push('\n');
    }
    for sub in command.get_subcommands_mut() {
        let name = sub.get_name().to_string();
        if !gated(&name) && name != "help" {
            render(sub, &format!("{path} {name}"), out);
        }
    }
}

#[test]
fn the_help_of_every_subcommand_is_unchanged() {
    let mut command = super::run::command();
    command.build();
    let mut now = String::new();
    render(&mut command, "iter", &mut now);
    let file = concat!(env!("CARGO_MANIFEST_DIR"), "/src/help_snapshot.txt");
    if std::env::var_os("ITER_UPDATE_HELP").is_some() {
        std::fs::write(file, &now).expect("snapshot written");
    }
    let before = std::fs::read_to_string(file).expect("crates/iter-cli/src/help_snapshot.txt");
    if before != now {
        let first = before
            .lines()
            .zip(now.lines())
            .position(|(a, b)| a != b)
            .unwrap_or(before.lines().count().min(now.lines().count()));
        panic!(
            "the help changed near line {}:\n  was: {:?}\n  now: {:?}",
            first + 1,
            before.lines().nth(first),
            now.lines().nth(first)
        );
    }
}

/// R2 of task 413: no feature-gated command is in the snapshot, neither its section nor its row
/// in `iter --help`, so the snapshot holds with `--no-default-features` too. Fails today: `iter
/// mcp` is there.
#[test]
fn the_snapshot_has_no_feature_gated_command() {
    let snapshot = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/src/help_snapshot.txt"
    ))
    .expect("crates/iter-cli/src/help_snapshot.txt");
    let top = section(&snapshot, "iter");
    for name in FEATURE_GATED {
        assert!(
            !snapshot.contains(&format!("===== iter {name}\n")),
            "`iter {name}` is a feature's, its section is left out of the snapshot"
        );
        assert!(
            !top.lines()
                .any(|l| l.split_whitespace().next() == Some(name)),
            "`{name}` is a feature's, its row is left out of `iter --help`"
        );
    }
}

/// The help of `===== {command}` in the snapshot: from its header to the next one.
fn section<'a>(snapshot: &'a str, command: &str) -> &'a str {
    let header = format!("===== {command}\n");
    let at = snapshot
        .find(&header)
        .unwrap_or_else(|| panic!("the snapshot has no `{command}`"))
        + header.len();
    let rest = &snapshot[at..];
    &rest[..rest.find("===== ").unwrap_or(rest.len())]
}

/// R6 of task 303: the snapshot is regenerated with the new commands and flags (R1, R2, R3,
/// R8), and the README tells a person about them. Fails today: none of them exists.
#[test]
fn the_snapshot_and_the_readme_have_the_commands_of_task_303() {
    let snapshot = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/src/help_snapshot.txt"
    ))
    .expect("crates/iter-cli/src/help_snapshot.txt");
    let wanted: [(&str, &[&str]); 5] = [
        ("iter note today", &["--print"]),
        (
            "iter task new",
            &["--name", "--description", "--tag", "--status"],
        ),
        ("iter task edit", &["--tag", "--untag"]),
        ("iter instruction list", &[]),
        ("iter instruction show", &[]),
    ];
    for (command, flags) in wanted {
        let help = section(&snapshot, command);
        for flag in flags {
            assert!(
                help.contains(flag),
                "`{command}` --help has no {flag}:\n{help}"
            );
        }
    }
    let readme = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../README.md"))
        .expect("README.md");
    for words in [
        "--print",
        "--name",
        "--untag",
        "iter instruction list",
        "iter instruction show",
    ] {
        assert!(
            readme.contains(words),
            "the README does not mention `{words}`"
        );
    }
}

/// Every subcommand has help to pin: a leaf the walk missed would pass the snapshot unseen.
#[test]
fn the_snapshot_covers_the_commands_a_person_runs() {
    let snapshot = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/src/help_snapshot.txt"
    ))
    .expect("crates/iter-cli/src/help_snapshot.txt");
    for command in [
        "iter task",
        "iter task list",
        "iter task pull",
        "iter session new",
        "iter wiki ingest",
        "iter note sketch read",
    ] {
        assert!(
            snapshot.contains(&format!("===== {command}\n")),
            "{command}"
        );
    }
}

/// R10 and R4 of task 340: the snapshot is regenerated with `iter task list --format` and the
/// states `--status` takes, and with the hidden `iter internal agent` the claude hooks call.
/// Fails today: neither is there.
#[test]
fn the_snapshot_has_the_states_of_task_340() {
    let snapshot = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/src/help_snapshot.txt"
    ))
    .expect("crates/iter-cli/src/help_snapshot.txt");
    let list = section(&snapshot, "iter task list");
    for words in ["--format", "--status", "live", "running", "awaiting"] {
        assert!(
            list.contains(words),
            "`iter task list` --help has no {words}:\n{list}"
        );
    }
    let agent = section(&snapshot, "iter internal agent");
    for words in ["awaiting", "working"] {
        assert!(
            agent.contains(words),
            "`iter internal agent` --help has no {words}:\n{agent}"
        );
    }
}

/// V7 of task 344: the snapshot is regenerated with `iter wiki ingest --transcript`, and the
/// README has an `iter listen` section that says how to install it (the feature), what the agent
/// may do and how to open its session. Fails today: none of it is there.
#[test]
fn the_snapshot_and_the_readme_have_the_voice_of_task_344() {
    let snapshot = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/src/help_snapshot.txt"
    ))
    .expect("crates/iter-cli/src/help_snapshot.txt");
    let ingest = section(&snapshot, "iter wiki ingest");
    assert!(
        ingest.contains("--transcript"),
        "`iter wiki ingest` --help has no --transcript:\n{ingest}"
    );
    assert!(
        !snapshot.contains("===== iter listen"),
        "listen is a feature's, left out of the snapshot"
    );
    let readme = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../README.md"))
        .expect("README.md");
    for words in [
        "iter listen",
        "--features voice",
        "--no-agent",
        "transcripts_dir",
        "claude --resume",
    ] {
        assert!(
            readme.contains(words),
            "the README does not mention `{words}`"
        );
    }
}

/// R10 of task 184: the snapshot is regenerated with the non-interactive flags, and the help of
/// `task new` / `task edit` shows an example an agent can copy (a line running the command with
/// its flags). Fails today: none of the flags is there.
#[test]
fn the_snapshot_has_the_agent_flags_of_task_184() {
    let snapshot = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/src/help_snapshot.txt"
    ))
    .expect("crates/iter-cli/src/help_snapshot.txt");
    let wanted: [(&str, &[&str]); 5] = [
        (
            "iter task new",
            &[
                "--from-file",
                "--description-file",
                "--start-time",
                "--duration",
                "--branch-prefix",
                "--dry-run",
                "--duplicate",
                "--format",
            ],
        ),
        (
            "iter task edit",
            &[
                "--from-file",
                "--name",
                "--description-file",
                "--status",
                "--start-time",
                "--duration",
                "--branch-prefix",
                "--issue",
                "--dry-run",
                "--format",
            ],
        ),
        ("iter task info", &["json"]),
        ("iter project edit", &["--from-file"]),
        ("iter organization edit", &["--from-file"]),
    ];
    for (command, flags) in wanted {
        let help = section(&snapshot, command);
        for flag in flags {
            assert!(
                help.contains(flag),
                "`{command}` --help has no {flag}:\n{help}"
            );
        }
    }
    for (command, flag) in [("iter task new", "--name"), ("iter task edit", "--status")] {
        let help = section(&snapshot, command);
        assert!(
            help.lines()
                .any(|l| l.trim_start().starts_with(command) && l.contains(flag)),
            "`{command}` --help has no example running `{command} ... {flag}`:\n{help}"
        );
    }
}

/// R14 of task 184 (round 2): `task edit`, `project edit` and `organization edit` take `--print`
/// (the editor buffer on stdout, for the `--from-file` round trip), and the snapshot shows it.
/// Fails today: no `--print` on any of them.
#[test]
fn the_snapshot_has_print_on_every_edit_of_task_184() {
    let snapshot = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/src/help_snapshot.txt"
    ))
    .expect("crates/iter-cli/src/help_snapshot.txt");
    for command in [
        "iter task edit",
        "iter project edit",
        "iter organization edit",
    ] {
        let help = section(&snapshot, command);
        assert!(
            help.contains("--print"),
            "`{command}` --help has no --print:\n{help}"
        );
    }
}

/// R1 of task 431: `project new|edit` and `organization new|edit` say "the editor" (the one
/// `ITER_EDITOR`, `editor:`, `$VISUAL` or `$EDITOR` picks), not "nvim", like `task new|edit` do;
/// read from the commands themselves, so it does not lean on the snapshot. Fails today: they say
/// "in nvim".
#[test]
fn project_and_organization_help_name_the_editor_not_nvim() {
    let mut command = super::run::command();
    command.build();
    for group in ["project", "organization"] {
        let group_command = command
            .find_subcommand_mut(group)
            .unwrap_or_else(|| panic!("`iter {group}`"));
        let listing = group_command.render_long_help().to_string();
        assert!(
            !listing.contains("nvim"),
            "`iter {group} --help` names nvim:\n{listing}"
        );
        for verb in ["new", "edit"] {
            let help = group_command
                .find_subcommand_mut(verb)
                .unwrap_or_else(|| panic!("`iter {group} {verb}`"))
                .render_long_help()
                .to_string();
            assert!(
                !help.contains("nvim") && help.contains("editor"),
                "`iter {group} {verb} --help` should say the editor, not nvim:\n{help}"
            );
        }
    }
}
