use std::{
    fs, io,
    net::SocketAddr,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use crate::computer::{ComputerId, ComputerName};

const FILE: &str = "paired.json";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Trusted {
    pub id: ComputerId,
    pub name: ComputerName,
    pub address: SocketAddr,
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
        self.computers.iter().any(|computer| computer.id == id)
    }

    pub fn trust(&mut self, computer: Trusted) -> io::Result<()> {
        let mut computers = self.computers.clone();
        computers.retain(|known| known.id != computer.id);
        computers.push(computer);
        self.replace(computers)
    }

    pub fn moved(&mut self, id: ComputerId, address: SocketAddr) -> io::Result<()> {
        let mut computers = self.computers.clone();
        match computers.iter_mut().find(|computer| computer.id == id) {
            Some(computer) if computer.address != address => computer.address = address,
            _ => return Ok(()),
        }
        self.replace(computers)
    }

    fn replace(&mut self, computers: Vec<Trusted>) -> io::Result<()> {
        let new = self.file.with_extension("new");
        fs::write(&new, serde_json::to_vec_pretty(&computers)?)?;
        fs::rename(&new, &self.file)?;
        self.computers = computers;
        Ok(())
    }
}
