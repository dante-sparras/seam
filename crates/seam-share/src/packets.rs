use std::io;

use serde::{Serialize, de::DeserializeOwned};

const LONGEST: usize = 64 * 1024;
const LENGTH: usize = 4;

#[derive(Default)]
pub struct Packets(Vec<u8>);

pub fn packed<M: Serialize>(message: &M) -> io::Result<Vec<u8>> {
    let body = serde_json::to_vec(message)?;
    let length = u32::try_from(body.len()).map_err(io::Error::other)?;
    let mut packet = length.to_be_bytes().to_vec();
    packet.extend(body);
    Ok(packet)
}

impl Packets {
    pub fn take<M: DeserializeOwned>(&mut self, bytes: &[u8]) -> io::Result<Vec<M>> {
        self.0.extend_from_slice(bytes);
        let mut messages = Vec::new();
        while let Some((length, rest)) = self.0.split_first_chunk::<LENGTH>() {
            let length = u32::from_be_bytes(*length) as usize;
            if length > LONGEST {
                return Err(io::ErrorKind::InvalidData.into());
            }
            let Some(body) = rest.get(..length) else {
                break;
            };
            messages.push(serde_json::from_slice(body)?);
            self.0.drain(..LENGTH + length);
        }
        Ok(messages)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn messages_arrive_whole_however_they_were_cut() {
        let sent: Vec<String> = ["a", "", "a longer one"].map(str::to_owned).to_vec();
        let bytes: Vec<u8> = sent.iter().flat_map(|each| packed(each).unwrap()).collect();
        for size in 1..bytes.len() {
            let mut packets = Packets::default();
            let taken: Vec<String> = bytes
                .chunks(size)
                .flat_map(|chunk| packets.take(chunk).unwrap())
                .collect();
            assert_eq!(taken, sent);
        }
    }

    #[test]
    fn a_message_that_claims_to_be_huge_is_refused() {
        assert!(Packets::default().take::<String>(&[255; 8]).is_err());
    }
}
