use std::{
    collections::HashMap,
    net::IpAddr,
    sync::{Arc, Mutex, PoisonError},
};

const MOST_CALLERS: usize = 32;
const MOST_FROM_ONE_ADDRESS: usize = 4;

#[derive(Clone, Default)]
pub struct Callers(Arc<Mutex<HashMap<IpAddr, usize>>>);

pub struct Admission {
    callers: Callers,
    address: IpAddr,
}

impl Callers {
    pub fn admit(&self, address: IpAddr) -> Option<Admission> {
        let address = address.to_canonical();
        let mut calls = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let from_here = calls.get(&address).copied().unwrap_or_default();
        if from_here >= MOST_FROM_ONE_ADDRESS || calls.values().sum::<usize>() >= MOST_CALLERS {
            return None;
        }
        calls.insert(address, from_here + 1);
        Some(Admission {
            callers: self.clone(),
            address,
        })
    }
}

impl Drop for Admission {
    fn drop(&mut self) {
        let mut calls = self
            .callers
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(from_here) = calls.get_mut(&self.address) {
            *from_here -= 1;
            if *from_here == 0 {
                calls.remove(&self.address);
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn one_address_cannot_take_every_place() {
        let callers = Callers::default();
        let hostile: IpAddr = "192.0.2.1".parse().unwrap();
        let same_hostile: IpAddr = "::ffff:192.0.2.1".parse().unwrap();
        let friendly = "192.0.2.2".parse().unwrap();

        let mut taken: Vec<_> = (0..100).filter_map(|_| callers.admit(hostile)).collect();

        assert!(callers.admit(same_hostile).is_none());
        assert!(callers.admit(friendly).is_some());
        taken.pop();
        assert!(callers.admit(hostile).is_some());
    }
}
