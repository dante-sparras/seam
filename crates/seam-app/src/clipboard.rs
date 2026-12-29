use std::{
    collections::HashMap,
    io,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use seam_clipboard::{Clipboard, Contents};
use seam_core::ComputerId;
use seam_net::{Clip, RemoteAnswer, RemoteReply};

pub struct Shelf<C> {
    clipboard: C,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    known: u32,
    given: Option<u32>,
    latest: Option<Arc<Contents>>,
    number: u64,
    has: HashMap<ComputerId, u64>,
    offered: HashMap<ComputerId, u64>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Copied {
    NothingNew,
    NothingToShare,
    New(Contents),
}

impl<C: Clipboard> Shelf<C> {
    pub fn over(clipboard: C) -> Self {
        let known = clipboard.sequence();
        Self {
            clipboard,
            state: Mutex::new(State {
                known,
                ..State::default()
            }),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn sequence(&self) -> u32 {
        self.clipboard.sequence()
    }

    pub fn leave_what_is_there(&self) {
        let sequence = self.clipboard.sequence();
        let mut state = self.state();
        (state.known, state.latest) = (sequence, None);
    }

    pub fn copied_here(&self) -> io::Result<Copied> {
        let sequence = self.clipboard.sequence();
        if self.state().known == sequence {
            return Ok(Copied::NothingNew);
        }
        let contents = self.clipboard.read()?;
        let mut state = self.state();
        if contents.is_empty() || !contents.is_small_enough() {
            state.known = sequence;
            return Ok(Copied::NothingToShare);
        }
        state.given = Some(sequence);
        Ok(Copied::New(contents))
    }

    pub fn has_arrived(&self) {
        let mut state = self.state();
        if let Some(given) = state.given.take() {
            state.known = given;
        }
    }

    pub fn put_here(&self, contents: &Contents, unless_changed_since: u32) -> io::Result<bool> {
        let written = self.clipboard.write(contents, unless_changed_since)?;
        if let Some(sequence) = written {
            self.state().known = sequence;
        }
        Ok(written.is_some())
    }

    pub fn is_latest(&self, contents: &Contents) -> bool {
        self.state().latest.as_deref() == Some(contents)
    }

    pub fn keep(&self, copied: Copied, from: ComputerId) {
        let mut state = self.state();
        match copied {
            Copied::NothingNew => {}
            Copied::NothingToShare => state.latest = None,
            Copied::New(contents) if state.latest.as_deref() == Some(&contents) => {}
            Copied::New(contents) => {
                state.number += 1;
                state.latest = Some(Arc::new(contents));
                let number = state.number;
                state.has.insert(from, number);
            }
        }
    }

    pub fn offer_to(&self, computer: ComputerId) -> Option<u64> {
        let mut state = self.state();
        let number = state.number;
        if state.latest.is_none() || state.has.get(&computer) == Some(&number) {
            return None;
        }
        state.offered.insert(computer, number);
        Some(number)
    }

    pub fn taken_by(&self, computer: ComputerId, number: u64) -> Option<Arc<Contents>> {
        let mut state = self.state();
        let offered = state.offered.remove(&computer);
        if offered != Some(number) || state.number != number {
            return None;
        }
        state.latest.clone()
    }

    pub fn is_put_on(&self, computer: ComputerId, number: u64) {
        self.state().has.insert(computer, number);
    }
}

pub fn packed(contents: Option<&Contents>) -> RemoteAnswer {
    let length = |bytes: &[u8]| u32::try_from(bytes.len()).unwrap_or(u32::MAX);
    let mut payload = Vec::new();
    let clip = contents.map(|contents| {
        let text = contents.text.as_deref().map(str::as_bytes);
        let image = contents.image.as_deref();
        payload.extend_from_slice(text.unwrap_or_default());
        payload.extend_from_slice(image.unwrap_or_default());
        Clip {
            text: text.map(length),
            image: image.map(length),
        }
    });
    RemoteAnswer {
        reply: RemoteReply::Clipboard(clip),
        payload,
    }
}

pub fn unpacked(answer: RemoteAnswer) -> Option<Contents> {
    let RemoteReply::Clipboard(Some(Clip { text, image })) = answer.reply else {
        return None;
    };
    let mut payload = answer.payload;
    let rest = payload.split_off_checked(text.unwrap_or_default())?;
    if rest.len() != image.unwrap_or_default() as usize {
        return None;
    }
    let contents = Contents {
        text: text.map(|_| String::from_utf8(payload)).transpose().ok()?,
        image: image.map(|_| rest),
    };
    (contents.is_small_enough() && !contents.is_empty()).then_some(contents)
}

trait SplitOffChecked: Sized {
    fn split_off_checked(&mut self, at: u32) -> Option<Self>;
}

impl SplitOffChecked for Vec<u8> {
    fn split_off_checked(&mut self, at: u32) -> Option<Self> {
        let at = at as usize;
        (at <= self.len()).then(|| self.split_off(at))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const DESKTOP: ComputerId = ComputerId::from_bytes([1; 32]);
    const LAPTOP: ComputerId = ComputerId::from_bytes([2; 32]);
    const TABLET: ComputerId = ComputerId::from_bytes([3; 32]);

    #[derive(Default)]
    struct Pretend(Mutex<(u32, Contents)>);

    impl Clipboard for Pretend {
        fn sequence(&self) -> u32 {
            self.0.lock().unwrap().0
        }

        fn read(&self) -> io::Result<Contents> {
            Ok(self.0.lock().unwrap().1.clone())
        }

        fn write(&self, contents: &Contents, unless: u32) -> io::Result<Option<u32>> {
            let mut held = self.0.lock().unwrap();
            if held.0 != unless {
                return Ok(None);
            }
            *held = (held.0 + 1, contents.clone());
            Ok(Some(held.0))
        }
    }

    fn text(text: &str) -> Contents {
        Contents {
            text: Some(text.to_owned()),
            image: None,
        }
    }

    fn person_copies(shelf: &Shelf<Pretend>, contents: &Contents) {
        let now = shelf.sequence();
        shelf.clipboard.write(contents, now).unwrap();
    }

    fn leave(main: &Shelf<Pretend>, to: ComputerId) -> Option<u64> {
        main.keep(main.copied_here().unwrap(), DESKTOP);
        main.has_arrived();
        main.offer_to(to)
    }

    #[test]
    fn what_was_copied_before_seam_started_stays_where_it_is() {
        let clipboard = Pretend::default();
        clipboard.write(&text("old"), 0).unwrap();
        let main = Shelf::over(clipboard);

        assert_eq!(leave(&main, LAPTOP), None);
    }

    #[test]
    fn a_computer_gets_each_copy_once_and_only_what_was_offered_to_it() {
        let main = Shelf::over(Pretend::default());
        person_copies(&main, &text("one"));

        let number = leave(&main, LAPTOP).unwrap();
        assert!(main.taken_by(TABLET, number).is_none());
        assert_eq!(*main.taken_by(LAPTOP, number).unwrap(), text("one"));
        assert!(main.taken_by(LAPTOP, number).is_none());
        main.is_put_on(LAPTOP, number);
        assert_eq!(leave(&main, LAPTOP), None);

        person_copies(&main, &text("one"));
        assert_eq!(leave(&main, LAPTOP), None);
        person_copies(&main, &text("two"));
        assert!(leave(&main, LAPTOP).is_some());
    }

    #[test]
    fn a_copy_on_another_computer_goes_home_and_on_to_the_next_but_not_back() {
        let (main, laptop) = (
            Shelf::over(Pretend::default()),
            Shelf::over(Pretend::default()),
        );
        assert!(laptop.put_here(&text("from the desktop"), 0).unwrap());
        assert_eq!(laptop.copied_here().unwrap(), Copied::NothingNew);
        person_copies(&laptop, &text("from the laptop"));

        main.keep(laptop.copied_here().unwrap(), LAPTOP);
        assert!(main.put_here(&text("from the laptop"), 0).unwrap());

        assert_eq!(leave(&main, LAPTOP), None);
        assert!(leave(&main, TABLET).is_some());
    }

    #[test]
    fn a_copy_is_given_again_until_it_has_arrived() {
        let laptop = Shelf::over(Pretend::default());
        person_copies(&laptop, &text("one"));

        for _ in 0..2 {
            assert_eq!(laptop.copied_here().unwrap(), Copied::New(text("one")));
        }
        laptop.has_arrived();
        assert_eq!(laptop.copied_here().unwrap(), Copied::NothingNew);
    }

    #[test]
    fn what_the_person_copied_meanwhile_is_not_overwritten() {
        let main = Shelf::over(Pretend::default());
        let before = main.sequence();
        person_copies(&main, &text("newer"));

        assert!(!main.put_here(&text("older"), before).unwrap());
        assert_eq!(main.copied_here().unwrap(), Copied::New(text("newer")));
    }

    #[test]
    fn what_was_copied_while_sharing_was_off_stays() {
        let main = Shelf::over(Pretend::default());
        person_copies(&main, &text("private"));
        main.leave_what_is_there();

        assert_eq!(leave(&main, LAPTOP), None);
    }

    #[test]
    fn a_secret_is_not_offered_and_neither_is_what_came_before_it() {
        let main = Shelf::over(Pretend::default());
        person_copies(&main, &text("one"));
        leave(&main, LAPTOP).unwrap();
        let what_is_read_of_a_secret = Contents::default();
        person_copies(&main, &what_is_read_of_a_secret);

        assert_eq!(leave(&main, TABLET), None);
    }

    #[test]
    fn contents_survive_the_way_and_wrong_lengths_do_not() {
        let both = Contents {
            text: Some("å".to_owned()),
            image: Some(vec![1, 2, 3]),
        };
        assert_eq!(unpacked(packed(Some(&both))), Some(both.clone()));
        assert_eq!(unpacked(packed(None)), None);

        let mut short = packed(Some(&both));
        short.payload.pop();
        assert_eq!(unpacked(short), None);
        let mut cut = packed(Some(&both));
        cut.payload.clear();
        assert_eq!(unpacked(cut), None);
    }
}
