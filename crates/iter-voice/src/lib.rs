//! `iter listen`: the microphone cut into turns and transcribed (ears), a Claude session that
//! drives iter (brain, in `iter_core::voice`), and `say` (mouth), in a loop that writes both sides
//! and the session to the transcript. While it runs it holds `<transcripts>/listen.pid`, and a turn
//! typed on the web reaches it through `<transcripts>/inbox/`. Started by `iter-cli`'s `main.rs` under the cargo feature `voice`.

mod audio;
mod awaiting;
mod ears;
mod echo;
mod gate;
mod ingest;
mod listen;
mod models;
mod mouth;

#[cfg(test)]
mod audio_tests;
#[cfg(test)]
mod brain_tests;
#[cfg(test)]
mod ears_tests;
#[cfg(test)]
mod echo_tests;
#[cfg(test)]
mod ingest_tests;
#[cfg(test)]
mod interrupt_tests;
#[cfg(test)]
mod listen_tests;
#[cfg(test)]
mod models_tests;
#[cfg(test)]
mod mouth_tests;

use iter_core::agent::state::task_states;
use iter_core::app::App;
use iter_core::db::{Db, Table};
use iter_core::models::{Project, Task, TaskState, TaskStatus};
use iter_core::tmux::TmuxClient;
use iter_core::voice::closing_ingest::ingest_transcript_in_background;
use iter_core::voice::{brain, listen_state};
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
    // the pid file first: a second listen is refused before anything is loaded
    let _claim = listen_state::claim(&transcripts)?;
    // Ctrl-C (the web's Stop) right after: a stop while the models load leaves at once
    let interrupts = interrupts(&transcripts);
    // the instruction next: a missing one is said before the models are downloaded
    let instruction = match options.no_agent {
        true => String::new(),
        false => iter_core::voice::instruction(&app.db)?,
    };
    let models = iter_core::config::config_dir()?.join("models");
    models::fetch(&models)?;
    eprintln!("loading whisper...");
    let whisper = ears::Whisper::load(
        &models.join(models::WHISPER.file),
        &models.join(models::VAD.file),
    )?;
    // a second model (its own context) drafts the words while the user speaks (task 357)
    let draft = ears::Whisper::load(
        &models.join(models::DRAFT.file),
        &models.join(models::VAD.file),
    )?;

    let mut mouth: Box<dyn mouth::Mouth> = match options.quiet {
        true => Box::new(mouth::Silent::default()),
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
    // set by the loop while iter talks, read by the ears (task 402: no headphones needed)
    let talking = Arc::new(AtomicBool::new(false));
    let parts = listen::Parts {
        transcripts: &transcripts,
        brain,
        mouth: mouth.as_mut(),
        watch: &mut watch,
        out: &mut out,
        on_close: &mut on_close,
        talking: talking.clone(),
    };
    println!("transcripts go to {}", transcripts.display());
    match &options.wav {
        // paced when an agent answers, so it has the time to answer and be interrupted
        Some(file) => listen::run(
            listen::with_inbox(
                ears::from_wav(file, whisper, draft, !options.no_agent, talking)?,
                &transcripts,
            ),
            parts,
        ),
        // a WAV file never calls `loaded`: any Ctrl-C leaves at once
        None => {
            let stop = interrupts.loaded();
            let (_stream, heard) = ears::from_microphone(whisper, draft, stop, talking)?;
            println!("listening (Ctrl-C to stop)");
            listen::run(listen::with_inbox(heard, &transcripts), parts)
        }
    }
}

/// The Ctrl-C handler of `iter listen`, installed right after the pid file is claimed.
pub struct Interrupts {
    loaded: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
}

impl Interrupts {
    /// The models are loaded and the loop starts: from now on a first Ctrl-C sets the returned
    /// flag (the ears stop and the conversation closes politely), a second leaves at once.
    pub fn loaded(&self) -> Arc<AtomicBool> {
        self.loaded.store(true, Ordering::SeqCst);
        self.stop.clone()
    }
}

/// Installs the Ctrl-C handler: until [`Interrupts::loaded`], a Ctrl-C leaves at once (exit 130),
/// removing `transcripts`' pid file when it is this process's, so the next listen can start.
pub fn interrupts(transcripts: &Path) -> Interrupts {
    let loaded = Arc::new(AtomicBool::new(false));
    let stop = Arc::new(AtomicBool::new(false));
    let (is_loaded, flag, dir) = (loaded.clone(), stop.clone(), transcripts.to_path_buf());
    let _ = ctrlc::set_handler(move || {
        // a Ctrl-C while loading, or a second one, does not wait for the conversation to close.
        // `_exit`, not `process::exit`: exit's C++ static destructors free ggml's Metal device
        // while the whisper model on another thread still holds its buffers, and ggml aborts.
        if !is_loaded.load(Ordering::SeqCst) || flag.swap(true, Ordering::SeqCst) {
            listen_state::release(&dir);
            // SAFETY: `_exit` only ends the process; it touches no Rust state.
            unsafe { libc::_exit(130) };
        }
        eprintln!("\nclosing the conversation (Ctrl-C again to leave at once)");
    });
    Interrupts { loaded, stop }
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
/// (`said`, its answer's lines); with none (chit-chat, `--no-agent`) it only prints the command.
/// A refusal is a warning, never a failure of `listen`.
fn ingest_conversation(db: &Db, path: &Path, said: &[String]) {
    println!("conversation closed: {}", path.display());
    let projects: Vec<Project> = db.list::<Project>().unwrap_or_default();
    let names: Vec<String> = projects.iter().map(|p| p.name.clone()).collect();
    let targets = ingest::chosen(said, &names);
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
