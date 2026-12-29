use std::{io, path::Path};

use seam_core::Instance;
use windows_registry::{CURRENT_USER, Key};

const PROGRAMS_AT_SIGN_IN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

pub const AT_SIGN_IN: &str = "--at-sign-in";

pub struct SignIn {
    path: String,
    name: String,
    command: String,
    is_usual: bool,
}

impl SignIn {
    pub fn of(instance: &Instance) -> io::Result<Self> {
        let program = std::env::current_exe()?;
        let options = options_to_keep(std::env::args().skip(1));
        Ok(Self::in_key(
            PROGRAMS_AT_SIGN_IN,
            instance,
            &program,
            &options,
        ))
    }

    fn in_key(path: &str, instance: &Instance, program: &Path, options: &str) -> Self {
        let is_the_persons_own = instance.is_default();
        Self {
            path: path.to_owned(),
            name: if is_the_persons_own {
                "Seam".to_owned()
            } else {
                format!("Seam ({instance})")
            },
            command: format!(
                "\"{}\" {AT_SIGN_IN} --instance {instance}{options}",
                program.display()
            ),
            is_usual: is_the_persons_own,
        }
    }

    fn key(&self) -> io::Result<Key> {
        Ok(CURRENT_USER.create(&self.path)?)
    }

    fn registered(&self) -> Option<String> {
        self.key().ok()?.get_string(&self.name).ok()
    }

    pub fn starts_seam(&self) -> bool {
        self.registered()
            .is_some_and(|command| command == self.command)
    }

    pub fn is_wanted(&self, choice: Option<bool>) -> bool {
        choice.unwrap_or(self.is_usual)
    }

    pub fn follow(&self, choice: Option<bool>) -> io::Result<()> {
        let is_wanted = self.is_wanted(choice);
        if is_wanted && !self.starts_seam() {
            self.key()?.set_string(&self.name, &self.command)?;
        }
        if !is_wanted && self.registered().is_some() {
            self.key()?.remove_value(&self.name)?;
        }
        Ok(())
    }
}

fn options_to_keep(given: impl Iterator<Item = String>) -> String {
    let mut given = given;
    let mut kept = String::new();
    while let Some(option) = given.next() {
        if option == "--instance" {
            given.next();
        } else if option != AT_SIGN_IN && !option.starts_with("--instance=") {
            kept.push_str(&format!(" \"{option}\""));
        }
    }
    kept
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    struct TestKey(String);

    impl TestKey {
        fn new(test: &str) -> Self {
            Self(format!(r"Software\SeamTests-{}-{test}", std::process::id()))
        }

        fn sign_in(&self, instance: &str, program: &str) -> SignIn {
            SignIn::in_key(&self.0, &instance.parse().unwrap(), Path::new(program), "")
        }
    }

    impl Drop for TestKey {
        fn drop(&mut self) {
            let _ = CURRENT_USER.remove_tree(&self.0);
        }
    }

    #[test]
    fn only_the_persons_own_copy_starts_at_sign_in_by_itself() {
        let key = TestKey::new("usual");
        let own = key.sign_in("default", r"C:\Seam\seam-app.exe");
        let copy = key.sign_in("copy", r"C:\Seam\seam-app.exe");

        own.follow(None).unwrap();
        copy.follow(None).unwrap();

        assert!(own.starts_seam());
        assert!(!copy.starts_seam());
        assert_eq!(
            own.registered().unwrap(),
            r#""C:\Seam\seam-app.exe" --at-sign-in --instance default"#
        );
    }

    #[test]
    fn the_options_it_was_started_with_are_used_at_sign_in_too() {
        let given = "--at-sign-in --instance copy --name laptop --listen=127.0.0.1:0 --instance=b";
        let given = given.split(' ').map(str::to_owned);

        assert_eq!(
            options_to_keep(given),
            r#" "--name" "laptop" "--listen=127.0.0.1:0""#
        );
    }

    #[test]
    fn the_person_decides_and_a_moved_program_is_followed() {
        let key = TestKey::new("choice");
        let own = key.sign_in("default", r"C:\Old\seam-app.exe");
        own.follow(None).unwrap();

        let moved = key.sign_in("default", r"C:\New\seam-app.exe");
        assert!(!moved.starts_seam());
        moved.follow(Some(true)).unwrap();
        assert!(moved.starts_seam());

        moved.follow(Some(false)).unwrap();
        moved.follow(Some(false)).unwrap();
        assert!(!moved.starts_seam());
        assert!(moved.registered().is_none());
    }
}
