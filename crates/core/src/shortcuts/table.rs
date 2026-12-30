//! The rows of the shortcut table, in the order the list shows them within a group.

use super::{
    Action, Binding, BoxAction, By, Chord, FormatKey, Group, Held, Key, MessageAction, Scope,
    ToolkitAction, WindowAction,
};
use crate::RailTab;

macro_rules! binding {
    ($action:expr, $scope:ident, $by:ident, $group:ident, $label:literal, $mac:expr, $other:expr) => {
        Binding {
            action: $action,
            scope: Scope::$scope,
            group: Group::$group,
            label: $label,
            mac: $mac,
            other: $other,
            by: By::$by,
        }
    };
}

macro_rules! window {
    ($action:ident, $group:ident, $label:literal, $mac:expr, $other:expr) => {
        binding!(
            Action::Window(WindowAction::$action),
            Window,
            App,
            $group,
            $label,
            $mac,
            $other
        )
    };
}

/// Ctrl and a digit on macOS; Alt and it, or Ctrl+Shift and its key, elsewhere. For a view of
/// the rail.
macro_rules! rail {
    ($tab:ident, $digit:literal, $row:literal, $label:literal) => {
        binding!(
            Action::Window(WindowAction::Tab(RailTab::$tab)),
            Window,
            App,
            Conversations,
            $label,
            &[mac_ctrl(Ch($digit))],
            &[alt_digit(Ch($digit)), row_key($row)]
        )
    };
}

/// A plain key, or Shift and one, on a focused message.
macro_rules! message {
    ($action:ident, $label:literal, shift $key:expr) => {
        binding!(
            Action::Message(MessageAction::$action),
            Message,
            App,
            Focused,
            $label,
            &[Chord::bare($key).shift()],
            &[Chord::bare($key).shift()]
        )
    };
    ($action:ident, $label:literal, $($key:expr),+) => {
        binding!(
            Action::Message(MessageAction::$action),
            Message,
            App,
            Focused,
            $label,
            &[$(Chord::bare($key)),+],
            &[$(Chord::bare($key)),+]
        )
    };
}

macro_rules! in_box {
    ($action:expr, $group:ident, $label:literal, $mac:expr, $other:expr) => {
        binding!(
            Action::Box($action),
            MessageBox,
            App,
            $group,
            $label,
            $mac,
            $other
        )
    };
}

macro_rules! format_key {
    ($key:ident, $label:literal, $($chord:expr),+) => {
        in_box!(
            BoxAction::Format(FormatKey::$key),
            Formatting,
            $label,
            &[$($chord),+],
            &[$($chord),+]
        )
    };
}

macro_rules! toolkit {
    ($action:ident, $scope:ident, $group:ident, $label:literal, $mac:expr, $other:expr) => {
        binding!(
            Action::Toolkit(ToolkitAction::$action),
            $scope,
            Toolkit,
            $group,
            $label,
            $mac,
            $other
        )
    };
}

use Chord as C;
use Key::Char as Ch;

/// Ctrl+Tab, on every platform.
const fn tab() -> Chord {
    let mut c = Chord::bare(Key::Tab);
    c.primary = Held::Any;
    c.ctrl = Held::Yes;
    c.logo = Held::Any;
    c
}

/// Ctrl and a digit on macOS.
const fn mac_ctrl(key: Key) -> Chord {
    let mut c = Chord::bare(key);
    c.ctrl = Held::Yes;
    c.logo = Held::Any;
    c
}

/// Alt and a digit elsewhere. Any Shift: French and Belgian layouts need it to type a digit, for a
/// key with no known place (`by_digit_key` reads the others).
const fn alt_digit(key: Key) -> Chord {
    Chord::bare(key).alt().any_shift()
}

/// Ctrl+Shift and the number row key of `digit`, off macOS.
const fn row_key(digit: u8) -> Chord {
    Chord::win(Key::Row(digit)).shift()
}

/// Option (Alt) and a key.
const fn option(key: Key) -> Chord {
    let mut c = Chord::bare(key).alt();
    c.logo = Held::Any;
    c
}

/// Shift+Esc.
const fn shift_esc() -> Chord {
    let mut c = Chord::bare(Key::Esc).shift();
    c.logo = Held::Any;
    c
}

pub static BINDINGS: &[Binding] = &[
    window!(
        SearchMenu,
        Basics,
        "Jump to a conversation or search",
        &[C::cmd(Ch('k'))],
        &[C::win(Ch('k')), C::win(Ch('t'))]
    ),
    window!(
        Search,
        Basics,
        "Search",
        &[C::cmd(Ch('g'))],
        &[C::win(Ch('g'))]
    ),
    window!(
        SearchHere,
        Basics,
        "Search this conversation",
        &[C::cmd(Ch('f'))],
        &[C::win(Ch('f'))]
    ),
    window!(
        Shortcuts,
        Basics,
        "Keyboard shortcuts",
        // Some layouts need Shift for the slash.
        &[
            C::cmd(Ch('/')).any_shift(),
            C::cmd(Ch('?')).any_shift().layout(),
            C::bare(Key::F(1))
        ],
        &[
            C::win(Ch('/')).any_shift(),
            C::win(Ch('?')).any_shift().layout(),
            C::bare(Key::F(1))
        ]
    ),
    window!(
        Preferences,
        Basics,
        "Preferences",
        &[C::cmd(Ch(','))],
        &[C::win(Ch(','))]
    ),
    window!(
        UndoToast,
        Basics,
        "Undo what the notice at the bottom offers",
        &[C::cmd(Ch('h')).shift()],
        &[C::win(Ch('h')).shift()]
    ),
    window!(
        SetStatus,
        Basics,
        "Update your status",
        &[C::cmd(Ch('y')).shift()],
        &[C::win(Ch('y')).shift()]
    ),
    window!(
        ToggleSidebar,
        Basics,
        "Show or hide the sidebar",
        &[C::cmd(Ch('d')).shift()],
        &[C::win(Ch('d')).shift()]
    ),
    window!(
        HideRightPane,
        Basics,
        "Close the thread",
        &[C::cmd(Ch('.'))],
        &[C::win(Ch('.'))]
    ),
    window!(
        ZoomIn,
        Basics,
        "Zoom in",
        &[
            C::cmd(Ch('=')).any_shift(),
            C::cmd(Ch('+')).any_shift().layout()
        ],
        &[
            C::win(Ch('=')).any_shift(),
            C::win(Ch('+')).any_shift().layout()
        ]
    ),
    window!(
        ZoomOut,
        Basics,
        "Zoom out",
        &[C::cmd(Ch('-')).any_shift()],
        &[C::win(Ch('-')).any_shift()]
    ),
    window!(
        ZoomReset,
        Basics,
        "Actual size",
        &[C::cmd(Ch('0')).any_shift()],
        &[C::win(Ch('0')).any_shift()]
    ),
    window!(
        Downloads,
        Basics,
        "Open the downloads folder",
        &[C::cmd(Ch('j')).shift()],
        &[C::win(Ch('j')).shift()]
    ),
    toolkit!(
        NextRegion,
        Window,
        Basics,
        "Move to the next part of the window",
        &[C::bare(Key::F(6))],
        &[C::bare(Key::F(6))]
    ),
    toolkit!(
        PreviousRegion,
        Window,
        Basics,
        "Move to the previous part of the window",
        &[C::bare(Key::F(6)).shift()],
        &[C::bare(Key::F(6)).shift()]
    ),
    window!(
        FullScreen,
        Basics,
        "Full screen",
        &[C::cmd(Ch('f')).ctrl()],
        &[C::bare(Key::F(11))]
    ),
    // The app's key off macOS, the system menu's on it: one row of the list.
    window!(
        CloseWindow,
        Basics,
        "Close the window",
        &[],
        &[C::win(Ch('w'))]
    ),
    toolkit!(
        CloseWindow,
        Window,
        Basics,
        "Close the window",
        &[C::cmd(Ch('w'))],
        &[]
    ),
    window!(
        ReopenWindow,
        Basics,
        "Reopen last closed window",
        &[C::cmd(Ch('w')).shift()],
        &[C::win(Ch('w')).shift()]
    ),
    window!(Quit, Basics, "Quit", &[], &[C::win(Ch('q'))]),
    toolkit!(Quit, Window, Basics, "Quit", &[C::cmd(Ch('q'))], &[]),
    window!(
        Workspace,
        Basics,
        "Switch to a workspace",
        &[C::cmd(Key::Digit(1, 9))],
        &[C::win(Key::Digit(1, 9))]
    ),
    window!(
        WorkspaceMenu,
        Basics,
        "Open the workspace menu",
        &[C::cmd(Ch('s')).shift()],
        &[C::win(Ch('s')).shift()]
    ),
    window!(NextWorkspace, Basics, "Next workspace", &[tab()], &[tab()]),
    window!(
        PreviousWorkspace,
        Basics,
        "Previous workspace",
        &[tab().shift()],
        &[tab().shift()]
    ),
    window!(
        Home,
        Conversations,
        "Open Home",
        &[mac_ctrl(Ch('1'))],
        &[alt_digit(Ch('1')), row_key(1)]
    ),
    window!(
        Dms,
        Conversations,
        "Direct messages",
        &[C::cmd(Ch('k')).shift()],
        &[C::win(Ch('k')).shift()]
    ),
    rail!(Dms, '2', 2, "Direct messages"),
    window!(
        Activity,
        Conversations,
        "Activity",
        &[C::cmd(Ch('m')).shift()],
        &[C::win(Ch('m')).shift()]
    ),
    rail!(Activity, '3', 3, "Activity"),
    rail!(Later, '4', 4, "Later in the rail"),
    rail!(Files, '5', 5, "Files in the rail"),
    window!(
        PreviousTab,
        Conversations,
        "Previous view in the rail",
        &[mac_ctrl(Key::PageUp)],
        &[C::win(Key::PageUp)]
    ),
    window!(
        NextTab,
        Conversations,
        "Next view in the rail",
        &[mac_ctrl(Key::PageDown)],
        &[C::win(Key::PageDown)]
    ),
    window!(
        More,
        Conversations,
        "Open the More menu",
        &[mac_ctrl(Ch('0'))],
        &[alt_digit(Ch('0')), row_key(0)]
    ),
    window!(
        Unreads,
        Conversations,
        "Unreads",
        &[C::cmd(Ch('a')).shift()],
        &[C::win(Ch('a')).shift()]
    ),
    window!(
        Threads,
        Conversations,
        "Threads",
        &[C::cmd(Ch('t')).shift()],
        &[C::win(Ch('t')).shift()]
    ),
    window!(
        NewMessage,
        Conversations,
        "New message",
        &[C::cmd(Ch('n'))],
        &[C::win(Ch('n'))]
    ),
    window!(
        BrowseChannels,
        Conversations,
        "Browse channels",
        &[C::cmd(Ch('l')).shift()],
        &[C::win(Ch('l')).shift()]
    ),
    window!(
        People,
        Conversations,
        "People and user groups",
        &[C::cmd(Ch('e')).shift()],
        &[C::win(Ch('e')).shift()]
    ),
    window!(
        Details,
        Conversations,
        "Conversation details",
        &[C::cmd(Ch('i')).shift()],
        &[C::win(Ch('i')).shift()]
    ),
    window!(
        PreviousConversation,
        Conversations,
        "Previous conversation",
        &[option(Key::Up)],
        &[option(Key::Up)]
    ),
    window!(
        NextConversation,
        Conversations,
        "Next conversation",
        &[option(Key::Down)],
        &[option(Key::Down)]
    ),
    window!(
        PreviousUnread,
        Conversations,
        "Previous unread conversation",
        &[option(Key::Up).shift()],
        &[option(Key::Up).shift()]
    ),
    window!(
        NextUnread,
        Conversations,
        "Next unread conversation",
        &[option(Key::Down).shift()],
        &[option(Key::Down).shift()]
    ),
    window!(
        Back,
        Conversations,
        "Back in history",
        &[C::cmd(Ch('['))],
        &[C::win(Ch('[')), option(Key::Left)]
    ),
    window!(
        Forward,
        Conversations,
        "Forward in history",
        &[C::cmd(Ch(']'))],
        &[C::win(Ch(']')), option(Key::Right)]
    ),
    window!(
        NewMessages,
        Conversations,
        "Jump to the new messages",
        &[C::cmd(Ch('j'))],
        &[C::win(Ch('j'))]
    ),
    in_box!(
        BoxAction::MarkRead,
        Conversations,
        "Mark the conversation as read",
        &[C::bare(Key::Esc)],
        &[C::bare(Key::Esc)]
    ),
    window!(
        UnreadSummary,
        Conversations,
        "Hear a summary of unread messages",
        &[C::cmd(Ch('s')).alt()],
        &[C::win(Ch('s')).alt()]
    ),
    window!(
        MarkAllRead,
        Conversations,
        "Mark all conversations as read",
        &[shift_esc()],
        &[shift_esc()]
    ),
    toolkit!(
        OpenWindowClick,
        Window,
        Conversations,
        "Open a conversation in its own window",
        &[C::cmd(Key::Click)],
        &[C::win(Key::Click)]
    ),
    toolkit!(
        FoldAllClick,
        Window,
        Conversations,
        "Fold or open all sidebar sections",
        &[option(Key::Click)],
        &[option(Key::Click)]
    ),
    toolkit!(
        MoveList,
        List,
        Conversations,
        "Move through the sidebar or the rail",
        &[
            C::bare(Key::Up),
            C::bare(Key::Down),
            C::bare(Key::Home),
            C::bare(Key::End)
        ],
        &[
            C::bare(Key::Up),
            C::bare(Key::Down),
            C::bare(Key::Home),
            C::bare(Key::End)
        ]
    ),
    toolkit!(
        FoldSection,
        List,
        Conversations,
        "Fold or open a sidebar section",
        &[C::bare(Key::Left), C::bare(Key::Right)],
        &[C::bare(Key::Left), C::bare(Key::Right)]
    ),
    window!(
        Upload,
        Messages,
        "Upload a file",
        &[C::cmd(Ch('o'))],
        &[C::win(Ch('o'))]
    ),
    window!(
        React,
        Messages,
        "React to the focused or newest message",
        &[
            C::cmd(Ch('\\')).shift(),
            C::cmd(Ch('|')).any_shift().layout(),
            C::cmd(Ch('`')).shift().layout(),
            C::cmd(Ch('~')).any_shift().layout(),
            C::cmd(Ch('#')).any_shift().layout()
        ],
        &[
            C::win(Ch('\\')).shift(),
            C::win(Ch('|')).any_shift().layout(),
            C::win(Ch('`')).shift().layout(),
            C::win(Ch('~')).any_shift().layout()
        ]
    ),
    // The keys of these two rows follow the Return setting: see `sections`.
    in_box!(
        BoxAction::Send,
        Messages,
        "Send message",
        &[C::cmd(Key::Enter)],
        &[C::win(Key::Enter)]
    ),
    toolkit!(
        Return,
        MessageBox,
        Messages,
        "Send message",
        &[C::bare(Key::Enter)],
        &[C::bare(Key::Enter)]
    ),
    toolkit!(
        NewLine,
        MessageBox,
        Messages,
        "New line",
        &[C::bare(Key::Enter).shift()],
        &[C::bare(Key::Enter).shift()]
    ),
    in_box!(
        BoxAction::Snippet,
        Messages,
        "Create a text snippet",
        &[C::cmd(Key::Enter).shift()],
        &[C::win(Key::Enter).shift()]
    ),
    in_box!(
        BoxAction::EditLast,
        Messages,
        "Edit your last message (empty box)",
        &[C::bare(Key::Up), C::cmd(Key::Up)],
        &[C::bare(Key::Up), C::win(Key::Up)]
    ),
    in_box!(
        BoxAction::FocusNewest,
        Messages,
        "Focus the newest message (empty box)",
        &[C::bare(Key::Up).shift()],
        &[C::bare(Key::Up).shift()]
    ),
    in_box!(
        BoxAction::TakeBack,
        Messages,
        "Take back the message just sent (empty box)",
        &[C::cmd(Ch('z'))],
        &[C::win(Ch('z'))]
    ),
    toolkit!(
        MoveFile,
        File,
        Messages,
        "Move an attached file (file focused)",
        &[option(Key::Left), option(Key::Right)],
        &[option(Key::Left), option(Key::Right)]
    ),
    toolkit!(
        StepPicture,
        Viewer,
        Messages,
        "Previous or next picture (large view, not zoomed)",
        &[C::bare(Key::Left), C::bare(Key::Right)],
        &[C::bare(Key::Left), C::bare(Key::Right)]
    ),
    message!(Previous, "Previous message", Key::Up),
    message!(Next, "Next message", Key::Down),
    message!(First, "First loaded message", Key::Home),
    message!(Last, "Newest message", Key::End),
    message!(PageUp, "A page up", Key::PageUp),
    message!(PageDown, "A page down", Key::PageDown),
    message!(PreviousDay, "Previous day", shift Key::PageUp),
    message!(NextDay, "Next day", shift Key::PageDown),
    message!(Leave, "Back to the message box", Key::Esc),
    message!(LeaveThread, "From a thread back to the channel", Key::Left),
    message!(Edit, "Edit your message", Ch('e')),
    message!(Delete, "Delete your message", Key::Backspace, Key::Delete),
    message!(React, "Add a reaction", Ch('r')),
    message!(OpenThread, "Open the thread", Ch('t'), Key::Right),
    message!(Forward, "Forward", Ch('f')),
    message!(Save, "Save for later", Ch('a')),
    message!(Pin, "Pin or unpin", Ch('p')),
    message!(Remind, "Remind me", Ch('m')),
    message!(MarkUnread, "Mark unread", Ch('u')),
    toolkit!(
        MarkUnreadClick,
        Window,
        Messages,
        "Mark unread from here",
        &[option(Key::Click)],
        &[option(Key::Click)]
    ),
    toolkit!(
        Bold,
        MessageBox,
        Formatting,
        "Bold",
        &[C::cmd(Ch('b'))],
        &[C::win(Ch('b'))]
    ),
    toolkit!(
        Italic,
        MessageBox,
        Formatting,
        "Italic",
        &[C::cmd(Ch('i'))],
        &[C::win(Ch('i'))]
    ),
    toolkit!(
        Underline,
        MessageBox,
        Formatting,
        "Underline",
        &[C::cmd(Ch('u'))],
        &[C::win(Ch('u'))]
    ),
    format_key!(Strike, "Strikethrough", C::format('x')),
    format_key!(Link, "Link", C::format('u')),
    // Shifted digits arrive as the digit or as the symbol on its key.
    format_key!(
        Ordered,
        "Numbered list",
        C::format('7'),
        C::format('&').layout()
    ),
    format_key!(
        Bullet,
        "Bulleted list",
        C::format('8'),
        C::format('*').layout()
    ),
    format_key!(Quote, "Quote", C::format('9'), C::format('(').layout()),
    format_key!(Code, "Code", C::format('c')),
    format_key!(CodeBlock, "Code block", C::format('c').alt()),
    format_key!(Markdown, "Apply markdown formatting", C::format('f')),
    toolkit!(
        Undo,
        MessageBox,
        Formatting,
        "Undo",
        &[C::cmd(Ch('z'))],
        &[C::win(Ch('z'))]
    ),
    toolkit!(
        Redo,
        MessageBox,
        Formatting,
        "Redo",
        &[C::cmd(Ch('z')).shift()],
        &[C::win(Ch('z')).shift()]
    ),
];
