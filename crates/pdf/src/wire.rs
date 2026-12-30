//! What the app and the drawing child say to each other: three little endian numbers at a time.
//! After [`PAGE`] come the pixels, then [`TEXT`] and its UTF-8 bytes, or [`BROKEN`] when the text
//! cannot be read.

/// First argument of the child; the second is the file.
pub const CHILD_ARG: &str = "--rusty-slack-pdf-child";

/// To the child: the page from 0, the longest side in px.
pub const DRAW: u32 = 1;
/// From the child, once at the start: the page count.
pub const OPENED: u32 = 2;
/// Width and height.
pub const PAGE: u32 = 3;
pub const PROTECTED: u32 = 4;
pub const BROKEN: u32 = 5;
/// The length in bytes, and 1 when the page has more.
pub const TEXT: u32 = 6;
/// To the child: [`DRAW`], with no text after the pixels.
pub const DRAW_PICTURE: u32 = 7;

pub type Message = [u8; 12];

pub fn message(kind: u32, a: u32, b: u32) -> Message {
    let mut bytes = Message::default();
    for (to, from) in bytes.as_chunks_mut::<4>().0.iter_mut().zip([kind, a, b]) {
        *to = from.to_le_bytes();
    }
    bytes
}

pub fn fields(message: &Message) -> [u32; 3] {
    let (words, _) = message.as_chunks::<4>();
    [0, 1, 2].map(|n| u32::from_le_bytes(words[n]))
}
