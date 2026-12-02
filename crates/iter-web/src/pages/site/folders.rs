//! `POST /folders/pick`: opens the system folder chooser (`pages/site/folder_picker.rs`) for a path field (`ui/field.rs`).

use crate::{
    assets::json,
    pages::site::folder_picker::{Picked, pick},
    prelude::*,
};
use iter_core::config::expand_home;
use std::path::{Component, Path, PathBuf};

#[derive(serde::Deserialize)]
struct PickStart {
    #[serde(default)]
    start: String,
}

/// Opens the chooser at the nearest existing folder of `start`: `{"path"}` chosen, `{}` cancelled, `{"unavailable": true}` no chooser. Same-origin only (`layers/guard.rs`).
#[route(POST "/folders/pick")]
pub(super) async fn pick_folder(cx: &Cx, Form(posted): Form<PickStart>) -> Result<Response> {
    let start = start_folder(&posted.start, &expand_home("~"));
    let body = match pick(&start) {
        Picked::Folder(folder) => serde_json::json!({ "path": folder.to_string_lossy() }),
        Picked::Cancelled => serde_json::json!({}),
        Picked::Unavailable => serde_json::json!({ "unavailable": true }),
    };
    json(cx, body.to_string(), false)
}

/// A typed path cannot climb by `..` segments.
fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            other => out.push(other.as_os_str()),
        }
    }
    out
}

pub(crate) fn start_folder(typed: &str, home: &Path) -> PathBuf {
    let typed = typed.trim();
    if typed.is_empty() {
        return home.to_path_buf();
    }
    let path = normalize(&expand_home(typed));
    if !path.is_absolute() {
        return home.to_path_buf();
    }
    path.ancestors()
        .find(|p| p.is_dir())
        .map_or_else(|| home.to_path_buf(), Path::to_path_buf)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree(name: &str) -> PathBuf {
        let root = iter_core::fixtures::scratch(&format!("folders-{name}"));
        for dir in ["b", "A", ".git", "c/inner"] {
            std::fs::create_dir_all(root.join(dir)).expect("dir");
        }
        std::fs::write(root.join("file.txt"), "x").expect("file");
        root
    }

    #[test]
    fn a_typed_path_becomes_the_nearest_folder() {
        let root = tree("start");
        let home = PathBuf::from("/");
        let typed = root.join("c").join("missing").join("deeper");
        assert_eq!(
            start_folder(&typed.to_string_lossy(), &home),
            root.join("c")
        );
        let climbing = root.join("c").join("..").join("b");
        assert_eq!(
            start_folder(&climbing.to_string_lossy(), &home),
            root.join("b")
        );
        assert_eq!(start_folder("", &home), home);
        assert_eq!(start_folder("relative/path", &home), home);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// R8 of task 181: a trailing slash, a symlink and a name that is not UTF-8 are kept as typed
    /// (a symlink is not resolved, so `..` after it climbs the typed path); a path that does not
    /// exist starts at its nearest folder.
    #[cfg(unix)]
    #[test]
    fn odd_paths_normalize_as_typed() {
        assert_eq!(normalize(Path::new("/a/b/")), PathBuf::from("/a/b"));
        assert_eq!(normalize(Path::new("/a//b/./")), PathBuf::from("/a/b"));
        let root = tree("odd");
        let link = root.join("link");
        std::os::unix::fs::symlink(root.join("c").join("inner"), &link).expect("symlink");
        assert_eq!(
            start_folder(&format!("{}/", link.display()), Path::new("/")),
            link,
            "a symlink to a folder is a folder, kept as typed"
        );
        assert_eq!(
            start_folder(&link.join("..").join("b").to_string_lossy(), Path::new("/")),
            root.join("b"),
            "`..` climbs the typed path, not the link's target"
        );
        assert_eq!(
            start_folder(
                &root.join("nowhere/at/all").to_string_lossy(),
                Path::new("/")
            ),
            root
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    #[test]
    fn a_name_that_is_not_utf8_is_kept() {
        use std::{ffi::OsStr, os::unix::ffi::OsStrExt};
        let odd = OsStr::from_bytes(b"/a/\xff\xfe/./b/");
        let mut wanted = PathBuf::from("/a");
        wanted.push(OsStr::from_bytes(b"\xff\xfe"));
        wanted.push("b");
        assert_eq!(normalize(Path::new(odd)), wanted);
    }

    /// R11 of task 181: a folder that cannot be read, a path that is a file and a symlink loop
    /// each start the chooser at a folder (never a panic): the unreadable folder itself (the
    /// chooser says it cannot list it), the file's folder, and the folder above the loop.
    #[cfg(unix)]
    #[test]
    fn a_locked_folder_a_file_and_a_loop_start_somewhere() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let root = tree("odd-start");
        let home = PathBuf::from("/");
        let locked = root.join("locked");
        std::fs::create_dir_all(locked.join("inside")).expect("dir");
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).expect("chmod");
        let in_locked = start_folder(&locked.join("inside").to_string_lossy(), &home);
        let at_locked = start_folder(&locked.to_string_lossy(), &home);
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).expect("chmod");
        assert_eq!(
            at_locked, locked,
            "a folder that cannot be read is still a folder"
        );
        assert_eq!(in_locked, locked, "a path under it stops at it");

        assert_eq!(
            start_folder(&root.join("file.txt").to_string_lossy(), &home),
            root,
            "a file starts at its folder"
        );

        symlink(root.join("loop-b"), root.join("loop-a")).expect("symlink");
        symlink(root.join("loop-a"), root.join("loop-b")).expect("symlink");
        assert_eq!(
            start_folder(&root.join("loop-a").join("deeper").to_string_lossy(), &home),
            root,
            "a symlink loop is no folder"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn dot_segments_do_not_climb_past_the_root() {
        assert_eq!(
            normalize(Path::new("/a/../../b/./c")),
            PathBuf::from("/b/c")
        );
    }
}
