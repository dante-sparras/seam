use serde::{Deserialize, Serialize};

pub(crate) const LONGEST_MESSAGE: u64 = 64 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Request {
    Status,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reply {
    Status(Status),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Status {
    pub version: String,
    pub pid: u32,
}

impl Status {
    pub fn of_this_process(version: &str) -> Self {
        Self {
            version: version.to_owned(),
            pid: std::process::id(),
        }
    }
}
