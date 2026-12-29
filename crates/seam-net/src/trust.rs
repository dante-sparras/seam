use std::{
    fs, io,
    net::SocketAddr,
    path::{Path, PathBuf},
};

use seam_core::{ComputerId, ComputerName, replace_file};
use serde::{Deserialize, Serialize};

const FILE: &str = "paired.json";
const MOST_ADDRESSES: usize = 8;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Trusted {
    pub id: ComputerId,
    pub name: ComputerName,
    pub addresses: Vec<SocketAddr>,
}

pub struct TrustedComputers {
    file: PathBuf,
    computers: Vec<Trusted>,
    is_saved: bool,
}

impl TrustedComputers {
    pub fn load(folder: &Path) -> io::Result<Self> {
        let file = folder.join(FILE);
        let computers = match fs::read(&file) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Vec::new(),
            found => serde_json::from_slice(&found?)?,
        };
        Ok(Self {
            file,
            computers,
            is_saved: true,
        })
    }

    pub fn all(&self) -> &[Trusted] {
        &self.computers
    }

    pub fn contains(&self, id: ComputerId) -> bool {
        self.name_of(id).is_some()
    }

    pub fn name_of(&self, id: ComputerId) -> Option<&ComputerName> {
        let mut computers = self.computers.iter();
        Some(&computers.find(|computer| computer.id == id)?.name)
    }

    pub fn trust(&mut self, computer: Trusted) -> io::Result<()> {
        let mut computers = self.computers.clone();
        computers.retain(|known| known.id != computer.id);
        computers.push(computer);
        self.replace(computers)
    }

    pub fn forget(&mut self, id: ComputerId) -> io::Result<bool> {
        let was_paired = self.contains(id) || !self.is_saved;
        self.computers.retain(|known| known.id != id);
        self.is_saved = false;
        self.replace(self.computers.clone())?;
        Ok(was_paired)
    }

    pub fn reached_at(&mut self, id: ComputerId, address: SocketAddr) -> io::Result<()> {
        let mut computers = self.computers.clone();
        match computers.iter_mut().find(|computer| computer.id == id) {
            Some(computer) if computer.addresses.first() != Some(&address) => {
                computer.addresses.retain(|known| *known != address);
                computer.addresses.insert(0, address);
                computer.addresses.truncate(MOST_ADDRESSES);
            }
            _ => return Ok(()),
        }
        self.replace(computers)
    }

    fn replace(&mut self, computers: Vec<Trusted>) -> io::Result<()> {
        replace_file(&self.file, &serde_json::to_vec_pretty(&computers)?)?;
        self.computers = computers;
        self.is_saved = true;
        Ok(())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn a_computer_that_could_not_be_removed_from_the_file_can_be_removed_again() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join(FILE);
        let id = ComputerId::from_bytes([7; 32]);
        let mut trusted = TrustedComputers::load(folder.path()).unwrap();
        let laptop = Trusted {
            id,
            name: "laptop".parse().unwrap(),
            addresses: Vec::new(),
        };
        trusted.trust(laptop).unwrap();
        let saved = fs::read(&file).unwrap();
        fs::remove_file(&file).unwrap();
        fs::create_dir(&file).unwrap();

        assert!(trusted.forget(id).is_err());
        assert!(!trusted.contains(id));

        fs::remove_dir(&file).unwrap();
        fs::write(&file, saved).unwrap();
        assert!(trusted.forget(id).unwrap());
        assert!(!trusted.forget(id).unwrap());
        let after_a_restart = TrustedComputers::load(folder.path()).unwrap();
        assert!(!after_a_restart.contains(id));
    }
}
