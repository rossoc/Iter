//! The turns typed on the web while `iter listen` runs: each waits as a file in
//! `<transcripts>/inbox/` until the loop takes it. A file is written under a dotted name and
//! renamed, so the loop never reads one half written.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

/// The folder the typed turns wait in.
pub fn dir(transcripts: &Path) -> PathBuf {
    transcripts.join("inbox")
}

/// Leaves `text` in the inbox; its file name sorts after every earlier one's.
pub fn put(transcripts: &Path, text: &str) -> std::io::Result<PathBuf> {
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let dir = dir(transcripts);
    std::fs::create_dir_all(&dir)?;
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or_default();
    let name = format!(
        "{nanos:024}-{}-{:06}.txt",
        std::process::id(),
        COUNT.fetch_add(1, Ordering::Relaxed)
    );
    let partial = dir.join(format!(".{name}"));
    std::fs::write(&partial, text)?;
    let path = dir.join(name);
    std::fs::rename(&partial, &path)?;
    Ok(path)
}

/// The texts waiting, oldest first, each removed as it is taken; dotted files are left alone.
pub fn take(transcripts: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(dir(transcripts)) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .flatten()
        .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
        .map(|e| e.path())
        .filter(|p| p.is_file())
        .collect();
    files.sort();
    files
        .into_iter()
        .filter_map(|path| {
            let text = std::fs::read_to_string(&path).ok()?;
            std::fs::remove_file(&path).ok()?;
            Some(text)
        })
        .collect()
}
