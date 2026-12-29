use std::{collections::BTreeSet, fmt, io, str::FromStr};

use serde::{Deserialize, Serialize};
use thiserror::Error;
use windows_registry::{Key, LOCAL_MACHINE};

use crate::{ComputerId, Instance};

const ALLOWED: u32 = 1;
const CAPTURE: &str = "capture";

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "&str")]
pub enum Permission {
    See,
    Control,
    SecureDesktop,
    Share,
}

pub type Permissions = BTreeSet<Permission>;

#[derive(Debug, Error, PartialEq, Eq)]
#[error("a permission is see, control, secure-desktop or share")]
pub struct UnknownPermission;

impl Permission {
    pub const ALL: [Self; 4] = [Self::See, Self::Control, Self::SecureDesktop, Self::Share];

    pub const fn name(self) -> &'static str {
        match self {
            Self::See => "see",
            Self::Control => "control",
            Self::SecureDesktop => "secure-desktop",
            Self::Share => "share",
        }
    }
}

impl fmt::Display for Permission {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

impl From<Permission> for &str {
    fn from(permission: Permission) -> Self {
        permission.name()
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

impl TryFrom<String> for Permission {
    type Error = UnknownPermission;

    fn try_from(name: String) -> Result<Self, Self::Error> {
        name.parse()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    Allow,
    Deny,
}

enum Root {
    Computer,
    #[cfg(test)]
    Person,
}

impl Root {
    fn key(&self) -> &'static Key {
        match self {
            Self::Computer => LOCAL_MACHINE,
            #[cfg(test)]
            Self::Person => windows_registry::CURRENT_USER,
        }
    }
}

pub struct PermissionStore {
    root: Root,
    path: String,
}

pub struct ChangeablePermissions(Key);

impl PermissionStore {
    pub fn of(instance: &Instance) -> Self {
        Self {
            root: Root::Computer,
            path: format!(r"SOFTWARE\Seam\{instance}\Permissions"),
        }
    }

    pub fn permissions_of(&self, computer: ComputerId) -> Permissions {
        let Ok(key) = self.root.key().open(self.path_of(computer)) else {
            return Permissions::new();
        };
        let is_allowed = |permission: &Permission| {
            key.get_u32(permission.name())
                .is_ok_and(|value| value == ALLOWED)
        };
        Permission::ALL.into_iter().filter(is_allowed).collect()
    }

    pub fn may_capture(&self) -> bool {
        let key = self.root.key().open(&self.path);
        key.is_ok_and(|key| key.get_u32(CAPTURE).is_ok_and(|value| value == ALLOWED))
    }

    pub fn change_capture(&self, change: Change) -> io::Result<()> {
        change_value(&self.root.key().create(&self.path)?, change, CAPTURE)
    }

    pub fn open_to_change(&self, computer: ComputerId) -> io::Result<ChangeablePermissions> {
        Ok(ChangeablePermissions(
            self.root.key().create(self.path_of(computer))?,
        ))
    }

    pub fn remove_all(&self) -> io::Result<()> {
        if self.root.key().open(&self.path).is_ok() {
            self.root.key().remove_tree(&self.path)?;
        }
        Ok(())
    }

    fn path_of(&self, computer: ComputerId) -> String {
        format!(r"{}\{computer}", self.path)
    }
}

impl ChangeablePermissions {
    pub fn change(&self, change: Change, permission: Permission) -> io::Result<()> {
        change_value(&self.0, change, permission.name())
    }
}

fn change_value(key: &Key, change: Change, name: &str) -> io::Result<()> {
    match change {
        Change::Allow => key.set_u32(name, ALLOWED)?,
        Change::Deny if key.get_u32(name).is_ok() => key.remove_value(name)?,
        Change::Deny => {}
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const LAPTOP: ComputerId = ComputerId::from_bytes([1; 32]);
    const TABLET: ComputerId = ComputerId::from_bytes([2; 32]);

    struct Emptied(PermissionStore);

    impl Emptied {
        fn new(test: &str) -> Self {
            Self(PermissionStore {
                root: Root::Person,
                path: format!(r"SOFTWARE\SeamTests-{}-{test}", std::process::id()),
            })
        }

        fn change(&self, computer: ComputerId, change: Change, permission: Permission) {
            let changeable = self.0.open_to_change(computer).unwrap();
            changeable.change(change, permission).unwrap();
        }

        fn names(&self, computer: ComputerId) -> Vec<&'static str> {
            let permissions = self.0.permissions_of(computer);
            permissions.into_iter().map(Permission::name).collect()
        }
    }

    impl Drop for Emptied {
        fn drop(&mut self) {
            let _ = self.0.remove_all();
        }
    }

    #[test]
    fn a_change_touches_only_the_named_computer_and_permission() {
        let store = Emptied::new("one");
        assert!(store.names(LAPTOP).is_empty());

        store.change(LAPTOP, Change::Allow, Permission::See);
        store.change(LAPTOP, Change::Allow, Permission::Control);
        store.change(TABLET, Change::Allow, Permission::See);
        store.change(LAPTOP, Change::Deny, Permission::Control);
        store.change(LAPTOP, Change::Deny, Permission::SecureDesktop);

        assert_eq!(store.names(LAPTOP), ["see"]);
        assert_eq!(store.names(TABLET), ["see"]);
    }

    #[test]
    fn changes_at_the_same_time_are_all_kept() {
        let store = Emptied::new("many");
        for _ in 0..100 {
            store.change(LAPTOP, Change::Allow, Permission::See);
            std::thread::scope(|scope| {
                scope.spawn(|| store.change(LAPTOP, Change::Deny, Permission::See));
                scope.spawn(|| store.change(LAPTOP, Change::Allow, Permission::Control));
            });
            assert_eq!(store.names(LAPTOP), ["control"]);
            store.change(LAPTOP, Change::Deny, Permission::Control);
        }
    }

    #[test]
    fn capturing_is_approved_apart_from_every_computer() {
        let store = Emptied::new("capture");
        store.change(LAPTOP, Change::Allow, Permission::Share);
        assert!(!store.0.may_capture());

        store.0.change_capture(Change::Allow).unwrap();
        assert!(store.0.may_capture());
        assert_eq!(store.names(LAPTOP), ["share"]);

        store.0.change_capture(Change::Deny).unwrap();
        assert!(!store.0.may_capture());
    }

    #[test]
    fn values_that_seam_did_not_write_allow_nothing() {
        let store = Emptied::new("odd");
        let key = store.0.open_to_change(LAPTOP).unwrap();

        key.0.set_u32("see", 2).unwrap();
        key.0.set_string("control", "1").unwrap();
        key.0.set_u32("everything", 1).unwrap();

        assert!(store.names(LAPTOP).is_empty());
    }
}
