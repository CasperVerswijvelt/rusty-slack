//! Adding a custom emoji (D6 to D9): the name and picture rules, what is sent, and the dialog's
//! view data. The tasks are `sync/emoji.rs`. A picture not sent yet lives in memory only, and
//! neither its bytes nor its file name are ever shown in Debug output or errors.

use crate::custom_emoji::CustomEmoji;
use crate::emoji_names::standard;
use crate::media::MediaKey;
use std::io::Cursor;
use std::path::PathBuf;
use std::sync::Arc;

/// Whether emoji can be added to a real workspace. No upload call is documented, so none is
/// guessed (D6). The demo ignores it. Ask [`emoji_addable`].
pub const EMOJI_ADD_AVAILABLE: bool = false;

/// Whether "Add emoji" is offered.
pub fn emoji_addable(demo: bool) -> bool {
    demo || EMOJI_ADD_AVAILABLE
}

/// Longest name, in characters (D7).
pub const EMOJI_NAME_MAX: usize = 100;
/// Largest picture, in bytes (D8).
pub const EMOJI_PICTURE_MAX: usize = 128 * 1024;
/// Most frames of a GIF (D8).
pub const EMOJI_FRAMES_MAX: usize = 50;

/// Media keys of the chosen picture's preview, under the local previews' prefix.
const PREVIEW: &str = "local:emoji-";

/// Why a name cannot be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NameProblem {
    Empty,
    BadCharacters,
    TooLong,
    Taken,
}

impl NameProblem {
    pub fn text(self) -> &'static str {
        match self {
            Self::Empty => "Give it a name.",
            Self::BadCharacters => "Use lower case letters, numbers, - and _.",
            Self::TooLong => "Use 100 characters or fewer.",
            Self::Taken => "That name is already taken.",
        }
    }

    /// The line under the field while typing: nothing for a field still empty.
    pub fn shown(self) -> Option<&'static str> {
        (self != Self::Empty).then(|| self.text())
    }
}

/// A typed name without the spaces and colons around it.
pub(crate) fn bare_name(typed: &str) -> &str {
    typed.trim().trim_matches(':').trim()
}

/// A character of a custom emoji name, in any script.
pub(crate) fn name_char(c: char) -> bool {
    c == '_' || c == '-' || (c.is_alphanumeric() && !c.is_uppercase())
}

/// The name `typed` would be added as, capitals lowered, or why it cannot be (D7).
pub fn check_name(typed: &str, custom: &CustomEmoji) -> Result<String, NameProblem> {
    let name = bare_name(typed).to_lowercase();
    if name.is_empty() {
        Err(NameProblem::Empty)
    } else if !name.chars().all(name_char) {
        Err(NameProblem::BadCharacters)
    } else if name.chars().count() > EMOJI_NAME_MAX {
        Err(NameProblem::TooLong)
    } else if custom.contains(&name) || standard(&name).is_some() {
        Err(NameProblem::Taken)
    } else {
        Ok(name)
    }
}

/// The name as the field shows it while typing: capitals lowered.
pub fn typed_name(typed: &str) -> String {
    typed.to_lowercase()
}

/// What the dialog's choice is set to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddSource<'a> {
    /// "Upload image": the chosen picture.
    Picture,
    /// "Add alias": the chosen emoji, by name.
    Alias(Option<&'a str>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PictureKind {
    Png,
    Jpg,
    Gif,
}

/// A picture that passed [`check_picture`], the only way to get one.
#[derive(Clone, PartialEq, Eq)]
pub struct EmojiPicture {
    bytes: Arc<[u8]>,
    kind: PictureKind,
}

impl EmojiPicture {
    pub fn bytes(&self) -> &Arc<[u8]> {
        &self.bytes
    }

    pub fn kind(&self) -> PictureKind {
        self.kind
    }
}

impl std::fmt::Debug for EmojiPicture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "EmojiPicture({:?})", self.kind)
    }
}

/// Why a picture cannot be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PictureProblem {
    /// Not a PNG, JPG or GIF by content.
    NotAPicture,
    Damaged,
    TooLarge,
    TooManyFrames,
    /// The file could not be read.
    Unreadable,
}

impl PictureProblem {
    pub fn text(self) -> &'static str {
        match self {
            Self::NotAPicture => "Choose a PNG, JPG or GIF.",
            Self::Damaged => "This picture is damaged. Choose another.",
            Self::TooLarge => "The picture is over 128 KB.",
            Self::TooManyFrames => "The GIF has more than 50 frames.",
            Self::Unreadable => "Couldn't read that file.",
        }
    }
}

/// The type by content, the size, and for PNG and GIF whether it decodes (D8). A JPG gets a
/// header check only.
pub fn check_picture(bytes: &[u8]) -> Result<EmojiPicture, PictureProblem> {
    if bytes.len() > EMOJI_PICTURE_MAX {
        return Err(PictureProblem::TooLarge);
    }
    let kind = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        check_png(bytes)?;
        PictureKind::Png
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        check_gif(bytes)?;
        PictureKind::Gif
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        PictureKind::Jpg
    } else {
        return Err(PictureProblem::NotAPicture);
    };
    Ok(EmojiPicture {
        bytes: bytes.into(),
        kind,
    })
}

/// Row by row: a small file can claim a huge picture.
fn check_png(bytes: &[u8]) -> Result<(), PictureProblem> {
    let damaged = |_| PictureProblem::Damaged;
    let mut reader = png::Decoder::new(Cursor::new(bytes))
        .read_info()
        .map_err(damaged)?;
    while reader.next_row().map_err(damaged)?.is_some() {}
    reader.finish().map_err(damaged)
}

fn check_gif(bytes: &[u8]) -> Result<(), PictureProblem> {
    let damaged = |_| PictureProblem::Damaged;
    let mut reader = gif::DecodeOptions::new()
        .read_info(Cursor::new(bytes))
        .map_err(damaged)?;
    let mut frames = 0;
    while reader.read_next_frame().map_err(damaged)?.is_some() {
        frames += 1;
        if frames > EMOJI_FRAMES_MAX {
            return Err(PictureProblem::TooManyFrames);
        }
    }
    if frames == 0 {
        return Err(PictureProblem::Damaged);
    }
    Ok(())
}

/// What a new name stands for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NewEmoji {
    Picture(EmojiPicture),
    /// The name of an existing emoji, custom or standard.
    Alias(String),
}

/// The file the dialog's file picker gave.
#[derive(Clone, PartialEq, Eq)]
pub struct PickedFile(pub PathBuf);

impl std::fmt::Debug for PickedFile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PickedFile")
    }
}

/// The chosen picture and the key its preview loads by ([`crate::Command::LoadMedia`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChosenPicture {
    pub picture: EmojiPicture,
    pub preview: MediaKey,
}

/// Where the last add stands.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum AddPhase {
    #[default]
    Idle,
    /// Sending: Save is off.
    Busy,
    /// Not added, with why; the input stays.
    Refused(String),
    /// Added under this name: the dialog closes.
    Done(String),
}

/// The "Add emoji" dialog's data.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EmojiAddView {
    /// Whether "Add emoji" is offered at all ([`emoji_addable`]).
    pub available: bool,
    pub picture: Option<ChosenPicture>,
    /// Why the last chosen file cannot be used.
    pub picture_problem: Option<PictureProblem>,
    pub phase: AddPhase,
}

impl EmojiAddView {
    /// What Save sends, or `None` while it is off: an add on its way, a name that cannot be
    /// used, or nothing to add.
    pub fn to_add(
        &self,
        typed: &str,
        from: AddSource<'_>,
        custom: &CustomEmoji,
    ) -> Option<NewEmoji> {
        if self.phase == AddPhase::Busy || check_name(typed, custom).is_err() {
            return None;
        }
        match from {
            AddSource::Picture => {
                (self.picture.as_ref()).map(|chosen| NewEmoji::Picture(chosen.picture.clone()))
            }
            AddSource::Alias(target) => target.map(|t| NewEmoji::Alias(t.into())),
        }
    }
}

/// The dialog as the core keeps it.
#[derive(Default)]
pub(crate) struct EmojiAdd {
    pub view: EmojiAddView,
    /// The dialog shows: a refusal goes there, else into a toast.
    pub open: bool,
    /// Counts closings: an add ends in the dialog it was sent from, not in a later one.
    pub closings: u64,
    /// Counts choices and openings, so a slower file read never undoes a newer one.
    pub picks: u64,
}

impl EmojiAdd {
    /// Opening and closing forget everything but an add still on its way.
    pub fn reset(&mut self, open: bool) {
        self.open = open;
        self.closings += u64::from(!open);
        self.picks += 1;
        self.view.picture = None;
        self.view.picture_problem = None;
        if self.view.phase != AddPhase::Busy {
            self.view.phase = AddPhase::Idle;
        }
    }

    /// A file is being read: its number, for [`EmojiAdd::chosen`].
    pub fn pick(&mut self) -> u64 {
        self.picks += 1;
        self.picks
    }

    /// Takes what file `pick` read, unless a choice, opening or closing came after it. Returns
    /// whether it did.
    pub fn chosen(&mut self, pick: u64, read: Result<EmojiPicture, PictureProblem>) -> bool {
        if pick != self.picks {
            return false;
        }
        match read {
            Ok(picture) => {
                let preview = MediaKey(format!("{PREVIEW}{}", self.picks));
                self.view.picture = Some(ChosenPicture { picture, preview });
                self.view.picture_problem = None;
            }
            Err(problem) => {
                self.view.picture = None;
                self.view.picture_problem = Some(problem);
            }
        }
        true
    }

    pub fn preview_bytes(&self, key: &MediaKey) -> Option<Arc<[u8]>> {
        let chosen = self.view.picture.as_ref()?;
        (chosen.preview == *key).then(|| chosen.picture.bytes.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png() -> Vec<u8> {
        let mut bytes = Vec::new();
        let mut encoder = png::Encoder::new(&mut bytes, 1, 1);
        encoder.set_color(png::ColorType::Rgba);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&[255; 4]).unwrap();
        writer.finish().unwrap();
        bytes
    }

    #[test]
    fn save_needs_a_good_name_and_something_to_add() {
        let custom = CustomEmoji::from_pairs([("taken".into(), "alias:books".into())]);
        let mut view = EmojiAddView::default();
        let alias = AddSource::Alias(Some("books"));
        let ok = Some(NewEmoji::Alias("books".into()));
        assert_eq!(view.to_add(":Mine:", alias, &custom), ok);
        for name in ["", "two words", "taken", "books"] {
            assert_eq!(view.to_add(name, alias, &custom), None, "{name}");
        }
        assert_eq!(view.to_add("mine", AddSource::Alias(None), &custom), None);
        assert_eq!(view.to_add("mine", AddSource::Picture, &custom), None);
        let picture = check_picture(&png()).unwrap();
        view.picture = Some(ChosenPicture {
            picture: picture.clone(),
            preview: MediaKey("local:emoji-1".into()),
        });
        let sent = view.to_add("mine", AddSource::Picture, &custom);
        assert_eq!(sent, Some(NewEmoji::Picture(picture)));
        view.phase = AddPhase::Busy;
        assert_eq!(view.to_add("mine", alias, &custom), None);
        assert_eq!(typed_name("Party PARROT"), "party parrot");
    }

    /// File reads that finish late.
    #[test]
    fn only_the_newest_choice_is_taken() {
        let read = || check_picture(&png());
        let mut add = EmojiAdd::default();
        add.reset(true);
        let (first, second) = (add.pick(), add.pick());
        assert!(add.chosen(second, read()));
        let kept = add.view.clone();
        assert!(!add.chosen(first, Err(PictureProblem::TooLarge)));
        assert_eq!(add.view, kept);

        let pick = add.pick();
        add.reset(false);
        assert!(!add.chosen(pick, read()), "closed meanwhile");
        assert_eq!(add.view.picture, None);
    }
}
