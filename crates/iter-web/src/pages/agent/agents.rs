//! Agent pages: the list (`/agents`) and one agent (`/agent/{id}/{n}`, `id` the task's).

use crate::{
    pages::agent::{
        instructions::{Use, usage},
        task_compose::{Compose, compose_form},
        task_runs::{label_of, run_acts, state_pill},
    },
    parts::all::*,
    prelude::*,
};
use iter_core::agent::{
    instruction::layers_for_task,
    permissions::{Permissions, for_instruction},
    run::RunRecord,
    taskdir,
};

path_param!(n: u32, error = bad_request);

const LOG_BYTES: usize = 16 * 1024;

fn tail(log: &str) -> (String, bool) {
    let cut = log.len() > LOG_BYTES;
    let start = (log.len().saturating_sub(LOG_BYTES)..=log.len())
        .find(|&i| log.is_char_boundary(i))
        .unwrap_or(log.len());
    (log[start..].to_string(), cut)
}

fn heading(run: &RunRecord) -> String {
    format!("#{} {}", run.n, label_of(&run.instruction))
}

#[component]
async fn use_row(u: &Use) -> Result<impl View> {
    let run = &u.run;
    Ok(view! {
        table_row(
            cell(
                <a class="u" href=(agent_url(u.task_id, run.n))>(heading(run))</a>
                // what it was told to use: only on the row under the pointer
                <span class="hint">(run.model.as_str()) ", " (run.effort.as_str())</span>
            )
            cell(<a class="u muted" href=(task_url(u.task_id))>(u.task.as_str())</a>)
            cell(state_pill(run: run))
        )
    })
}

#[page("/agents")]
pub(super) async fn list_page(cx: &Cx) -> Result<impl View> {
    let _ = cx;
    let db = fresh_db()?;
    let uses = usage(&db, None);
    Ok(view! {
        list_screen(uses: &uses)
    })
}

#[component]
async fn list_screen(uses: &[Use]) -> Result<impl View> {
    Ok(view! {
        frame(title: &["Agents"], current: "/agents",
            page_header(title: "Agents", kicker: Kicker::Eyebrow("Global"))
            data_table(caption: "Agents of every task, the latest first", columns: &["Agent", "Task", "Status"],
                class: "tasks agents", empty: uses.is_empty().then_some("No agent has worked on any task yet."),
                for u in uses.iter() {
                    use_row(u: u)
                }
            )
        )
    })
}

struct Loaded {
    task_id: i64,
    task: String,
    run: RunRecord,
    prompt: String,
    log: String,
    cut: bool,
    /// What the run may and may not do, worked out now (the config, the project and the
    /// instruction as they are); none for a subagent, which iter did not start.
    permissions: Option<Permissions>,
}

fn load(id: i64, n: u32) -> Result<Loaded> {
    let db = fresh_db()?;
    let (task, project) = crate::load::task_with_project(&db, id)?;
    let dir = taskdir::of(&db, &project, &task)?;
    let run = dir.read_run(n)?.ok_or_not_found()?;
    let (log, cut) = tail(&dir.read_log(n).unwrap_or_default());
    let permissions = match run.subagent {
        true => None,
        false => Some(for_instruction(
            &iter_core::config::config().agent.allowed_tools,
            &project,
            &run.instruction,
            &layers_for_task(&db, &project, &task)?,
        )),
    };
    Ok(Loaded {
        task_id: id,
        task: task.label(&project).to_string(),
        prompt: std::fs::read_to_string(dir.run_prompt_path(n)).unwrap_or_default(),
        run,
        log,
        cut,
        permissions,
    })
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Part {
    Prompt,
    Output,
    Settings,
}

/// Settings exists only while the agent waits; the default tab is Prompt when waiting, else Output.
fn part(tab: Option<&str>, waiting: bool) -> Part {
    match tab {
        Some("prompt") => Part::Prompt,
        Some("output") => Part::Output,
        Some("settings") if waiting => Part::Settings,
        _ if waiting => Part::Prompt,
        _ => Part::Output,
    }
}

#[page("/agent/{id}/{n}")]
pub(super) async fn detail_page(cx: &Cx) -> Result<impl View> {
    let id = path_id(cx)?;
    let n = *path_param::<N>(cx)?;
    let query = query_params::<TabQuery>(cx)?;
    let loaded = load(id, n)?;
    let current = part(query.tab.as_deref(), loaded.run.is_queued());
    let raw = query.raw.is_some();
    Ok(view! {
        detail_screen(a: &loaded, part: current, raw: raw)
    })
}

#[component]
async fn actions(task_id: i64, run: &RunRecord) -> Result<impl View> {
    Ok(view! {
        <div class="run-actions">run_acts(task_id: task_id, run: run, stop: "Stop the agent")</div>
    })
}

#[component]
async fn facts(a: &Loaded) -> Result<impl View> {
    let run = &a.run;
    Ok(view! {
        <aside class="panel run-box" aria-labelledby="run-title">
            <h2 id="run-title" class="label">"Agent"</h2>
            <dl>
                <dt>"Status"</dt><dd>state_pill(run: run)</dd>
                <dt>"Instruction"</dt><dd>(label_of(&run.instruction))</dd>
                <dt>"Agent"</dt><dd>(run.agent_label())</dd>
                <dt>"Model"</dt><dd>(run.model.as_str())</dd>
                <dt>"Effort"</dt><dd>(run.effort.as_str())</dd>
                <dt>"Task"</dt><dd><a class="u" href=(task_url(a.task_id))>(a.task.as_str())</a></dd>
                if !run.is_queued() {
                    <dt>"Began"</dt><dd class="mono">(run.started.as_str())</dd>
                }
                if let Some(ended) = &run.ended {
                    <dt>"Ended"</dt><dd class="mono">(ended.as_str())</dd>
                }
                if let Some(code) = run.exit_code {
                    <dt>"Exit code"</dt><dd class="mono">(code.to_string())</dd>
                }
                if let Some(branch) = &run.branch {
                    <dt>"Branch"</dt><dd class="mono">(branch.as_str())</dd>
                }
            </dl>
            permissions_part(permissions: a.permissions.as_ref())
            actions(task_id: a.task_id, run: run)
        </aside>
    })
}

/// What the agent may run (folded: the list is long) and what it may not (open); a subagent's
/// session decides for it.
#[component]
async fn permissions_part(permissions: Option<&Permissions>) -> Result<impl View> {
    Ok(view! {
        if let Some(p) = permissions {
            if !p.allowed.is_empty() {
                <details class="tools">
                    <summary class="label">"Allowed " count_badge(n: p.allowed.len(), noun: "tools")</summary>
                    tool_list(tools: &p.allowed)
                </details>
            }
            if !p.disallowed.is_empty() {
                <details class="tools" open="">
                    <summary class="label">"Denied " count_badge(n: p.disallowed.len(), noun: "tools")</summary>
                    tool_list(tools: &p.disallowed)
                </details>
            }
        } else {
            <p class="tools-note">"A subagent: the session's own permissions apply."</p>
        }
    })
}

#[component]
async fn tool_list(tools: &[String]) -> Result<impl View> {
    Ok(view! {
        <ul class="tool-list">
            for tool in tools.iter() {
                <li class="mono">(tool.as_str())</li>
            }
        </ul>
    })
}

#[component]
async fn prompt_part(a: &Loaded) -> Result<impl View> {
    Ok(view! {
        if a.prompt.trim().is_empty() {
            empty_line("No prompt was written.")
        } else {
            prose_text(text: &a.prompt)
        }
    })
}

#[component]
async fn output_part(a: &Loaded, raw: bool) -> Result<impl View> {
    let base = agent_url(a.task_id, a.run.n);
    let other = if raw {
        page_url(&base, &[("tab", Some("output"))])
    } else {
        page_url(&base, &[("tab", Some("output")), ("raw", Some("1"))])
    };
    Ok(view! {
        // the page follows a running agent's log on its own: the marker tells live.js to refresh
        // when the logs' part of the live version moves (other pages ignore it)
        if a.run.is_running() {
            <span hidden="" data-follows-log=""></span>
        }
        if let Some(why) = a.run.lost_reason() {
            <p class="empty-line">"Lost. " (why)</p>
        }
        if a.log.is_empty() {
            empty_line("Nothing printed yet.")
        } else {
            if a.cut {
                <p class="empty-line">"The start of the log is not shown."</p>
            }
            if raw {
                <pre class="log" tabindex="0">(a.log.as_str())</pre>
            } else {
                prose_text(text: &a.log)
            }
        }
        <p class="output-links">
            if !a.log.is_empty() {
                <a class="u" href=(other.as_str())>(if raw { "Show formatted" } else { "Show raw" })</a>
            }
        </p>
    })
}

/// The instruction is fixed: a different one is a new agent.
#[component]
async fn settings_part(a: &Loaded) -> Result<impl View> {
    let run = &a.run;
    let c = Compose {
        instruction: run.instruction.clone(),
        offered: Vec::new(),
        run: Some(run.n),
        model: run.model.clone(),
        effort: run.effort.clone(),
        prompt: a.prompt.clone(),
        error: None,
    };
    Ok(view! { compose_form(task_id: a.task_id, c: &c, harness: run.agent, close: None) })
}

#[component]
async fn detail_screen(a: &Loaded, part: Part, raw: bool) -> Result<impl View> {
    let run = &a.run;
    let base = agent_url(a.task_id, run.n);
    let tab =
        |label: &'static str, key: &str| Tab::link(label, page_url(&base, &[("tab", Some(key))]));
    let mut items = vec![
        tab("Prompt", "prompt").marked(part == Part::Prompt),
        tab("Output", "output").marked(part == Part::Output),
    ];
    if run.is_queued() {
        items.push(tab("Settings", "settings").marked(part == Part::Settings));
    }
    let title = heading(run);
    let crumbs = [
        Crumb::link("Agents", agents_url()),
        Crumb::link(a.task.as_str(), agent_tab_url(&task_url(a.task_id))),
        Crumb::label(format!("#{}", run.n)),
    ];
    let parts = [a.task.as_str(), "Agent"];
    Ok(view! {
        frame(title: &parts, current: "/agents",
            page_header(title: &title, kicker: Kicker::Crumbs(&crumbs))
            tabs(label: "Sections", items: &items)
            info_columns(
                <div>
                    if part == Part::Settings {
                        settings_part(a: a)
                    } else if part == Part::Output {
                        output_part(a: a, raw: raw)
                    } else {
                        prompt_part(a: a)
                    }
                </div>
                facts(a: a)
            )
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_log_is_shown_from_its_end_on_a_character_boundary() {
        assert_eq!(tail("short"), ("short".to_string(), false));
        let long = format!("start{}end", "é".repeat(LOG_BYTES));
        let (text, cut) = tail(&long);
        assert!(cut && text.ends_with("end") && !text.contains("start"));
        assert!(text.len() <= LOG_BYTES);
    }

    #[test]
    fn the_tab_depends_on_whether_the_agent_has_begun() {
        assert_eq!(part(None, true), Part::Prompt);
        assert_eq!(part(Some("settings"), true), Part::Settings);
        assert_eq!(part(Some("output"), true), Part::Output);
        assert_eq!(part(None, false), Part::Output);
        assert_eq!(part(Some("settings"), false), Part::Output);
        assert_eq!(part(Some("prompt"), false), Part::Prompt);
        assert_eq!(part(Some("nonsense"), false), Part::Output);
    }

    #[test]
    fn the_title_says_the_number_and_what_it_does() {
        let mut run = RunRecord {
            n: 3,
            agent: iter_core::agent::run::Harness::Claude,
            model: "haiku".into(),
            effort: "low".into(),
            instruction: "develop".into(),
            wants_worktree: true,
            status: iter_core::agent::run::Status::Done,
            started: "2026-10-30 10:00:00".into(),
            ended: None,
            exit_code: Some(0),
            branch: None,
            worktree: None,
            pid: None,
            subagent: false,
        };
        assert_eq!(heading(&run), "#3 Develop");
        run.instruction = "review".into();
        assert_eq!(heading(&run), "#3 review");
    }
}
