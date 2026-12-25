use std::{
    collections::{BTreeMap, BTreeSet},
    fmt, fs, io,
    path::PathBuf,
    str::FromStr,
};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::{ComputerId, Instance, folder_only_administrators_can_change, replace_file};

const FILE: &str = "permissions.json";

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Permission {
    See,
    Control,
    SecureDesktop,
}

pub type Permissions = BTreeSet<Permission>;

#[derive(Debug, Error, PartialEq, Eq)]
#[error("a permission is see, control or secure-desktop")]
pub struct UnknownPermission;

impl Permission {
    const ALL: [Self; 3] = [Self::See, Self::Control, Self::SecureDesktop];

    pub const fn name(self) -> &'static str {
        match self {
            Self::See => "see",
            Self::Control => "control",
            Self::SecureDesktop => "secure-desktop",
        }
    }
}

impl fmt::Display for Permission {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

impl FromStr for Permission {
    type Err = UnknownPermission;

    fn from_str(name: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|permission| permission.name() == name)
            .ok_or(UnknownPermission)
    }
}

#[derive(Clone, Debug)]
pub struct PermissionFile(PathBuf);

impl PermissionFile {
    pub fn of(instance: &Instance) -> io::Result<Self> {
        folder_only_administrators_can_change(instance).map(Self::in_folder)
    }

    pub fn in_folder(folder: PathBuf) -> Self {
        Self(folder.join(FILE))
    }

    pub fn granted_to(&self, computer: ComputerId) -> io::Result<Permissions> {
        Ok(self.read()?.remove(&computer).unwrap_or_default())
    }

    pub fn allows(&self, computer: ComputerId, permission: Permission) -> bool {
        self.granted_to(computer)
            .is_ok_and(|granted| granted.contains(&permission))
    }

    pub fn change(
        &self,
        computer: ComputerId,
        allow: &[Permission],
        deny: &[Permission],
    ) -> io::Result<()> {
        let mut computers = self.read()?;
        let granted = computers.entry(computer).or_default();
        granted.extend(allow);
        granted.retain(|permission| !deny.contains(permission));
        computers.retain(|_, granted| !granted.is_empty());
        if let Some(folder) = self.0.parent() {
            fs::create_dir_all(folder)?;
        }
        replace_file(&self.0, &serde_json::to_vec_pretty(&computers)?)
    }

    fn read(&self) -> io::Result<BTreeMap<ComputerId, Permissions>> {
        match fs::read(&self.0) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(BTreeMap::new()),
            found => Ok(serde_json::from_slice(&found?)?),
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const LAPTOP: ComputerId = ComputerId::from_bytes([1; 32]);
    const TABLET: ComputerId = ComputerId::from_bytes([2; 32]);

    fn empty() -> (tempfile::TempDir, PermissionFile) {
        let folder = tempfile::tempdir().unwrap();
        let file = PermissionFile::in_folder(folder.path().join("seam"));
        (folder, file)
    }

    fn granted(file: &PermissionFile, computer: ComputerId) -> Vec<&'static str> {
        let granted = file.granted_to(computer).unwrap();
        granted.into_iter().map(Permission::name).collect()
    }

    #[test]
    fn everything_is_off_until_it_is_allowed() {
        let (_folder, file) = empty();

        assert!(
            Permission::ALL
                .iter()
                .all(|each| !file.allows(LAPTOP, *each))
        );
    }

    #[test]
    fn a_change_touches_only_the_named_computer_and_permission() {
        let (_folder, file) = empty();

        file.change(LAPTOP, &[Permission::See, Permission::Control], &[])
            .unwrap();
        file.change(TABLET, &[Permission::See], &[]).unwrap();
        file.change(LAPTOP, &[], &[Permission::Control]).unwrap();

        assert_eq!(granted(&file, LAPTOP), ["see"]);
        assert_eq!(granted(&file, TABLET), ["see"]);
    }

    #[test]
    fn a_damaged_file_allows_nothing() {
        let (_folder, file) = empty();
        file.change(LAPTOP, &[Permission::See], &[]).unwrap();

        fs::write(&file.0, "{ damaged").unwrap();

        assert!(!file.allows(LAPTOP, Permission::See));
        assert!(file.granted_to(LAPTOP).is_err());
    }
}
