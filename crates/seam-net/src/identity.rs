use std::{fs, io, path::Path, sync::Arc};

use aws_lc_rs::{rand::SystemRandom, signature::Ed25519KeyPair};
use rustls::{
    crypto::aws_lc_rs::sign::any_eddsa_type,
    pki_types::{CertificateDer, PrivatePkcs8KeyDer},
    sign::CertifiedKey,
};

use crate::{computer::ComputerId, durable};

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
                let created = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new())
                    .map_err(|_| io::Error::other("cannot create a key"))?;
                durable::replace(&file, created.as_ref())?;
                created.as_ref().to_vec()
            }
            found => found?,
        };
        let key = any_eddsa_type(&PrivatePkcs8KeyDer::from(private)).map_err(io::Error::other)?;
        let public = key
            .public_key()
            .ok_or_else(|| io::Error::other("the key has no public half"))?
            .to_vec();
        Ok(Self {
            id: ComputerId::of_public_key(&public),
            key: Arc::new(CertifiedKey::new(vec![CertificateDer::from(public)], key)),
        })
    }
}
