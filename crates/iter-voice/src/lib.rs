//! `iter listen`: the microphone cut into turns and transcribed (ears), a Claude session that
//! drives iter (brain), and `say` (mouth), in a loop that writes only the user's words to the
//! transcript. Started by `iter-cli`'s `main.rs` under the cargo feature `voice`.

mod audio;
mod awaiting;
mod brain;
mod ears;
mod gate;
mod ingest;
mod listen;
mod models;
mod mouth;
mod transcript;

#[cfg(test)]
mod audio_tests;
#[cfg(test)]
mod brain_tests;
#[cfg(test)]
mod ears_tests;
#[cfg(test)]
mod ingest_tests;
#[cfg(test)]
mod listen_tests;
#[cfg(test)]
mod models_tests;
#[cfg(test)]
mod mouth_tests;
#[cfg(test)]
mod transcript_tests;

use iter_core::agent::ingest_job::ingest_transcript_in_background;
use iter_core::agent::instruction::{self, Source};
use iter_core::agent::state::task_states;
use iter_core::app::App;
use iter_core::db::{Db, Table};
use iter_core::error::{AgentError, IterError};
use iter_core::models::{Project, Task, TaskState, TaskStatus};
use iter_core::tmux::TmuxClient;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

pub use iter_core::error::Result;

/// The flags of `iter listen`.
pub struct Options {
    /// Transcripts only: no agent, nothing spoken but the awaiting tasks.
    pub no_agent: bool,
    /// Print the replies, do not speak them.
    pub quiet: bool,
    /// The model of the voice agent (`haiku`).
    pub agent_model: String,
    /// A WAV file instead of the microphone.
    pub wav: Option<PathBuf>,
}

/// Runs `iter listen` until Ctrl-C (or the end of the WAV file).
pub fn listen(app: &App, options: Options) -> Result<()> {
    let config = iter_core::config::config();
    let transcripts = config.transcripts_dir()?;
    // the instruction first: a missing one is said before the models are downloaded
    let instruction = match options.no_agent {
        true => String::new(),
        false => voice_instruction(&app.db)?,
    };
    let models = iter_core::config::config_dir()?.join("models");
    models::fetch(&models)?;
    eprintln!("loading whisper...");
    let whisper = ears::Whisper::load(
        &models.join(models::WHISPER.file),
        &models.join(models::VAD.file),
    )?;

    let mut mouth: Box<dyn mouth::Mouth> = match options.quiet {
        true => Box::new(mouth::Silent),
        false => Box::new(mouth::Say::new(PathBuf::from("say"))),
    };
    let mut claude = brain::Claude::new(
        PathBuf::from("claude"),
        transcripts.clone(),
        options.agent_model.clone(),
        instruction,
    );
    let brain: Option<&mut dyn brain::Brain> = match options.no_agent {
        true => None,
        false => Some(&mut claude),
    };
    let mut watch = Tasks { db: &app.db };
    let mut out = std::io::stdout();
    let mut on_close = |path: &Path, names: &[String]| ingest_conversation(&app.db, path, names);
    let parts = listen::Parts {
        transcripts: &transcripts,
        brain,
        mouth: mouth.as_mut(),
        watch: &mut watch,
        out: &mut out,
        on_close: &mut on_close,
    };
    println!("transcripts go to {}", transcripts.display());
    match &options.wav {
        // paced when an agent answers, so it has the time to answer and be interrupted
        Some(file) => listen::run(ears::from_wav(file, whisper, !options.no_agent)?, parts),
        None => {
            let stop = Arc::new(AtomicBool::new(false));
            let flag = stop.clone();
            let _ = ctrlc::set_handler(move || {
                // a second Ctrl-C does not wait for the conversation to close. `_exit`, not
                // `process::exit`: exit's C++ static destructors free ggml's Metal device while
                // the whisper model on another thread still holds its buffers, and ggml aborts.
                if flag.swap(true, Ordering::SeqCst) {
                    // SAFETY: `_exit` only ends the process; it touches no Rust state.
                    unsafe { libc::_exit(130) };
                }
                eprintln!("\nclosing the conversation (Ctrl-C again to leave at once)");
            });
            let (_stream, heard) = ears::from_microphone(whisper, stop)?;
            println!("listening (Ctrl-C to stop)");
            listen::run(heard, parts)
        }
    }
}

/// The `voice` instruction's prompt: the current project's layers if there is one, else iter's
/// config folder (`<config>/instructions/voice.md`). Like the other instructions it is not
/// compiled in: when it is not installed, the error says where it is expected and where iter's
/// copy is.
fn voice_instruction(db: &Db) -> Result<String> {
    let layers = match iter_core::locate::current_project(db) {
        Ok(project) => instruction::layers_of(db, &project)?,
        Err(_) => instruction::global()
            .map(|d| vec![(Source::Global, d)])
            .unwrap_or_default(),
    };
    let found = match instruction::resolve("voice", &layers) {
        Ok(found) => found,
        Err(AgentError::InstructionNotFound { path, .. }) => {
            return Err(IterError::CommandFailed(missing_instruction(&path)));
        }
        Err(e) => return Err(e.into()),
    };
    Ok(instruction::split(&found.raw).1.to_string())
}

/// What to do when `voice.md` is not installed: the file expected, and iter's copy (the repo this
/// binary was built from, if it is still there).
fn missing_instruction(expected: &Path) -> String {
    let dir = expected.parent().unwrap_or(expected);
    let shipped = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../instructions/voice.md");
    let install = match shipped.canonicalize() {
        Ok(shipped) => format!(
            "iter ships it as {}: `mkdir -p {dir} && cp {from} {dir}/`",
            shipped.display(),
            dir = iter_core::process::shell_word(&dir.display().to_string()),
            from = iter_core::process::shell_word(&shipped.display().to_string()),
        ),
        Err(_) => format!(
            "iter ships it in its repository as instructions/voice.md: copy it into {}",
            dir.display()
        ),
    };
    format!(
        "`iter listen` needs the instruction `voice`, and {} is missing. {install} (or run with --no-agent)",
        expected.display()
    )
}

/// The real watch: the open tasks whose agent waits for the user, by label.
struct Tasks<'a> {
    db: &'a Db,
}

impl listen::Watch for Tasks<'_> {
    fn awaiting(&mut self) -> Vec<String> {
        let look = || -> Result<Vec<String>> {
            let labels = self
                .db
                .task_labels(None, &[TaskStatus::Queue, TaskStatus::Wip])?;
            let tasks: Vec<Task> = self
                .db
                .list::<Task>()?
                .into_iter()
                .filter(|t| labels.iter().any(|l| l.id == t.id()))
                .collect();
            let states = task_states(self.db, &TmuxClient::system(), &tasks)?;
            Ok(labels
                .into_iter()
                .filter(|l| states.get(&l.id) == Some(&TaskState::Awaiting))
                .map(|l| l.to_string())
                .collect())
        };
        look().unwrap_or_else(|e| {
            eprintln!("warning: could not read the tasks: {e}");
            Vec::new()
        })
    }
}

/// Starts an ingest of a closed conversation into the wiki of each project the agent named
/// (`said`, its answer's lines), else the current project's; a refusal is a warning, never a
/// failure of `listen`.
fn ingest_conversation(db: &Db, path: &Path, said: &[String]) {
    println!("conversation closed: {}", path.display());
    let projects: Vec<Project> = db.list::<Project>().unwrap_or_default();
    let names: Vec<String> = projects.iter().map(|p| p.name.clone()).collect();
    let current = iter_core::locate::current_project(db).ok().map(|p| p.name);
    let targets = ingest::chosen(said, &names, current.as_deref());
    if targets.is_empty() {
        println!(
            "no project chosen for it; to ingest it: iter wiki ingest --project <project> --transcript {} --detach",
            iter_core::process::shell_word(&path.display().to_string())
        );
    }
    for name in targets {
        let Some(project) = projects.iter().find(|p| p.name == name) else {
            continue;
        };
        match ingest_transcript_in_background(db, project, path) {
            Ok(()) => println!(
                "ingesting it into the wiki of {name} (`iter wiki pending --project {}` to review)",
                iter_core::process::shell_word(&name)
            ),
            Err(e) => eprintln!("warning: could not ingest it into the wiki of {name}: {e}"),
        }
    }
}
