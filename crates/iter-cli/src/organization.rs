//! `iter organization` -- grouping projects and reporting across them.

use crate::Run;
use crate::args::{OrgPushArgs, OrganizationCommand, ReportOpts};
use crate::editor::buffer_from_arg;
use crate::entity::{create, delete_group, print_group, update_group};
use crate::output::{list_names, report_header};
use iter_core::app::App;
use iter_core::config::config;
use iter_core::db::Table;
use iter_core::error::{IterError, Result};
use iter_core::github::GhCli;
use iter_core::locate::group_or_current;
use iter_core::models::Organization;
use iter_core::platform::JsonWebhook;
use iter_core::process::run_status;
use iter_core::push::{self, Target};
use iter_core::reporting::{OrganizationInfo, print_report, project_reports};
use iter_core::secret::{self, KeyStore, Keychain, Secret};
use std::io::IsTerminal;

impl Run for OrganizationCommand {
    fn run(&self, app: &App) -> Result<()> {
        match self {
            Self::New { from_file } => {
                buffer_from_arg(from_file.as_deref())?;
                create(&app.db, &Organization::template(&config().project))
            }
            Self::Edit {
                name,
                from_file,
                print,
            } => {
                buffer_from_arg(from_file.as_deref())?;
                let existing = group_or_current::<Organization>(&app.db, name.name())?;
                if *print {
                    return print_group(&app.db, existing);
                }
                let (id, old) = (existing.id(), existing.name.clone());
                update_group(&app.db, existing)?;
                // an edit that was cancelled or failed has the same name
                match app.db.get::<Organization>(id)? {
                    Some(now) => secret::rename_for(&old, &now.name),
                    None => Ok(()),
                }
            }
            Self::Delete { name } => {
                let existing = group_or_current::<Organization>(&app.db, name.name())?;
                delete_group(&app.db, &existing)?;
                // the key is kept by name: with the organization gone, nothing
                // could reach it again (best effort: the row is already gone)
                let _ = Keychain.delete(&existing.name);
                Ok(())
            }
            Self::Info { name, report } => organization_info(app, name.name(), report),
            Self::Key { name, clear } => org_key(app, name.name(), *clear),
            Self::Push(args) => org_push(app, args),
            Self::List => list_names::<Organization>(&app.db),
        }
    }
}

/// The organization's report for a period: every project worked on, its tasks and the sessions behind them;
/// projects and tasks without a session in the period are left out.
fn organization_info(app: &App, name: Option<&str>, opts: &ReportOpts) -> Result<()> {
    let db = &app.db;
    let organization: Organization = group_or_current(db, name)?;
    let organization_id = organization.id();
    let now = app.now;
    let range = opts.range(now)?;

    let (projects, all_sessions) = project_reports(
        db,
        &db.projects_in::<Organization>(organization_id)?,
        range,
        now,
    )?;

    let info = OrganizationInfo {
        header: report_header(
            (organization.name.clone(), &organization.description),
            &organization,
            range,
            &all_sessions,
            now,
        )?,
        projects,
    };
    print_report(&info, opts.format)
}

/// Sets the organization's API key from the first line of stdin (prompting
/// without echo on a terminal), or removes it. The key is never an argument.
fn org_key(app: &App, name: Option<&str>, clear: bool) -> Result<()> {
    let organization = group_or_current::<Organization>(&app.db, name)?;
    if clear {
        Keychain.delete(&organization.name)?;
        println!("Cleared the API key of '{}'.", organization.name);
        return Ok(());
    }
    let key = read_secret(&format!("API key for '{}': ", organization.name))?;
    let key = Secret::new(&key).ok_or_else(|| IterError::CommandFailed("no key given".into()))?;
    Keychain.set(&organization.name, &key)?;
    println!(
        "Stored the API key of '{}' in the keychain.",
        organization.name
    );
    Ok(())
}

fn read_secret(prompt: &str) -> Result<String> {
    let tty = std::io::stdin().is_terminal();
    if tty {
        eprint!("{prompt}");
        let _ = run_status("stty", None, &["-echo"]);
    }
    let mut line = String::new();
    let read = std::io::stdin().read_line(&mut line);
    if tty {
        let _ = run_status("stty", None, &["echo"]);
        eprintln!();
    }
    read?;
    Ok(line)
}

fn confirm(question: &str) -> bool {
    if !std::io::stdin().is_terminal() {
        return false;
    }
    eprint!("{question} [y/N] ");
    let mut answer = String::new();
    std::io::stdin().read_line(&mut answer).is_ok() && answer.trim().eq_ignore_ascii_case("y")
}

fn red(text: &str) -> String {
    match std::io::stdout().is_terminal() {
        true => format!("\x1b[31m{text}\x1b[0m"),
        false => text.to_string(),
    }
}

/// The plan, the platform's warnings about the target, and the days it already holds.
fn show(prepared: &push::Prepared) {
    print!("{}", prepared.plan.preview());
    for warning in &prepared.warnings {
        eprintln!("warning: {warning}");
    }
    for line in prepared.check.conflict_lines() {
        println!("{}", red(&format!("CONFLICT {line}")));
    }
}

fn org_push(app: &App, args: &OrgPushArgs) -> Result<()> {
    let db = &app.db;
    let organization: Organization = group_or_current(db, args.name.name())?;
    if organization.platform_url.trim().is_empty() {
        return Err(IterError::CommandFailed(format!(
            "organization '{}' has no time platform URL: set platform_url with `iter org edit`",
            organization.name
        )));
    }
    let range = args.report.range(app.now)?;
    let mut target = Target::of(&organization);
    if let Some(value) = &args.platform_organization {
        target.organization = value.clone();
    }
    if let Some(value) = &args.activity {
        target.activity = value.clone();
    }
    let prepare = |platform: &JsonWebhook| {
        push::prepare(db, &organization, range, app.now, &target, platform)
    };
    // the platform is asked what it already holds (read-only), so a dry run shows conflicts too
    let platform = secret::resolve_env(&Keychain, &organization.name)
        .and_then(|key| JsonWebhook::new(&organization.platform_url, key));
    let prepared = match (&platform, args.dry_run) {
        (Ok(platform), false) => Some(prepare(platform)?),
        (Ok(platform), true) => prepare(platform)
            .map_err(|e| eprintln!("warning: {e}"))
            .ok(),
        (Err(_), true) => None,
        (Err(e), false) => return Err(IterError::Platform(e.to_string())),
    };

    if args.dry_run {
        match &prepared {
            Some(prepared) => show(prepared),
            None => {
                let plan = push::plan(db, &organization, range, app.now, &target)?;
                print!("{}", plan.preview());
                println!(
                    "\nThe platform was not asked what it already holds (no API key, or it did not answer)."
                );
            }
        }
        println!("\nDry run: nothing was sent.");
        return Ok(());
    }

    let (Ok(platform), Some(prepared)) = (&platform, &prepared) else {
        return Err(IterError::Platform("the platform was not asked".into()));
    };
    show(prepared);
    if let Some(line) = prepared.check.already_pushed_line()
        && !args.force
    {
        println!("\n{line}");
        if !confirm("Push anyway?") {
            return Err(IterError::CommandFailed(
                "not pushed (use --force to push without asking)".into(),
            ));
        }
    }
    let items = push::execute(
        db,
        &organization,
        &prepared.plan,
        &prepared.check,
        prepared.resolved()?,
        platform,
        &GhCli::system(),
        app.now,
    )?;
    println!();
    for item in &items {
        match item.error {
            Some(_) => println!("{}", red(&item.line())),
            None => println!("{}", item.line()),
        }
    }
    match items.iter().any(|i| i.error.is_some()) {
        true => Err(IterError::CommandFailed(
            "some steps failed or were skipped (see above)".into(),
        )),
        false => Ok(()),
    }
}
