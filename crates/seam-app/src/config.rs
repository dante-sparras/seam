use std::{
    fs, io,
    path::PathBuf,
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};

use seam_core::{InvalidKeys, Key, KeyCombination, USUAL_IDLE_TIME, replace_file};
use seam_ipc::ConfigChange;
use serde::Deserialize;
use toml_edit::{DocumentMut, Item, TomlError, value};

const FILE: &str = "config.toml";
const LONGEST_IDLE_SECONDS: u64 = 3600;
pub const USUAL_STOP_HOTKEY: &str = "ctrl+alt+shift+escape";

#[derive(Clone)]
pub struct ConfigFile(PathBuf, Arc<Mutex<()>>);

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Config {
    #[serde(default)]
    app: App,
    #[serde(default)]
    agents: Agents,
    #[serde(default, rename = "layout")]
    _layout_for_crossing: toml::Table,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct App {
    start_at_sign_in: Option<bool>,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Agents {
    idle_seconds: Option<u64>,
    stop_hotkey: Option<String>,
}

pub struct Choices {
    pub idle_time: Duration,
    pub stop_hotkey: KeyCombination,
    pub start_at_sign_in: Option<bool>,
}

impl ConfigFile {
    pub fn in_folder(folder: &std::path::Path) -> Self {
        Self(folder.join(FILE), Arc::default())
    }

    pub fn read(&self) -> Result<Choices, String> {
        let wrong = |problem: String| format!("{} is wrong: {problem}", self.0.display());
        match fs::read_to_string(&self.0) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => choices_in(""),
            Err(error) => Err(error.to_string()),
            Ok(text) => choices_in(&text),
        }
        .map_err(wrong)
    }

    pub fn change(&self, change: &ConfigChange) -> Result<(), String> {
        let _one_change_at_a_time = self.1.lock().unwrap_or_else(PoisonError::into_inner);
        let cannot = |problem: String| format!("cannot change {}: {problem}", self.0.display());
        let text = match fs::read_to_string(&self.0) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
            read => read.map_err(|error| cannot(error.to_string()))?,
        };
        let mut document: DocumentMut = text
            .parse()
            .map_err(|error: TomlError| cannot(error.message().to_owned()))?;
        let (table, name, wanted) = match change {
            ConfigChange::StopHotkey(keys) => ("agents", "stop_hotkey", value(keys.to_string())),
            ConfigChange::IdleSeconds(seconds) => (
                "agents",
                "idle_seconds",
                value(i64::try_from(*seconds).unwrap_or(i64::MAX)),
            ),
            ConfigChange::StartAtSignIn(is_wanted) => {
                ("app", "start_at_sign_in", value(*is_wanted))
            }
        };
        let table = document.entry(table).or_insert_with(toml_edit::table);
        let table = table
            .as_table_like_mut()
            .ok_or_else(|| cannot("it is not written as Seam expects".to_owned()))?;
        match table.get_mut(name).and_then(Item::as_value_mut) {
            Some(before) => {
                let around = before.decor().clone();
                if let Ok(mut after) = wanted.into_value() {
                    *after.decor_mut() = around;
                    *before = after;
                }
            }
            None => {
                table.insert(name, wanted);
            }
        }
        let text = document.to_string();
        choices_in(&text).map_err(cannot)?;
        replace_file(&self.0, text.as_bytes()).map_err(|error| cannot(error.to_string()))
    }

    pub fn idle_time(&self) -> Result<Duration, String> {
        self.read().map(|choices| choices.idle_time)
    }
}

fn choices_in(text: &str) -> Result<Choices, String> {
    let config: Config = toml::from_str(text).map_err(|error| error.message().to_owned())?;
    let idle_time = match config.agents.idle_seconds {
        None => USUAL_IDLE_TIME,
        Some(seconds @ 1..=LONGEST_IDLE_SECONDS) => Duration::from_secs(seconds),
        Some(seconds) => {
            return Err(format!(
                "idle_seconds is {seconds}, not 1 to {LONGEST_IDLE_SECONDS}"
            ));
        }
    };
    let written = config.agents.stop_hotkey;
    let stop_hotkey: KeyCombination = written
        .as_deref()
        .unwrap_or(USUAL_STOP_HOTKEY)
        .parse()
        .map_err(|error: InvalidKeys| format!("stop_hotkey: {error}"))?;
    let is_hard_to_press_by_accident = stop_hotkey.modifiers.len() >= 2;
    if !is_hard_to_press_by_accident {
        return Err("stop_hotkey needs at least two of ctrl, alt, shift and win".to_owned());
    }
    let is_on_every_keyboard = match stop_hotkey.key {
        Key::Character(character) => character.is_ascii_alphabetic(),
        Key::Win => false,
        _ => true,
    };
    if !is_on_every_keyboard {
        return Err(
            "stop_hotkey needs a letter or a named key, such as escape or f9, after ctrl, alt, shift or win"
                .to_owned(),
        );
    }
    Ok(Choices {
        idle_time,
        stop_hotkey,
        start_at_sign_in: config.app.start_at_sign_in,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn idle_time(text: &str) -> Result<Duration, String> {
        let folder = tempfile::tempdir().unwrap();
        fs::write(folder.path().join(FILE), text).unwrap();
        ConfigFile::in_folder(folder.path()).idle_time()
    }

    #[test]
    fn the_idle_time_is_three_seconds_until_the_person_changes_it() {
        let folder = tempfile::tempdir().unwrap();
        let missing = ConfigFile::in_folder(folder.path());

        assert_eq!(missing.idle_time(), Ok(Duration::from_secs(3)));
        assert_eq!(idle_time(""), Ok(Duration::from_secs(3)));
        assert_eq!(
            idle_time("[layout.desktop]\nright = \"laptop\"\n\n[agents]\nidle_seconds = 20"),
            Ok(Duration::from_secs(20))
        );
    }

    #[test]
    fn a_mistake_is_told_instead_of_guessed_around() {
        for text in [
            "[agents]\nidle_seconds = 0",
            "[agents]\nidle_secs = 5",
            "[agents\n",
            "[agents]\nstop_hotkey = \"escape\"",
            "[agents]\nstop_hotkey = \"ctrl+alt+nothing\"",
            "[agents]\nstop_hotkey = \"ctrl+alt+/\"",
            "[agents]\nstop_hotkey = \"ctrl+alt+7\"",
        ] {
            let problem = idle_time(text).unwrap_err();
            assert!(problem.contains("config.toml is wrong"), "{problem}");
        }
    }

    #[test]
    fn a_change_keeps_the_comments_and_everything_else() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join(FILE);
        fs::write(&file, "# mine\n[agents]\nidle_seconds = 5 # short\n").unwrap();
        let config = ConfigFile::in_folder(folder.path());

        config.change(&ConfigChange::IdleSeconds(9)).unwrap();
        config.change(&ConfigChange::StartAtSignIn(false)).unwrap();
        config
            .change(&ConfigChange::StopHotkey("ctrl+alt+f9".parse().unwrap()))
            .unwrap();

        assert_eq!(
            fs::read_to_string(&file).unwrap(),
            "# mine\n[agents]\nidle_seconds = 9 # short\nstop_hotkey = \"ctrl+alt+f9\"\n\n[app]\nstart_at_sign_in = false\n"
        );
    }

    #[test]
    fn a_change_that_would_be_wrong_leaves_the_file_alone() {
        let folder = tempfile::tempdir().unwrap();
        let config = ConfigFile::in_folder(folder.path());

        for wrong in [
            ConfigChange::IdleSeconds(0),
            ConfigChange::StopHotkey("escape".parse().unwrap()),
        ] {
            assert!(config.change(&wrong).is_err());
        }
        assert!(!folder.path().join(FILE).exists());
    }
}
