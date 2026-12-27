use std::{fs, io, path::PathBuf, time::Duration};

use seam_core::USUAL_IDLE_TIME;
use serde::Deserialize;

const FILE: &str = "config.toml";
const LONGEST_IDLE_SECONDS: u64 = 3600;

#[derive(Clone)]
pub struct ConfigFile(PathBuf);

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Config {
    #[serde(default)]
    agents: Agents,
    #[serde(default, rename = "layout")]
    _layout_for_crossing: toml::Table,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Agents {
    idle_seconds: Option<u64>,
}

impl ConfigFile {
    pub fn in_folder(folder: &std::path::Path) -> Self {
        Self(folder.join(FILE))
    }

    pub fn idle_time(&self) -> Result<Duration, String> {
        let wrong = |problem: String| format!("{} is wrong: {problem}", self.0.display());
        let config: Config = match fs::read_to_string(&self.0) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Config::default(),
            Err(error) => return Err(wrong(error.to_string())),
            Ok(text) => toml::from_str(&text).map_err(|error| wrong(error.message().to_owned()))?,
        };
        match config.agents.idle_seconds {
            None => Ok(USUAL_IDLE_TIME),
            Some(seconds @ 1..=LONGEST_IDLE_SECONDS) => Ok(Duration::from_secs(seconds)),
            Some(seconds) => Err(wrong(format!(
                "idle_seconds is {seconds}, not 1 to {LONGEST_IDLE_SECONDS}"
            ))),
        }
    }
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
        ] {
            let problem = idle_time(text).unwrap_err();
            assert!(problem.contains("config.toml is wrong"), "{problem}");
        }
    }
}
