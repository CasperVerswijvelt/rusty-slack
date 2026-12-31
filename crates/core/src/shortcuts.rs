//! The one table of keyboard shortcuts: it decides what a chord does ([`find`]) and is the source
//! of the list of shortcuts ([`sections`]), so the list cannot go stale. Whether an action can
//! run now (a modal open, text being typed) stays with its caller. Lists, menus, pickers and
//! dialogs keep their own arrow, Return and Esc handling: that is generic and not listed.

use crate::{EnterKey, RailTab, UpArrow};

mod table;
pub use table::BINDINGS;

#[cfg(test)]
mod tests;

/// Which keyboard the chords and their names are for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Platform {
    Mac,
    Other,
}

impl Platform {
    /// The platform this build runs on.
    pub const fn here() -> Self {
        if cfg!(target_os = "macos") {
            Self::Mac
        } else {
            Self::Other
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    /// A character, lowercase.
    Char(char),
    /// Any digit of the range, both ends included.
    Digit(u8, u8),
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    Enter,
    Esc,
    Tab,
    Delete,
    Backspace,
    F(u8),
    PageUp,
    PageDown,
    /// The number row key of this digit, told apart by its place ([`by_digit_key`]).
    Row(u8),
    /// A mouse click, for the rows that are a modifier and a click.
    Click,
}

/// Whether a modifier is down. A pressed chord says `No` or `Yes`; a binding may take `Any`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Held {
    No,
    Yes,
    Any,
}

impl Held {
    const fn from(down: bool) -> Self {
        if down { Self::Yes } else { Self::No }
    }

    fn takes(self, pressed: Held) -> bool {
        self == Held::Any || self == pressed
    }
}

/// A key with its modifiers. `primary` is the platform's shortcut modifier (Cmd on macOS, Ctrl
/// elsewhere, where the toolkit reports `ctrl` with it). `logo` is Cmd or the Windows key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Chord {
    pub primary: Held,
    pub ctrl: Held,
    pub alt: Held,
    pub shift: Held,
    pub logo: Held,
    pub key: Key,
    /// False for the form a layout types the same key as: accepted, never listed.
    pub listed: bool,
}

impl Chord {
    /// A chord as it was pressed.
    pub const fn pressed(
        primary: bool,
        ctrl: bool,
        alt: bool,
        shift: bool,
        logo: bool,
        key: Key,
    ) -> Self {
        Self {
            primary: Held::from(primary),
            ctrl: Held::from(ctrl),
            alt: Held::from(alt),
            shift: Held::from(shift),
            logo: Held::from(logo),
            key,
            listed: true,
        }
    }

    /// See `listed`.
    const fn layout(mut self) -> Self {
        self.listed = false;
        self
    }

    const fn bare(key: Key) -> Self {
        Self::pressed(false, false, false, false, false, key)
    }

    /// Cmd with `key` on macOS.
    const fn cmd(key: Key) -> Self {
        let mut c = Self::bare(key);
        c.primary = Held::Yes;
        c.logo = Held::Any;
        c
    }

    /// Ctrl with `key` elsewhere. A script sends it without the `ctrl` flag.
    const fn win(key: Key) -> Self {
        let mut c = Self::bare(key);
        c.primary = Held::Yes;
        c.ctrl = Held::Any;
        c
    }

    /// Cmd or Ctrl with Shift and a character, whatever Ctrl and the logo key say.
    const fn format(c: char) -> Self {
        let mut chord = Self::cmd(Key::Char(c)).shift();
        chord.ctrl = Held::Any;
        chord
    }

    const fn ctrl(mut self) -> Self {
        self.ctrl = Held::Yes;
        self
    }

    const fn shift(mut self) -> Self {
        self.shift = Held::Yes;
        self
    }

    const fn any_shift(mut self) -> Self {
        self.shift = Held::Any;
        self
    }

    const fn alt(mut self) -> Self {
        self.alt = Held::Yes;
        self
    }

    fn takes(&self, pressed: Chord) -> bool {
        let key = match (self.key, pressed.key) {
            (Key::Digit(from, to), Key::Char(c)) => c
                .to_digit(10)
                .is_some_and(|d| (u32::from(from)..=u32::from(to)).contains(&d)),
            (a, b) => a == b,
        };
        key && self.primary.takes(pressed.primary)
            && self.ctrl.takes(pressed.ctrl)
            && self.alt.takes(pressed.alt)
            && self.shift.takes(pressed.shift)
            && self.logo.takes(pressed.logo)
    }

    /// The names of the keys to draw, in the platform's order.
    pub fn keycaps(&self, platform: Platform) -> Vec<String> {
        let mac = platform == Platform::Mac;
        let yes = |h: Held| h == Held::Yes;
        let mods = if mac {
            [
                (yes(self.ctrl), "\u{2303}"),
                (yes(self.alt), "\u{2325}"),
                (yes(self.shift), "\u{21e7}"),
                (yes(self.primary) || yes(self.logo), "\u{2318}"),
            ]
        } else {
            [
                (yes(self.primary) || yes(self.ctrl), "Ctrl"),
                (yes(self.alt), "Alt"),
                (yes(self.shift), "Shift"),
                (yes(self.logo), "Win"),
            ]
        };
        let mut caps: Vec<String> = mods
            .iter()
            .filter(|(down, _)| *down)
            .map(|(_, name)| (*name).to_string())
            .collect();
        let pick = |a: &str, b: &str| (if mac { a } else { b }).to_string();
        caps.push(match self.key {
            Key::Char(c) => c.to_uppercase().to_string(),
            Key::Digit(from, to) => format!("{from} to {to}"),
            Key::Up => pick("\u{2191}", "Up"),
            Key::Down => pick("\u{2193}", "Down"),
            Key::Left => pick("\u{2190}", "Left"),
            Key::Right => pick("\u{2192}", "Right"),
            Key::Home => "Home".to_string(),
            Key::End => "End".to_string(),
            Key::Enter => pick("\u{21b5}", "Enter"),
            Key::Esc => "Esc".to_string(),
            Key::Tab => pick("\u{21e5}", "Tab"),
            Key::Delete => "Delete".to_string(),
            Key::Backspace => pick("\u{232b}", "Backspace"),
            Key::F(n) => format!("F{n}"),
            Key::PageUp => "Page Up".to_string(),
            Key::PageDown => "Page Down".to_string(),
            Key::Row(n) => n.to_string(),
            Key::Click => "Click".to_string(),
        });
        caps
    }

    /// The keycaps as one label: `⇧⌘K` on macOS, `Ctrl+Shift+K` elsewhere.
    pub fn label(&self, platform: Platform) -> String {
        join(platform, self.keycaps(platform))
    }
}

fn join(platform: Platform, caps: Vec<String>) -> String {
    caps.join(if platform == Platform::Mac { "" } else { "+" })
}

/// Where a chord is looked up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    /// Wherever the focus is, but for the chords a text field keeps ([`field_takes`]).
    Window,
    /// A message has the focus.
    Message,
    /// A message box has the focus.
    MessageBox,
    /// A row of the sidebar or the rail has the focus.
    List,
    /// A file waiting in a message box has the focus.
    File,
    /// The large view of a picture or video is open.
    Viewer,
}

/// What a key does. One enum per place that runs them, so each matches all of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Window(WindowAction),
    Message(MessageAction),
    Box(BoxAction),
    /// The toolkit, or the one control it is for, does it: listed, never dispatched.
    Toolkit(ToolkitAction),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowAction {
    SearchMenu,
    Search,
    SearchHere,
    NewMessage,
    Upload,
    SetStatus,
    /// Runs the undo of the toast shown.
    UndoToast,
    Details,
    BrowseChannels,
    People,
    Preferences,
    ToggleSidebar,
    HideRightPane,
    ZoomIn,
    ZoomOut,
    ZoomReset,
    Home,
    More,
    Unreads,
    Threads,
    Dms,
    Activity,
    Back,
    Forward,
    PreviousConversation,
    NextConversation,
    PreviousUnread,
    NextUnread,
    NewMessages,
    UnreadSummary,
    MarkAllRead,
    /// The workspace of the digit pressed.
    Workspace,
    PreviousWorkspace,
    NextWorkspace,
    /// The list of shortcuts.
    Shortcuts,
    /// The downloads folder, in the system's file manager.
    Downloads,
    /// As the window's close button; macOS has it in the Window menu.
    CloseWindow,
    /// The conversation window closed last opens again.
    ReopenWindow,
    /// macOS has it in the app menu.
    Quit,
    FullScreen,
    WorkspaceMenu,
    /// The emoji picker for the focused or the newest message.
    React,
    /// A view of the rail.
    Tab(RailTab),
    PreviousTab,
    NextTab,
}

impl WindowAction {
    /// A window that shows one conversation does this itself. The rest is about what only the
    /// main window has, and acts there.
    pub fn in_conversation_window(self) -> bool {
        use WindowAction as W;
        matches!(
            self,
            W::SearchHere
                | W::Upload
                | W::UndoToast
                | W::Details
                | W::HideRightPane
                | W::ZoomIn
                | W::ZoomOut
                | W::ZoomReset
                | W::NewMessages
                | W::Downloads
                | W::CloseWindow
                | W::ReopenWindow
                | W::Quit
                | W::FullScreen
                | W::React
                | W::UnreadSummary
        )
    }

    /// It picks a workspace, so it starts from the one the main window shows.
    pub fn picks_workspace(self) -> bool {
        use WindowAction as W;
        matches!(self, W::Workspace | W::PreviousWorkspace | W::NextWorkspace)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MessageAction {
    Previous,
    Next,
    /// Back to the message box.
    Leave,
    /// The first and the newest loaded message.
    First,
    Last,
    PageUp,
    PageDown,
    PreviousDay,
    NextDay,
    /// From the thread pane to the thread's message in the channel.
    LeaveThread,
    Delete,
    Edit,
    React,
    Save,
    Pin,
    Forward,
    MarkUnread,
    Remind,
    OpenThread,
    /// A screen reader's action only: no key sends it.
    DownloadAll,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoxAction {
    Send,
    /// Also where Esc marks read with the focus outside the box.
    MarkRead,
    EditLast,
    FocusNewest,
    /// Only in a box with nothing to undo: else the key is [`ToolkitAction::Undo`].
    TakeBack,
    /// "Create a text snippet" with the box's text.
    Snippet,
    Format(FormatKey),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FormatKey {
    Strike,
    Code,
    CodeBlock,
    Ordered,
    Bullet,
    Quote,
    Link,
    /// The box's text read as mrkdwn.
    Markdown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolkitAction {
    /// Return sending, when the setting says so.
    Return,
    NewLine,
    Bold,
    Italic,
    Underline,
    Undo,
    Redo,
    NextRegion,
    PreviousRegion,
    CloseWindow,
    Quit,
    /// A click on a message.
    MarkUnreadClick,
    /// A click on a sidebar section's heading.
    FoldAllClick,
    /// A click on a conversation of the sidebar or the DMs list.
    OpenWindowClick,
    /// The arrows, Home and End on a row of the sidebar or the rail.
    MoveList,
    /// Left and Right on a sidebar section's heading.
    FoldSection,
    /// The tile of a waiting file moves it.
    MoveFile,
    /// The large view goes to the picture before or after.
    StepPicture,
}

/// The list's sections, in its order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Basics,
    Conversations,
    Messages,
    /// The plain keys of a focused message.
    Focused,
    Formatting,
}

impl Group {
    pub const ALL: [Group; 5] = [
        Group::Basics,
        Group::Conversations,
        Group::Messages,
        Group::Focused,
        Group::Formatting,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Group::Basics => "Basics",
            Group::Conversations => "Conversations",
            Group::Messages => "Messages",
            Group::Focused => "With a message focused",
            Group::Formatting => "Formatting",
        }
    }
}

/// Who acts on a chord.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum By {
    App,
    Toolkit,
}

#[derive(Debug)]
pub struct Binding {
    pub action: Action,
    pub scope: Scope,
    pub group: Group,
    pub label: &'static str,
    /// All are accepted; the list shows the `listed` ones, menus the first.
    pub mac: &'static [Chord],
    pub other: &'static [Chord],
    pub by: By,
}

impl Binding {
    pub fn chords(&self, platform: Platform) -> &'static [Chord] {
        match platform {
            Platform::Mac => self.mac,
            Platform::Other => self.other,
        }
    }
}

/// What `chord` does in `scope`. Chords the toolkit handles give nothing.
pub fn find(platform: Platform, scope: Scope, chord: Chord) -> Option<Action> {
    BINDINGS
        .iter()
        .filter(|b| b.by == By::App && b.scope == scope)
        .find(|b| b.chords(platform).iter().any(|c| c.takes(chord)))
        .map(|b| b.action)
}

/// A focused text field keeps `chord`, whatever the app binds it to: off macOS Alt+Left and
/// Alt+Right are Back and Forward, but in a field they jump words.
pub fn field_takes(platform: Platform, chord: Chord) -> bool {
    platform == Platform::Other
        && chord.alt == Held::Yes
        && matches!(chord.key, Key::Left | Key::Right)
}

/// What `chord` does in a message box. With `up` on the message list, a bare Up focuses the newest
/// message instead of editing your last one.
pub fn box_action(platform: Platform, chord: Chord, up: UpArrow) -> Option<BoxAction> {
    match find(platform, Scope::MessageBox, chord)? {
        Action::Box(BoxAction::EditLast)
            if up == UpArrow::MessageList && chord.takes(Chord::bare(Key::Up)) =>
        {
            Some(BoxAction::FocusNewest)
        }
        Action::Box(a) => Some(a),
        _ => None,
    }
}

/// `pressed` as it came from the key of `digit` in the number row, which some layouts (French
/// and Belgian AZERTY) type only with Shift; `base` is what the key types with no modifiers. The
/// chord is the digit's, unless the typed character is a chord of its own (French "-" on the 6
/// key zooms out). The digit so taken still works with Shift. Off macOS, Shift on the keys of 1
/// to 5 and 0 is a view of the rail instead ([`Key::Row`]), under the same condition.
pub fn by_digit_key(platform: Platform, pressed: Chord, digit: u8, base: Option<char>) -> Chord {
    // A character alone, or with Shift only, is text.
    if [pressed.primary, pressed.ctrl, pressed.alt] == [Held::No; 3] {
        return pressed;
    }
    let taken = |chord| {
        find(platform, Scope::Window, chord)
            .or_else(|| find(platform, Scope::MessageBox, chord))
            .is_some()
    };
    let digit_char = char::from_digit(u32::from(digit), 10).unwrap_or_default();
    // A symbol with a chord of its own wins (Swiss German "+" on the 1 key with Shift).
    let symbol = pressed.key != Key::Char(digit_char) && taken(pressed);
    let tab = platform == Platform::Other
        && !symbol
        && digit <= 5
        && pressed.primary == Held::Yes
        && pressed.shift == Held::Yes
        && pressed.alt == Held::No;
    if tab {
        return Chord {
            key: Key::Row(digit),
            ..pressed
        };
    }
    let unshifted = |key| Chord {
        key: Key::Char(key),
        shift: Held::No,
        ..pressed
    };
    let is_digit = if pressed.shift == Held::No {
        !taken(pressed)
    } else {
        // 7, 8 and 9 with Shift are the list and quote chords.
        !(7..=9).contains(&digit)
            && pressed.key == Key::Char(digit_char)
            && base.is_some_and(|b| b != digit_char && taken(unshifted(b)))
    };
    if is_digit {
        unshifted(digit_char)
    } else {
        pressed
    }
}

/// The keycaps of the chord shown for `action`; none when it has no binding.
pub fn keycaps(platform: Platform, action: Action) -> Vec<String> {
    BINDINGS
        .iter()
        .find(|b| b.action == action)
        .and_then(|b| b.chords(platform).first())
        .map(|c| c.keycaps(platform))
        .unwrap_or_default()
}

/// The keys of "Switch to a workspace" for the `n`th one, counted from 1; none past the ninth.
pub fn workspace_keycaps(platform: Platform, n: usize) -> Vec<String> {
    let Some(digit) = char::from_digit(n as u32, 10).filter(|_| n > 0) else {
        return Vec::new();
    };
    let binding = BINDINGS
        .iter()
        .find(|b| b.action == Action::Window(WindowAction::Workspace));
    let chord = binding.and_then(|b| b.chords(platform).first());
    chord
        .map(|c| {
            Chord {
                key: Key::Char(digit),
                ..*c
            }
            .keycaps(platform)
        })
        .unwrap_or_default()
}

/// [`keycaps`] as one label.
pub fn label(platform: Platform, action: Action) -> String {
    join(platform, keycaps(platform, action))
}

/// The keycaps of the shortest way to send with this Return setting.
pub fn send_keycaps(platform: Platform, enter: EnterKey) -> Vec<String> {
    let action = match enter {
        EnterKey::Sends => Action::Toolkit(ToolkitAction::Return),
        EnterKey::NewLine => Action::Box(BoxAction::Send),
    };
    keycaps(platform, action)
}

#[derive(Debug)]
pub struct Section {
    pub title: &'static str,
    /// What to do before the section's keys work.
    pub note: Option<String>,
    pub rows: Vec<Row>,
}

#[derive(Debug)]
pub struct Row {
    pub label: String,
    /// One label per chord shown, of every binding with this label in the section.
    pub keys: Vec<String>,
}

/// A label as the list draws it: the macOS Return glyph is unreadably small in a keycap.
fn in_list(label: String) -> String {
    label.replace('\u{21b5}', "Enter")
}

/// The chords a binding's row shows; `None` for one that has no row of its own.
fn shown(platform: Platform, enter: EnterKey, up: UpArrow, b: &Binding) -> Option<Vec<String>> {
    let of = |action| label(platform, action);
    let send = Action::Box(BoxAction::Send);
    let plain = Action::Toolkit(ToolkitAction::Return);
    let new_line = Action::Toolkit(ToolkitAction::NewLine);
    let edit = Action::Box(BoxAction::EditLast);
    let focus = Action::Box(BoxAction::FocusNewest);
    let bare_up = Chord::bare(Key::Up);
    Some(match b.action {
        a if a == plain => return None,
        a if a == send => match enter {
            EnterKey::Sends => vec![of(plain), of(send)],
            EnterKey::NewLine => vec![of(send)],
        },
        a if a == new_line => match enter {
            EnterKey::Sends => vec![of(new_line)],
            EnterKey::NewLine => vec![of(plain), of(new_line)],
        },
        a => {
            let listed = b.chords(platform).iter().filter(|c| c.listed);
            let mut keys: Vec<String> = listed
                // The bare Up moves between these two rows with the setting.
                .filter(|c| !(up == UpArrow::MessageList && a == edit && c.takes(bare_up)))
                .map(|c| c.label(platform))
                .collect();
            if up == UpArrow::MessageList && a == focus {
                keys.insert(0, bare_up.label(platform));
            }
            keys
        }
    })
}

/// The rows of `group`; bindings with one label share a row. Keys a text field keeps have a
/// row of their own, which says so.
fn group_rows(platform: Platform, enter: EnterKey, up: UpArrow, group: Group) -> Vec<Row> {
    let mut rows: Vec<Row> = Vec::new();
    for b in BINDINGS.iter().filter(|b| b.group == group) {
        let Some(keys) = shown(platform, enter, up, b) else {
            continue;
        };
        let fields: Vec<String> = (b.chords(platform).iter())
            .filter(|c| b.scope == Scope::Window && field_takes(platform, **c))
            .map(|c| c.label(platform))
            .collect();
        let (outside, keys): (Vec<String>, Vec<String>) =
            keys.into_iter().partition(|k| fields.contains(k));
        add_row(
            &mut rows,
            b.label.to_string(),
            keys.into_iter().map(in_list),
        );
        if !outside.is_empty() {
            let label = format!("{} (outside text fields)", b.label);
            add_row(&mut rows, label, outside.into_iter());
        }
    }
    rows
}

fn add_row(rows: &mut Vec<Row>, label: String, keys: impl Iterator<Item = String>) {
    match rows.iter_mut().find(|r| r.label == label) {
        Some(row) => row.keys.extend(keys),
        None => rows.push(Row {
            label,
            keys: keys.collect(),
        }),
    }
}

/// The list of shortcuts, narrowed to rows whose label or key name holds `query`.
pub fn sections(platform: Platform, enter: EnterKey, up: UpArrow, query: &str) -> Vec<Section> {
    let query = query.trim().to_lowercase();
    let holds = |s: &String| s.to_lowercase().contains(&query);
    Group::ALL
        .iter()
        .filter_map(|&group| {
            let mut rows = group_rows(platform, enter, up, group);
            rows.retain(|r| holds(&r.label) || r.keys.iter().any(holds));
            let note = (group == Group::Focused).then(|| {
                let key = match up {
                    UpArrow::EditLast => label(platform, Action::Box(BoxAction::FocusNewest)),
                    UpArrow::MessageList => in_list(Chord::bare(Key::Up).label(platform)),
                };
                format!("To focus one, press {key} in an empty message box")
            });
            (!rows.is_empty()).then_some(Section {
                title: group.title(),
                note,
                rows,
            })
        })
        .collect()
}
