//! V1 of task 344: whisper small.en q5_1 and the Silero VAD are fetched with `curl` into
//! `<config dir>/models/` on the first run. No test downloads: the names, the URLs, what counts
//! as present, and the `curl` arguments.
//!
//! Task 357, R4: whisper tiny.en q5_1 is the third model (`DRAFT`), the one that drafts the words
//! heard while the user speaks.

use crate::models::{DRAFT, MODELS, VAD, WHISPER, curl_args, missing};
use std::path::PathBuf;

fn scratch(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("iter-voice-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn the_models_are_whisper_small_en_q5_1_the_silero_vad_and_tiny_en_for_drafts() {
    assert_eq!(WHISPER.file, "ggml-small.en-q5_1.bin");
    assert_eq!(DRAFT.file, "ggml-tiny.en-q5_1.bin");
    assert!(
        VAD.file.contains("silero") && VAD.file.ends_with(".bin"),
        "{}",
        VAD.file
    );
    assert_eq!(MODELS.len(), 3);
    assert!(
        MODELS.iter().any(|m| m.file == DRAFT.file),
        "iter listen fetches the draft model"
    );
    for model in MODELS {
        assert!(
            model.url.starts_with("https://huggingface.co/"),
            "{}",
            model.url
        );
        assert!(model.url.ends_with(model.file), "{}", model.url);
    }
}

/// Absent, empty, or only a `.part` left by a download cut short: missing. A whole file: there.
#[test]
fn a_model_is_present_only_as_a_whole_file() {
    let dir = scratch("models-missing");
    let files = |list: Vec<&crate::models::Model>| list.iter().map(|m| m.file).collect::<Vec<_>>();
    assert_eq!(files(missing(&dir)), [WHISPER.file, VAD.file, DRAFT.file]);
    std::fs::write(dir.join(format!("{}.part", WHISPER.file)), b"half").unwrap();
    std::fs::write(dir.join(VAD.file), b"").unwrap();
    std::fs::write(dir.join(DRAFT.file), b"weights").unwrap();
    assert_eq!(files(missing(&dir)), [WHISPER.file, VAD.file]);
    std::fs::write(dir.join(WHISPER.file), b"weights").unwrap();
    std::fs::write(dir.join(VAD.file), b"weights").unwrap();
    assert!(missing(&dir).is_empty());
}

/// `curl` fails on an HTTP error (no error page saved as a model), follows the redirect
/// Hugging Face answers with, and writes to `<file>.part` (renamed once whole).
#[test]
fn curl_downloads_to_a_part_file_and_fails_on_http_errors() {
    let dir = PathBuf::from("/c/iter/models");
    let argv = curl_args(&WHISPER, &dir);
    let flags: String = argv
        .iter()
        .filter(|a| a.starts_with('-') && !a.starts_with("--"))
        .map(|a| a.trim_start_matches('-'))
        .collect();
    assert!(
        flags.contains('f') || argv.iter().any(|a| a == "--fail"),
        "{argv:?}"
    );
    assert!(
        flags.contains('L') || argv.iter().any(|a| a == "--location"),
        "{argv:?}"
    );
    let out = argv
        .iter()
        .position(|a| a == "-o" || a == "--output")
        .map(|i| argv[i + 1].clone())
        .expect("an output file");
    assert_eq!(
        out,
        dir.join("ggml-small.en-q5_1.bin.part")
            .display()
            .to_string()
    );
    assert_eq!(
        argv.last().map(String::as_str),
        Some(WHISPER.url),
        "{argv:?}"
    );
}
