//! Where the data folder is, and remembering the user's choice.
//!
//! Vopre is portable: nothing goes into the registry or AppData. The chosen folder is written
//! to a small pointer file, `vopre.toml`:
//!
//! ```toml
//! data_dir = 'D:\Vopre\data'
//! ```
//!
//! Lookup order ([`load_saved_data_dir`]):
//! 1. `vopre.toml` next to the executable (for a macOS `.app`, next to the bundle);
//! 2. `~/.vopre/vopre.toml`.
//!
//! [`save_data_dir`] writes the first of those it can write to. A relative `data_dir` is
//! resolved against the folder holding the pointer file, and a data folder inside the
//! executable's folder is saved relative to it, so a portable copy keeps working when its
//! drive letter or mount point changes.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Name of the pointer file.
pub const POINTER_FILE: &str = "vopre.toml";

#[derive(Serialize, Deserialize)]
struct Pointer {
    data_dir: PathBuf,
}

/// The user's home folder (`%USERPROFILE%` on Windows, `$HOME` elsewhere).
fn home_dir() -> PathBuf {
    std::env::home_dir().unwrap_or_else(|| PathBuf::from("."))
}

/// `~/.vopre`: the suggested data folder on first run.
pub fn default_data_dir() -> PathBuf {
    home_dir().join(".vopre")
}

/// The folder that counts as "next to the executable".
fn portable_dir() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?.to_path_buf();
    #[cfg(target_os = "macos")]
    {
        // Writing inside a signed .app would break its signature: use the bundle's folder.
        if let Some(bundle) = dir
            .ancestors()
            .find(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("app")))
        {
            return bundle.parent().map(Path::to_path_buf);
        }
    }
    Some(dir)
}

/// Pointer file locations, in lookup order.
fn candidates() -> Vec<PathBuf> {
    portable_dir()
        .into_iter()
        .chain([default_data_dir()])
        .map(|dir| dir.join(POINTER_FILE))
        .collect()
}

/// The data folder saved by [`save_data_dir`], if any (see the module docs for the order).
pub fn load_saved_data_dir() -> Option<PathBuf> {
    load_from(&candidates())
}

/// Remember `path` as the data folder. Returns the pointer file that was written.
pub fn save_data_dir(path: &Path) -> io::Result<PathBuf> {
    save_to(&candidates(), path)
}

fn read_pointer(file: &Path) -> Option<PathBuf> {
    let text = fs::read_to_string(file).ok()?;
    let pointer: Pointer = toml::from_str(&text).ok()?;
    if pointer.data_dir.as_os_str().is_empty() {
        return None;
    }
    Some(match pointer.data_dir.is_absolute() {
        true => pointer.data_dir,
        false => file.parent()?.join(pointer.data_dir),
    })
}

fn load_from(files: &[PathBuf]) -> Option<PathBuf> {
    files.iter().find_map(|f| read_pointer(f))
}

fn save_to(files: &[PathBuf], path: &Path) -> io::Result<PathBuf> {
    let path = std::path::absolute(path)?;
    let mut last_err = io::Error::new(io::ErrorKind::NotFound, "nowhere to save vopre.toml");
    for file in files {
        let Some(dir) = file.parent() else { continue };
        let stored = match path.strip_prefix(dir) {
            Ok(rel) if !rel.as_os_str().is_empty() => rel.to_path_buf(),
            _ => path.clone(),
        };
        let text = toml::to_string(&Pointer { data_dir: stored }).map_err(io::Error::other)?;
        let text = format!("# The Vopre data folder. Delete this file to choose again.\n{text}");
        match write_atomic(dir, file, &text) {
            Ok(()) => return Ok(file.clone()),
            Err(err) => last_err = err,
        }
    }
    Err(last_err)
}

fn write_atomic(dir: &Path, file: &Path, text: &str) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    let tmp = dir.join(format!(".{POINTER_FILE}.tmp"));
    fs::write(&tmp, text)?;
    fs::rename(&tmp, file).inspect_err(|_| {
        let _ = fs::remove_file(&tmp);
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_is_dot_vopre_in_home() {
        let dir = default_data_dir();
        assert_eq!(dir.file_name().unwrap(), ".vopre");
        assert!(dir.is_absolute());
    }

    #[test]
    fn saves_to_first_writable_and_loads_in_order() {
        let tmp = tempfile::tempdir().unwrap();
        let exe_dir = tmp.path().join("app");
        let home = tmp.path().join("home").join(".vopre");
        // A file where a folder should be makes the first location unwritable.
        fs::write(&exe_dir, b"not a folder").unwrap();
        let files = [exe_dir.join(POINTER_FILE), home.join(POINTER_FILE)];

        assert_eq!(load_from(&files), None);
        let data = tmp.path().join("my data");
        let written = save_to(&files, &data).unwrap();
        assert_eq!(written, files[1]);
        assert_eq!(load_from(&files), Some(data.clone()));

        // Once the portable location works, it wins.
        fs::remove_file(&exe_dir).unwrap();
        let portable = exe_dir.join("data");
        assert_eq!(save_to(&files, &portable).unwrap(), files[0]);
        assert_eq!(load_from(&files), Some(portable));
        // ...and was stored relative to the executable's folder.
        let text = fs::read_to_string(&files[0]).unwrap();
        assert!(
            text.contains("data_dir = \"data\"") || text.contains("data_dir = 'data'"),
            "{text}"
        );
    }

    #[test]
    fn ignores_broken_pointer_files() {
        let tmp = tempfile::tempdir().unwrap();
        let a = tmp.path().join("a.toml");
        let b = tmp.path().join("b.toml");
        fs::write(&a, "this is not toml = = =").unwrap();
        fs::write(&b, "data_dir = 'elsewhere'\n").unwrap();
        assert_eq!(load_from(&[a, b]), Some(tmp.path().join("elsewhere")));
    }
}
