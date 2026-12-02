//! What `iter listen` and the web's voice panel share, with no whisper in it: the transcripts
//! (both sides and the session, read back a page at a time), the brain (one Claude session per
//! conversation), the closing ingest of a conversation, the `voice` instruction, the pid file of a running listen, the inbox a typed
//! turn waits in, and a turn asked when no listen runs.

pub mod ask;
pub mod brain;
pub mod closing_ingest;
pub mod inbox;
pub mod listen_state;
pub mod transcript;

use crate::agent::instruction::{self, Source};
use crate::db::Db;
use crate::error::{AgentError, IterError, Result};
use std::path::Path;
use std::time::Duration;

/// The silence that closes a conversation: `iter listen` starts a new one after it, and a typed
/// turn resumes the last one only within it.
pub const CLOSE_AFTER: Duration = Duration::from_secs(600);

/// The `voice` instruction's prompt: the current project's layers if there is one, else iter's
/// config folder (`<config>/instructions/voice.md`). Like the other instructions it is not
/// compiled in: when it is not installed, the error says where it is expected and where iter's
/// copy is.
pub fn instruction(db: &Db) -> Result<String> {
    let layers = match crate::locate::current_project(db) {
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
            dir = crate::process::shell_word(&dir.display().to_string()),
            from = crate::process::shell_word(&shipped.display().to_string()),
        ),
        Err(_) => format!(
            "iter ships it in its repository as instructions/voice.md: copy it into {}",
            dir.display()
        ),
    };
    format!(
        "the voice agent needs the instruction `voice`, and {} is missing. {install} (or run `iter listen` with --no-agent)",
        expected.display()
    )
}
