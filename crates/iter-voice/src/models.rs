//! The three model files `iter listen` needs, fetched with `curl` into `<config dir>/models/` on the
//! first run (no HTTP crate here).

use std::path::{Path, PathBuf};

pub struct Model {
    pub file: &'static str,
    pub url: &'static str,
    /// What it is, for the line printed before the download.
    pub about: &'static str,
}

/// whisper small, English only, 5-bit: about 190 MB, under 1 GB resident.
pub const WHISPER: Model = Model {
    file: "ggml-small.en-q5_1.bin",
    url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-small.en-q5_1.bin",
    about: "whisper small.en q5_1 (about 190 MB)",
};

/// Silero's voice activity detector in whisper.cpp's format: about 1 MB.
pub const VAD: Model = Model {
    file: "ggml-silero-v5.1.2.bin",
    url: "https://huggingface.co/ggml-org/whisper-vad/resolve/main/ggml-silero-v5.1.2.bin",
    about: "the Silero VAD (about 1 MB)",
};

/// whisper tiny.en, 5-bit: about 31 MB, several times faster than small; it drafts the words
/// heard while the user speaks (task 357).
pub const DRAFT: Model = Model {
    file: "ggml-tiny.en-q5_1.bin",
    url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-tiny.en-q5_1.bin",
    about: "whisper tiny.en q5_1, for the drafts (about 31 MB)",
};

pub const MODELS: [&Model; 3] = [&WHISPER, &VAD, &DRAFT];

/// The models not yet whole in `dir` (absent, empty, or only a `.part`).
pub fn missing(dir: &Path) -> Vec<&'static Model> {
    MODELS
        .into_iter()
        .filter(|m| std::fs::metadata(dir.join(m.file)).map_or(true, |meta| meta.len() == 0))
        .collect()
}

/// `curl`'s arguments for `model`: fail on an HTTP error, follow the redirect, write to
/// `<file>.part` (renamed once whole), the URL last.
pub fn curl_args(model: &Model, dir: &Path) -> Vec<String> {
    vec![
        "-fL".into(),
        "--progress-bar".into(),
        "-o".into(),
        part(model, dir).display().to_string(),
        model.url.into(),
    ]
}

fn part(model: &Model, dir: &Path) -> PathBuf {
    dir.join(format!("{}.part", model.file))
}

/// Downloads what is missing in `dir`, saying what and where first.
pub fn fetch(dir: &Path) -> crate::Result<()> {
    let missing = missing(dir);
    if missing.is_empty() {
        return Ok(());
    }
    std::fs::create_dir_all(dir)?;
    for model in missing {
        eprintln!("downloading {} to {}", model.about, dir.display());
        let status = std::process::Command::new("curl")
            .args(curl_args(model, dir))
            .status()
            .map_err(|source| iter_core::error::IterError::Spawn {
                tool: "curl",
                source,
            })?;
        if !status.success() {
            return Err(iter_core::error::IterError::CommandFailed(format!(
                "could not download {}: curl {status}",
                model.url
            )));
        }
        std::fs::rename(part(model, dir), dir.join(model.file))?;
    }
    Ok(())
}
