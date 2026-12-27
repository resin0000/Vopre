//! The config file `vopre.toml`: the data folder and the [`Settings`]. Where it is, see
//! [`vopre_env::location`].
//!
//! Loading writes nothing: a second Vopre loads it before it notices the first one.

use std::io;
use std::path::{Path, PathBuf};

use vopre_env::location::{ConfigFile, Contents, Places};

use crate::settings::Settings;

/// The config file of this run and the data folder. The settings are the caller's to keep.
#[derive(Debug, Clone)]
pub struct Config {
    file: ConfigFile,
    data_dir: Option<PathBuf>,
    /// Something in the file couldn't be read. It is copied before it is first written.
    back_up: bool,
}

impl Config {
    /// `data_dir` is the folder of `--data-dir`: it has a config file of its own then, and the
    /// user's is left alone.
    pub fn load(data_dir: Option<&Path>) -> (Self, Settings) {
        Self::load_in(&Places::of_this_system(), data_dir)
    }

    fn load_in(places: &Places, data_dir: Option<&Path>) -> (Self, Settings) {
        let file = ConfigFile::find(places, data_dir);
        let contents = file.read();
        let data_dir = file.data_dir(&contents);
        let (settings, back_up) = match contents {
            Contents::Missing => (Settings::default(), false),
            Contents::Broken => (Settings::default(), true),
            Contents::Table(mut table) => {
                let has_bad_dir = table.remove("data_dir").is_some() && data_dir.is_none();
                if table.is_empty() {
                    (Settings::default(), has_bad_dir)
                } else {
                    let (settings, is_complete) = Settings::from_table(table);
                    (settings, has_bad_dir || !is_complete)
                }
            }
        };
        let config = Self {
            file,
            data_dir,
            back_up,
        };
        (config, settings)
    }

    /// `None` until the user chose one.
    pub fn data_dir(&self) -> Option<&Path> {
        self.data_dir.as_deref()
    }

    /// Use another data folder. With `--data-dir` that is for this run only, and the config file
    /// stays where it is.
    pub fn choose_data_dir(&mut self, dir: PathBuf) {
        self.data_dir = Some(dir);
    }

    pub fn save(&mut self, settings: &Settings) -> io::Result<()> {
        if self.back_up {
            self.file.back_up()?;
            self.back_up = false;
        }
        let text = toml::to_string_pretty(settings).map_err(io::Error::other)?;
        self.file.write(self.data_dir.as_deref(), &text)
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::settings::{GameChoice, ThemeChoice};

    struct Computer {
        dir: tempfile::TempDir,
        places: Places,
    }

    impl Computer {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let places = Places {
                program: Some(dir.path().join("program")),
                user: dir.path().join("config"),
            };
            Self { dir, places }
        }

        fn path(&self, name: &str) -> PathBuf {
            self.dir.path().join(name)
        }

        fn write(&self, name: &str, text: &str) {
            let path = self.path(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }

        fn text(&self, name: &str) -> String {
            fs::read_to_string(self.path(name)).unwrap()
        }

        fn load(&self) -> (Config, Settings) {
            Config::load_in(&self.places, None)
        }
    }

    fn dark() -> Settings {
        Settings {
            theme: ThemeChoice::Dark,
            follow_system: false,
            ..Settings::default()
        }
    }

    #[test]
    fn a_new_user_gets_one_file_in_the_config_folder() {
        let pc = Computer::new();
        let (mut config, settings) = pc.load();
        assert_eq!((config.data_dir(), settings), (None, Settings::default()));
        assert!(!pc.path("config").exists(), "loading writes nothing");

        config.choose_data_dir(pc.path("data"));
        config.save(&dark()).unwrap();
        assert!(!pc.path("program").exists());
        assert!(!pc.path("data").exists());
        assert!(!pc.path("config/vopre.toml.bak").exists());
        let (config, settings) = pc.load();
        assert_eq!(config.data_dir(), Some(pc.path("data").as_path()));
        assert_eq!(settings, dark());
    }

    #[test]
    fn the_file_next_to_the_program_is_the_only_one_used() {
        let pc = Computer::new();
        pc.write("config/vopre.toml", "data_dir = 'users'\n");
        pc.write("program/vopre.toml", "data_dir = 'data'\ntheme = 'dark'\n");
        let (mut config, settings) = pc.load();
        assert_eq!(config.data_dir(), Some(pc.path("program/data").as_path()));
        assert_eq!(settings.theme, ThemeChoice::Dark);
        config.save(&settings).unwrap();
        // Still relative, and the user's file is left alone.
        let table: toml::Table = pc.text("program/vopre.toml").parse().unwrap();
        assert_eq!(table["data_dir"].as_str(), Some("data"));
        assert_eq!(pc.text("config/vopre.toml"), "data_dir = 'users'\n");

        pc.write("program/vopre.toml", "= = not toml");
        assert_eq!(pc.load().0.data_dir(), None);
    }

    #[test]
    fn a_folder_of_the_command_line_has_its_own_file() {
        let pc = Computer::new();
        pc.write("config/vopre.toml", "data_dir = 'users'\n");
        let dir = pc.path("test");
        let (mut config, settings) = Config::load_in(&pc.places, Some(&dir));
        assert_eq!(config.data_dir(), Some(dir.as_path()));
        assert_eq!(settings, Settings::default());
        // Another folder is for this run only.
        config.choose_data_dir(pc.path("other"));
        config.save(&dark()).unwrap();
        assert_eq!(config.data_dir(), Some(pc.path("other").as_path()));
        assert!(!pc.path("other").exists());
        let (config, settings) = Config::load_in(&pc.places, Some(&dir));
        assert_eq!(config.data_dir(), Some(dir.as_path()));
        assert_eq!(settings, dark());
        assert_eq!(pc.text("config/vopre.toml"), "data_dir = 'users'\n");
    }

    #[test]
    fn a_file_with_a_byte_order_mark_is_read() {
        let pc = Computer::new();
        pc.write(
            "config/vopre.toml",
            "\u{feff}data_dir = 'data'\r\ntheme = 'dark'\r\n",
        );
        let (config, settings) = pc.load();
        assert_eq!(config.data_dir(), Some(pc.path("config/data").as_path()));
        assert_eq!(settings.theme, ThemeChoice::Dark);
    }

    #[test]
    fn without_the_line_the_folder_is_chosen_again_and_the_settings_stay() {
        let pc = Computer::new();
        pc.write("config/vopre.toml", "theme = 'dark'\n");
        let (config, settings) = pc.load();
        assert_eq!(config.data_dir(), None);
        assert_eq!(settings.theme, ThemeChoice::Dark);
    }

    #[test]
    fn one_bad_value_costs_only_itself() {
        let pc = Computer::new();
        let text = "data_dir = 'data'\ntheme = 'blue'\nui_scale_pct = 120\n[job]\nbpm = 'fast'\n\
                    keep_video = true\n[job.manual]\nvocals = 'a.ckpt'\ngame = 'huge'\n\
                    [[job.presets]]\nname = 'One'\ngame = 'large'\n\
                    [[job.presets]]\nname = 'Two'\ngame = 'huge'\n[[job.presets]]\nname = 3\n";
        pc.write("config/vopre.toml", text);
        let (mut config, settings) = pc.load();
        assert_eq!(config.data_dir(), Some(pc.path("config/data").as_path()));
        assert_eq!(settings.theme, ThemeChoice::Light);
        assert_eq!(settings.ui_scale_pct, 120);
        assert_eq!(settings.job.bpm, 0.0);
        assert!(settings.job.keep_video);
        assert_eq!(settings.job.manual.vocals.as_deref(), Some("a.ckpt"));
        assert_eq!(settings.job.manual.game, GameChoice::Medium);
        let presets: Vec<_> = settings.job.presets.iter().map(|p| &p.name).collect();
        assert_eq!(presets, ["One"]);
        // Not the values of a new install.
        assert!(!settings.follow_system && !settings.job.tier_pending);

        config.save(&settings).unwrap();
        assert_eq!(pc.text("config/vopre.toml.bak"), text);
        // Only the first time.
        fs::remove_file(pc.path("config/vopre.toml.bak")).unwrap();
        config.save(&settings).unwrap();
        assert!(!pc.path("config/vopre.toml.bak").exists());
        assert_eq!(pc.load().1, settings);
    }

    #[test]
    fn a_file_that_is_broken_as_a_whole_is_kept_as_a_copy() {
        let pc = Computer::new();
        pc.write("config/vopre.toml", "theme = = 'dark'");
        let (mut config, settings) = pc.load();
        assert_eq!((config.data_dir(), &settings), (None, &Settings::default()));
        config.choose_data_dir(pc.path("data"));
        config.save(&settings).unwrap();
        assert_eq!(pc.text("config/vopre.toml.bak"), "theme = = 'dark'");
    }

    #[test]
    fn what_cannot_be_copied_is_not_overwritten() {
        let pc = Computer::new();
        pc.write("config/vopre.toml", "= =");
        fs::create_dir(pc.path("config/vopre.toml.bak")).unwrap();
        let (mut config, settings) = pc.load();
        for _ in 0..2 {
            let err = config.save(&settings).unwrap_err();
            assert!(err.to_string().contains("vopre.toml"), "{err}");
        }
        assert_eq!(pc.text("config/vopre.toml"), "= =");
    }
}
