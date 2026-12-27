//! Where Vopre's config file and its data folder are.
//!
//! One file, `vopre.toml`, has the data folder and the settings (`vopre_core::config`). Here it is
//! found and written; of what it says, only the folder is read:
//!
//! ```toml
//! data_dir = 'D:\Vopre\data'
//! ```
//!
//! [`ConfigFile::find`] takes the first of
//! 1. `vopre.toml` in the folder of `--data-dir`, which then is the data folder too;
//! 2. `vopre.toml` next to the executable (for a macOS `.app`, next to the bundle), if it exists.
//!    Vopre never creates it there;
//! 3. `vopre.toml` in the user's config folder, see [`user_config_dir`].
//!
//! It is read and written in that one place, also when it is broken or can't be written: with
//! another file in its place, changes would seem to be lost at the next start.
//!
//! A relative `data_dir` counts from the folder of the file. Next to the executable, a data folder
//! below it is saved like that, so that both can be moved together.
//!
//! Versions up to 1.0.2 had only `data_dir` in `vopre.toml`, next to the executable or in
//! `~/.vopre`. The latter is still read when there is nothing newer, and never written.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use toml::{Table, Value};

/// Name of the config file.
pub const CONFIG_FILE: &str = "vopre.toml";

const DATA_DIR_KEY: &str = "data_dir";

/// The folders a [`ConfigFile`] is looked for in.
#[derive(Debug, Clone)]
pub struct Places {
    /// The folder of the program.
    pub program: Option<PathBuf>,
    /// The user's config folder of Vopre.
    pub user: PathBuf,
    /// Where versions up to 1.0.2 had the file, if not next to the program.
    pub old: PathBuf,
}

impl Places {
    pub fn of_this_system() -> Self {
        Self {
            program: program_dir(),
            user: user_config_dir(),
            old: default_data_dir(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    /// In the folder of `--data-dir`.
    DataDir,
    BesideProgram,
    User,
}

/// The one config file of this run.
#[derive(Debug, Clone)]
pub struct ConfigFile {
    path: PathBuf,
    place: Place,
    old: PathBuf,
}

/// What a config file has.
#[derive(Debug, Clone, PartialEq)]
pub enum Contents {
    Missing,
    /// It can't be read, or isn't TOML.
    Broken,
    Table(Table),
}

impl ConfigFile {
    /// `data_dir` is the folder of `--data-dir`.
    pub fn find(places: &Places, data_dir: Option<&Path>) -> Self {
        let in_dir = |dir: &Path, place| Self {
            path: dir.join(CONFIG_FILE),
            place,
            old: places.old.join(CONFIG_FILE),
        };
        if let Some(dir) = data_dir {
            let dir = std::path::absolute(dir).unwrap_or_else(|_| dir.to_path_buf());
            return in_dir(&dir, Place::DataDir);
        }
        places
            .program
            .as_deref()
            .map(|dir| in_dir(dir, Place::BesideProgram))
            // Also when it can't be read.
            .filter(|file| fs::symlink_metadata(&file.path).is_ok_and(|meta| !meta.is_dir()))
            .unwrap_or_else(|| in_dir(&places.user, Place::User))
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    fn dir(&self) -> &Path {
        self.path.parent().unwrap_or(Path::new(""))
    }

    pub fn read(&self) -> Contents {
        read(&self.path)
    }

    /// The data folder, if one was chosen. Also from the file of older versions, but not when this
    /// one is fine and only lacks the line: that is how to choose again.
    pub fn data_dir(&self, contents: &Contents) -> Option<PathBuf> {
        match (self.place, contents) {
            (Place::DataDir, _) => Some(self.dir().to_path_buf()),
            // Older versions went on to the next file too when this one was broken.
            (Place::User, Contents::Missing)
            | (Place::BesideProgram, Contents::Missing | Contents::Broken) => self.old_data_dir(),
            (Place::BesideProgram, Contents::Table(table)) if table.is_empty() => {
                self.old_data_dir()
            }
            (_, Contents::Table(table)) => data_dir_in(table, self.dir()),
            (Place::User, Contents::Broken) => None,
        }
    }

    fn old_data_dir(&self) -> Option<PathBuf> {
        match read(&self.old) {
            Contents::Table(table) => data_dir_in(&table, self.old.parent()?),
            _ => None,
        }
    }

    /// Write the file: the data folder, then `settings`, which is TOML too. A file in the folder of
    /// `--data-dir` keeps the `data_dir` it has: it isn't about this folder.
    pub fn write(&self, data_dir: Option<&Path>, settings: &str) -> io::Result<()> {
        let value = match (self.place, data_dir) {
            (Place::DataDir, _) => match self.read() {
                Contents::Table(mut table) => table.remove(DATA_DIR_KEY),
                _ => None,
            },
            (_, None) => None,
            (place, Some(dir)) => {
                let dir = std::path::absolute(dir)?;
                let stored = match dir.strip_prefix(self.dir()) {
                    Ok(below) if place == Place::BesideProgram && below != Path::new("") => below,
                    _ => &dir,
                };
                Some(Value::try_from(stored).map_err(io::Error::other)?)
            }
        };
        let mut text = String::from("# The settings of Vopre.\n");
        if let Some(value) = value {
            text.push_str("# To choose the data folder again, remove the line with data_dir.\n");
            text.push_str(&format!("{DATA_DIR_KEY} = {value}\n"));
        }
        text.push_str(settings);
        write_atomic(self.dir(), &self.path, &text).map_err(|err| self.name_in(&err))
    }

    /// Copy the file to `vopre.toml.bak`, if it is there.
    pub fn back_up(&self) -> io::Result<()> {
        match fs::copy(&self.path, self.backup_path()) {
            Err(err) if err.kind() != io::ErrorKind::NotFound => Err(self.name_in(&err)),
            _ => Ok(()),
        }
    }

    pub fn backup_path(&self) -> PathBuf {
        self.path.with_extension("toml.bak")
    }

    fn name_in(&self, err: &io::Error) -> io::Error {
        io::Error::new(err.kind(), format!("{}: {err}", self.path.display()))
    }
}

fn read(file: &Path) -> Contents {
    let text = match fs::read_to_string(file) {
        Ok(text) => text,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Contents::Missing,
        Err(err) => {
            log::warn!("can't read {}: {err}", file.display());
            return Contents::Broken;
        }
    };
    match text.parse() {
        Ok(table) => Contents::Table(table),
        Err(err) => {
            log::warn!("{} isn't valid: {err}", file.display());
            Contents::Broken
        }
    }
}

/// The `data_dir` of a file in `dir`.
fn data_dir_in(table: &Table, dir: &Path) -> Option<PathBuf> {
    let path = table.get(DATA_DIR_KEY)?.as_str()?;
    (!path.is_empty()).then(|| dir.join(path))
}

/// The folder for Vopre's config: `%APPDATA%\Vopre`, `~/Library/Application Support/Vopre`, or
/// `vopre` in `$XDG_CONFIG_HOME` or `~/.config`.
pub fn user_config_dir() -> PathBuf {
    #[cfg(target_os = "windows")]
    {
        env_folder("APPDATA")
            .unwrap_or_else(|| home_dir().join("AppData").join("Roaming"))
            .join("Vopre")
    }
    #[cfg(target_os = "macos")]
    {
        home_dir().join("Library/Application Support/Vopre")
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        env_folder("XDG_CONFIG_HOME")
            .unwrap_or_else(|| home_dir().join(".config"))
            .join("vopre")
    }
}

#[cfg(not(target_os = "macos"))]
fn env_folder(name: &str) -> Option<PathBuf> {
    let path = PathBuf::from(std::env::var_os(name)?);
    path.is_absolute().then_some(path)
}

/// Name of the pointer file of versions before the one config file.
pub const POINTER_FILE: &str = CONFIG_FILE;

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
fn program_dir() -> Option<PathBuf> {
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
    program_dir()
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
