use std::{fmt, str::FromStr};

use thiserror::Error;

const LONGEST_NAME: usize = 32;
pub const USUAL_INSTANCE: &str = "default";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Instance(String);

#[derive(Debug, Error, PartialEq, Eq)]
#[error("an instance name is 1 to {LONGEST_NAME} lowercase letters, digits or hyphens")]
pub struct InvalidInstance;

impl Default for Instance {
    fn default() -> Self {
        Self(USUAL_INSTANCE.to_owned())
    }
}

impl Instance {
    pub fn is_default(&self) -> bool {
        self.0 == USUAL_INSTANCE
    }
}

impl FromStr for Instance {
    type Err = InvalidInstance;

    fn from_str(name: &str) -> Result<Self, Self::Err> {
        let allowed = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
        if name.is_empty() || name.len() > LONGEST_NAME || !name.chars().all(allowed) {
            return Err(InvalidInstance);
        }
        Ok(Self(name.to_owned()))
    }
}

impl fmt::Display for Instance {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_cannot_reach_outside_its_own_folder_or_pipe() {
        for name in ["", "..", r"a\b", "a/b", "a.b", "A", "a b", &"a".repeat(33)] {
            assert_eq!(name.parse::<Instance>(), Err(InvalidInstance), "{name:?}");
        }
        assert_eq!(
            "test-2".parse::<Instance>().map(|name| name.to_string()),
            Ok("test-2".to_owned())
        );
    }
}
