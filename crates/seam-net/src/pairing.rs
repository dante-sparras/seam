use std::{fmt, io};

use aws_lc_rs::{
    digest::{Context, SHA256},
    rand::{SecureRandom, SystemRandom},
};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncRead, AsyncWrite};

use crate::{
    computer::ComputerName,
    frame::{receive, send},
};

const CODES: u64 = 1_000_000;

pub type ChannelBinding = [u8; 32];
type Nonce = [u8; 32];
type Digest = [u8; 32];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PairingCode(u32);

impl fmt::Display for PairingCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:03} {:03}", self.0 / 1000, self.0 % 1000)
    }
}

#[derive(Debug)]
pub struct Meeting {
    pub other: ComputerName,
    pub code: PairingCode,
}

#[derive(Serialize, Deserialize)]
pub struct Proposal {
    name: ComputerName,
    commitment: Digest,
}

#[derive(Serialize, Deserialize)]
struct Response {
    name: ComputerName,
    nonce: Nonce,
}

#[derive(Serialize, Deserialize)]
struct Reveal {
    nonce: Nonce,
}

pub async fn propose(
    stream: &mut (impl AsyncRead + AsyncWrite + Unpin),
    binding: &ChannelBinding,
    name: &ComputerName,
) -> io::Result<Meeting> {
    let nonce = random()?;
    let proposal = Proposal {
        name: name.clone(),
        commitment: commit(binding, &nonce),
    };
    send(stream, &proposal).await?;
    let response: Response = receive(stream).await?;
    send(stream, &Reveal { nonce }).await?;
    Ok(Meeting {
        code: code(binding, [name, &response.name], [&nonce, &response.nonce]),
        other: response.name,
    })
}

pub async fn respond(
    stream: &mut (impl AsyncRead + AsyncWrite + Unpin),
    binding: &ChannelBinding,
    name: &ComputerName,
    proposal: Proposal,
) -> io::Result<Meeting> {
    let nonce = random()?;
    let response = Response {
        name: name.clone(),
        nonce,
    };
    send(stream, &response).await?;
    let reveal: Reveal = receive(stream).await?;
    if commit(binding, &reveal.nonce) != proposal.commitment {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "the other computer changed its number after seeing ours",
        ));
    }
    Ok(Meeting {
        code: code(binding, [&proposal.name, name], [&reveal.nonce, &nonce]),
        other: proposal.name,
    })
}

fn random() -> io::Result<Nonce> {
    let mut nonce = Nonce::default();
    SystemRandom::new()
        .fill(&mut nonce)
        .map_err(|_| io::Error::other("no random numbers are available"))?;
    Ok(nonce)
}

fn commit(binding: &ChannelBinding, nonce: &Nonce) -> Digest {
    hash("seam pairing commitment 1", &[binding, nonce])
}

fn code(binding: &ChannelBinding, names: [&ComputerName; 2], nonces: [&Nonce; 2]) -> PairingCode {
    let digest = hash(
        "seam pairing code 1",
        &[
            binding,
            names[0].as_str().as_bytes(),
            names[1].as_str().as_bytes(),
            nonces[0],
            nonces[1],
        ],
    );
    let number = digest
        .iter()
        .fold(0, |rest, byte| (rest * 256 + u64::from(*byte)) % CODES);
    PairingCode(number as u32)
}

fn hash(purpose: &str, parts: &[&[u8]]) -> Digest {
    let mut context = Context::new(&SHA256);
    for part in [purpose.as_bytes()].iter().chain(parts) {
        context.update(&(part.len() as u64).to_be_bytes());
        context.update(part);
    }
    let mut digest = Digest::default();
    digest.copy_from_slice(context.finish().as_ref());
    digest
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const BINDING: ChannelBinding = [7; 32];

    fn name(text: &str) -> ComputerName {
        text.parse().unwrap()
    }

    async fn meet(near: ChannelBinding, far: ChannelBinding) -> (PairingCode, io::Result<Meeting>) {
        let (mut left, mut right) = tokio::io::duplex(4096);
        let (desktop, laptop) = (name("desktop"), name("laptop"));
        let (proposed, responded) = tokio::join!(propose(&mut left, &near, &desktop), async {
            let proposal = receive(&mut right).await?;
            respond(&mut right, &far, &laptop, proposal).await
        });
        (proposed.unwrap().code, responded)
    }

    #[tokio::test]
    async fn both_sides_of_one_connection_see_the_same_code() {
        let (code, other) = meet(BINDING, BINDING).await;

        let other = other.unwrap();
        assert_eq!(code, other.code);
        assert_eq!(other.other, name("desktop"));
    }

    #[tokio::test]
    async fn messages_passed_on_from_another_connection_are_refused() {
        let (_, other) = meet(BINDING, [8; 32]).await;

        assert_eq!(other.unwrap_err().kind(), io::ErrorKind::InvalidData);
    }

    #[tokio::test]
    async fn a_number_chosen_after_seeing_ours_is_refused() {
        let (mut cheat, mut honest) = tokio::io::duplex(4096);
        let laptop = name("laptop");
        let cheating = async {
            let proposal = Proposal {
                name: name("desktop"),
                commitment: commit(&BINDING, &[1; 32]),
            };
            send(&mut cheat, &proposal).await.unwrap();
            let _: Response = receive(&mut cheat).await.unwrap();
            send(&mut cheat, &Reveal { nonce: [2; 32] }).await.unwrap();
        };
        let (_, result) = tokio::join!(cheating, async {
            let proposal = receive(&mut honest).await?;
            respond(&mut honest, &BINDING, &laptop, proposal).await
        });

        assert_eq!(result.unwrap_err().kind(), io::ErrorKind::InvalidData);
    }

    #[test]
    fn a_code_is_always_shown_as_six_digits() {
        assert_eq!(PairingCode(42).to_string(), "000 042");
        assert_eq!(PairingCode(987_654).to_string(), "987 654");
    }
}
