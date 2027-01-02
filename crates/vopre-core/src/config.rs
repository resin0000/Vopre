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
    /// The settings are the user's: from the file, or from one of an older version.
    has_settings: bool,
    /// The file has no settings yet, as those of older versions. See [`Self::is_taken_over`].
    is_old: bool,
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
        let (in_file, back_up) = match contents {
            Contents::Missing => (None, false),
            Contents::Broken => (None, true),
            Contents::Table(mut table) => {
                let has_bad_dir = table.remove("data_dir").is_some() && data_dir.is_none();
                if table.is_empty() {
                    (None, has_bad_dir)
                } else {
                    let (settings, is_complete) = Settings::from_table(table);
                    (Some(settings), has_bad_dir || !is_complete)
                }
            }
        };
        let is_old = in_file.is_none();
        let settings = in_file.or_else(|| Settings::read_old(data_dir.as_deref()?));
        let config = Self {
            file,
            data_dir,
            back_up,
            has_settings: settings.is_some(),
            is_old,
        };
        (config, settings.unwrap_or_default())
    }

    /// `None` until the user chose one.
    pub fn data_dir(&self) -> Option<&Path> {
        self.data_dir.as_deref()
    }

    /// The data folder or the settings are from files of an older version: save them now, so that
    /// those files don't count any more.
    pub fn is_taken_over(&self) -> bool {
        self.is_old && self.data_dir.is_some()
    }

    /// Use another data folder. With `--data-dir` that is for this run only, and the config file
    /// stays where it is.
    ///
    /// A user without settings gets those an older version left in the folder. Without a language
    /// in them, language and theme stay what they are in `settings`.
    pub fn choose_data_dir(&mut self, dir: PathBuf, settings: &mut Settings) {
        if !self.has_settings
            && let Some(mut old) = Settings::read_old(&dir)
        {
            if old.language.is_none() {
                old.language = settings.language.take();
                (old.theme, old.follow_system) = (settings.theme, settings.follow_system);
            }
            *settings = old;
        }
        self.has_settings = true;
        self.data_dir = Some(dir);
    }

    pub fn save(&mut self, settings: &Settings) -> io::Result<()> {
        // An old file has little to lose: it doesn't replace a copy.
        if self.back_up || (self.is_old && !self.file.backup_path().exists()) {
            self.file.back_up()?;
            self.back_up = false;
        }
        let text = toml::to_string_pretty(settings).map_err(io::Error::other)?;
        self.file.write(self.data_dir.as_deref(), &text)?;
        (self.has_settings, self.is_old) = (true, false);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use vopre_protocol::GameSize;

    use super::*;
    use crate::settings::{ThemeChoice, Tier};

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
                old: dir.path().join("home/.vopre"),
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
        let (mut config, mut settings) = pc.load();
        assert_eq!(config.data_dir(), None);
        assert_eq!(settings, Settings::default());
        assert!(!pc.path("config").exists(), "loading writes nothing");

        config.choose_data_dir(pc.path("data"), &mut settings);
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
        config.choose_data_dir(pc.path("other"), &mut Settings::default());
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
        assert_eq!(settings.job.manual.game, GameSize::Medium);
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
        let (mut config, mut settings) = pc.load();
        assert_eq!((config.data_dir(), &settings), (None, &Settings::default()));
        config.choose_data_dir(pc.path("data"), &mut settings);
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

    /// The settings as 1.0.2 has them.
    const OLD: &str = "language = 'ja'\ntheme = 'dark'\n[job]\nsep = 'quality'\n";

    fn assert_old(settings: &Settings) {
        assert_eq!(settings.language.as_deref(), Some("ja"));
        assert_eq!(settings.theme, ThemeChoice::Dark);
        assert_eq!(settings.job.tier, Tier::Quality);
        assert!(!settings.follow_system && !settings.job.tier_pending);
    }

    #[test]
    fn an_old_file_in_the_home_folder_is_taken_over() {
        let pc = Computer::new();
        pc.write("home/.vopre/vopre.toml", "data_dir = 'data'\n");
        pc.write("home/.vopre/data/settings.toml", OLD);
        let data = pc.path("home").join(".vopre").join("data");
        let (mut config, settings) = pc.load();
        assert_eq!(config.data_dir(), Some(data.as_path()));
        assert_old(&settings);
        assert!(config.is_taken_over());
        config.save(&settings).unwrap();
        assert!(!config.is_taken_over());

        // From now on the old files don't count, and they are as they were.
        assert_eq!(pc.text("home/.vopre/data/settings.toml"), OLD);
        assert_eq!(pc.text("home/.vopre/vopre.toml"), "data_dir = 'data'\n");
        pc.write("home/.vopre/vopre.toml", "data_dir = 'elsewhere'\n");
        pc.write("home/.vopre/data/settings.toml", "theme = 'light'\n");
        let table: toml::Table = pc.text("config/vopre.toml").parse().unwrap();
        assert_eq!(table["data_dir"].as_str(), data.to_str());
        assert!(!table["job"].as_table().unwrap().contains_key("sep"));
        let (config, loaded) = pc.load();
        assert_eq!(config.data_dir(), Some(data.as_path()));
        assert_eq!(loaded, settings);
        assert!(!config.is_taken_over());
    }

    #[test]
    fn an_old_file_next_to_the_program_is_taken_over() {
        let pc = Computer::new();
        pc.write("program/vopre.toml", "data_dir = 'data'\n");
        pc.write("program/data/settings.toml", OLD);
        pc.write("home/.vopre/vopre.toml", "data_dir = 'other'\n");
        let (mut config, settings) = pc.load();
        assert_eq!(config.data_dir(), Some(pc.path("program/data").as_path()));
        assert_old(&settings);
        config.save(&settings).unwrap();
        assert_eq!(pc.text("program/vopre.toml.bak"), "data_dir = 'data'\n");
        assert!(!pc.path("config").exists());

        // 1.0.2 wrote only the folder again: the copy that is there stays.
        pc.write("program/vopre.toml.bak", "theme = 'dark'\n");
        pc.write("program/vopre.toml", "data_dir = 'data'\n");
        let (mut config, settings) = pc.load();
        config.save(&settings).unwrap();
        assert_eq!(pc.text("program/vopre.toml.bak"), "theme = 'dark'\n");
    }

    #[test]
    fn a_file_without_use_next_to_the_program_leads_to_the_old_one() {
        for text in ["", "# nothing\n", "= ="] {
            let pc = Computer::new();
            pc.write("program/vopre.toml", text);
            pc.write("config/vopre.toml", "data_dir = 'users'\n");
            pc.write("home/.vopre/vopre.toml", "data_dir = 'data'\n");
            let (mut config, settings) = pc.load();
            let data = pc.path("home").join(".vopre").join("data");
            assert_eq!(config.data_dir(), Some(data.as_path()), "{text}");
            config.save(&settings).unwrap();
            assert_eq!(pc.load().0.data_dir(), Some(data.as_path()));
        }
    }

    #[test]
    fn choosing_again_does_not_bring_the_old_folder_back() {
        let pc = Computer::new();
        pc.write("home/.vopre/vopre.toml", "data_dir = 'data'\n");
        for place in ["config/vopre.toml", "program/vopre.toml"] {
            pc.write(place, "theme = 'dark'\n");
            assert_eq!(pc.load().0.data_dir(), None, "{place}");
        }
    }

    #[test]
    fn a_first_run_takes_the_settings_of_an_existing_folder() {
        let pc = Computer::new();
        pc.write("data/settings.toml", OLD);
        pc.write("plain/settings.toml", "ui_scale_pct = 120\n");
        let picked = Settings {
            language: Some("ko".into()),
            ..dark()
        };

        let (mut config, _) = pc.load();
        let mut settings = picked.clone();
        config.choose_data_dir(pc.path("data"), &mut settings);
        assert_old(&settings);
        // The settings are the user's now, not the folder's.
        config.choose_data_dir(pc.path("plain"), &mut settings);
        assert_old(&settings);

        let (mut config, _) = pc.load();
        let mut settings = picked.clone();
        config.choose_data_dir(pc.path("plain"), &mut settings);
        assert_eq!(settings.ui_scale_pct, 120);
        assert_eq!(settings.language, picked.language);
        assert_eq!(settings.theme, ThemeChoice::Dark);

        let (mut config, _) = pc.load();
        let mut settings = picked.clone();
        config.choose_data_dir(pc.path("new"), &mut settings);
        assert_eq!(settings, picked);
    }

    #[test]
    fn the_old_home_folder_on_the_command_line_keeps_its_line() {
        let pc = Computer::new();
        pc.write("home/.vopre/vopre.toml", "data_dir = 'D:/data'\n");
        pc.write("home/.vopre/settings.toml", OLD);
        let dir = pc.path("home/.vopre");
        let (mut config, settings) = Config::load_in(&pc.places, Some(&dir));
        assert_eq!(config.data_dir(), Some(dir.as_path()));
        assert_old(&settings);
        config.save(&settings).unwrap();
        config.save(&settings).unwrap();
        let table: toml::Table = pc.text("home/.vopre/vopre.toml").parse().unwrap();
        assert_eq!(table["data_dir"].as_str(), Some("D:/data"));
        assert_old(&Config::load_in(&pc.places, Some(&dir)).1);
    }
}
