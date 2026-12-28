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
}

impl TrustedComputers {
    pub fn load(folder: &Path) -> io::Result<Self> {
        let file = folder.join(FILE);
        let computers = match fs::read(&file) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Vec::new(),
            found => serde_json::from_slice(&found?)?,
        };
        Ok(Self { file, computers })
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

    pub fn forget(&mut self, id: ComputerId) -> io::Result<()> {
        self.computers.retain(|known| known.id != id);
        self.replace(self.computers.clone())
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
        Ok(())
    }
}
