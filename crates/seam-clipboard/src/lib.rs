mod picture;
mod win32;

use std::io;

const LONGEST_TEXT: usize = 16 * 1024 * 1024;
const LARGEST_IMAGE: usize = 64 * 1024 * 1024;

#[derive(Clone, Default, PartialEq, Eq)]
pub struct Contents {
    pub text: Option<String>,
    pub image: Option<Vec<u8>>,
}

impl Contents {
    pub fn is_empty(&self) -> bool {
        self.text.is_none() && self.image.is_none()
    }

    pub fn is_small_enough(&self) -> bool {
        let text = self.text.as_ref().map_or(0, String::len);
        let image = self.image.as_ref().map_or(0, Vec::len);
        text <= LONGEST_TEXT && image <= LARGEST_IMAGE
    }
}

impl std::fmt::Debug for Contents {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("what was copied")
    }
}

pub trait Clipboard: Send + Sync + 'static {
    fn sequence(&self) -> u32;
    fn read(&self) -> io::Result<Contents>;
    fn write(&self, contents: &Contents, unless_changed_since: u32) -> io::Result<Option<u32>>;
}

pub struct WindowsClipboard;

impl Clipboard for WindowsClipboard {
    fn sequence(&self) -> u32 {
        win32::sequence()
    }

    fn read(&self) -> io::Result<Contents> {
        win32::read()
    }

    fn write(&self, contents: &Contents, unless_changed_since: u32) -> io::Result<Option<u32>> {
        win32::write(contents, unless_changed_since)
    }
}
