//! What is in the folder the user picks for Vopre's data.

use std::io;
use std::path::{Path, PathBuf};

/// Sub-folders a Vopre data folder has; one of them is enough to recognise one.
const MARKERS: [&str; 5] = ["envs", "tools", "models", "songs", "settings.toml"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FolderCheck {
    /// Doesn't exist yet or is empty: it will be created.
    New,
    /// Already a Vopre data folder: it will be reused.
    Existing,
    /// Has other files: allowed, but say so.
    NotEmpty,
    Blank,
    NotAbsolute,
    IsFile,
}

impl FolderCheck {
    pub fn is_error(self) -> bool {
        matches!(self, Self::Blank | Self::NotAbsolute | Self::IsFile)
    }
}

pub fn check_folder(text: &str) -> FolderCheck {
    let text = text.trim();
    if text.is_empty() {
        return FolderCheck::Blank;
    }
    let path = Path::new(text);
    if !path.is_absolute() {
        return FolderCheck::NotAbsolute;
    }
    if path.is_file() {
        return FolderCheck::IsFile;
    }
    if MARKERS.iter().any(|marker| path.join(marker).exists()) {
        return FolderCheck::Existing;
    }
    let has_entries = std::fs::read_dir(path).is_ok_and(|mut entries| entries.next().is_some());
    if has_entries {
        FolderCheck::NotEmpty
    } else {
        FolderCheck::New
    }
}

/// When the user picks a folder that already holds other things, put Vopre in a sub-folder.
pub fn suggest_for_pick(picked: PathBuf) -> PathBuf {
    match check_folder(&picked.to_string_lossy()) {
        FolderCheck::NotEmpty => picked.join("Vopre"),
        _ => picked,
    }
}

/// Create the folder and prove we can write there.
pub fn prepare_folder(path: &Path) -> io::Result<()> {
    std::fs::create_dir_all(path)?;
    let probe = path.join(".vopre-write-test");
    std::fs::write(&probe, b"ok")?;
    std::fs::remove_file(probe)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folder_checks() {
        assert_eq!(check_folder("  "), FolderCheck::Blank);
        assert_eq!(check_folder("relative\\path"), FolderCheck::NotAbsolute);

        let root = std::env::temp_dir().join(format!("vopre-nsh-first-run-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let text = |p: &Path| p.display().to_string();

        assert_eq!(check_folder(&text(&root)), FolderCheck::New);
        prepare_folder(&root).unwrap();
        assert_eq!(check_folder(&text(&root)), FolderCheck::New);

        std::fs::write(root.join("notes.txt"), "x").unwrap();
        assert_eq!(check_folder(&text(&root)), FolderCheck::NotEmpty);
        assert_eq!(
            check_folder(&text(&root.join("notes.txt"))),
            FolderCheck::IsFile
        );
        assert!(prepare_folder(&root.join("notes.txt").join("sub")).is_err());
        assert_eq!(suggest_for_pick(root.clone()), root.join("Vopre"));

        std::fs::create_dir_all(root.join("models")).unwrap();
        assert_eq!(check_folder(&text(&root)), FolderCheck::Existing);
        assert_eq!(suggest_for_pick(root.clone()), root);

        let _ = std::fs::remove_dir_all(root);
    }
}
