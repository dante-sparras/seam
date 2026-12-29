use std::{fs, io, path::Path, sync::Arc};

use aws_lc_rs::{
    digest::{SHA256, digest},
    rand::SystemRandom,
    signature::Ed25519KeyPair,
};
use rustls::{
    crypto::aws_lc_rs::sign::any_eddsa_type,
    pki_types::{CertificateDer, PrivatePkcs8KeyDer},
    sign::CertifiedKey,
};
use seam_core::{ComputerId, replace_file};

const FILE: &str = "identity.key";

pub struct Identity {
    pub id: ComputerId,
    pub key: Arc<CertifiedKey>,
}

impl Identity {
    pub fn load_or_create(folder: &Path) -> io::Result<Self> {
        let file = folder.join(FILE);
        let private = match fs::read(&file) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                let created = created_key()?;
                replace_file(&file, &created)?;
                created
            }
            found => found?,
        };
        Self::from_private(private)
    }

    pub(crate) fn for_once() -> io::Result<Self> {
        Self::from_private(created_key()?)
    }

    fn from_private(private: Vec<u8>) -> io::Result<Self> {
        let key = any_eddsa_type(&PrivatePkcs8KeyDer::from(private)).map_err(io::Error::other)?;
        let public = key
            .public_key()
            .ok_or_else(|| io::Error::other("the key has no public half"))?
            .to_vec();
        Ok(Self {
            id: id_of(&public),
            key: Arc::new(CertifiedKey::new(vec![CertificateDer::from(public)], key)),
        })
    }
}

fn created_key() -> io::Result<Vec<u8>> {
    let created = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new())
        .map_err(|_| io::Error::other("cannot create a key"))?;
    Ok(created.as_ref().to_vec())
}

pub fn id_of(public_key: &[u8]) -> ComputerId {
    let mut id = [0; 32];
    id.copy_from_slice(digest(&SHA256, public_key).as_ref());
    ComputerId::from_bytes(id)
}

pub fn own_id(folder: &Path) -> io::Result<ComputerId> {
    fs::create_dir_all(folder)?;
    Ok(Identity::load_or_create(folder)?.id)
}
