//! The pane right of the channel, the split's inspector: a thread or a full profile, never both.
//! Its width, drag and open and close motion are the split's. This draws the frame both share,
//! fades one through to the other and closes whichever is there.

use super::{
    Slot, State, clickable::clickable, profile, switcher::fade_through_pane, theme::*, thread,
};
use rune::{
    El, IntoPressHandler, Key, KeyEvent, Mods, TextStyle, col, el, icon, row, spacer, text,
};
use slack_core::{Command, FullProfileView, ViewState};

/// Whether the view has something for the right pane.
pub(super) fn right_pane_open(v: &ViewState) -> bool {
    v.thread.is_some() || v.full_profile.is_some()
}

/// The profile the pane draws: the open one, or the one it is closing on.
pub(super) fn profile_shown(s: &State) -> Option<&FullProfileView> {
    let closing = s.profile_closing.as_ref();
    let view = s.view_state();
    view.full_profile
        .as_ref()
        .or_else(|| closing.filter(|_| view.thread.is_none()))
}

/// The pane's content.
pub(super) fn view(s: &State, t: &Theme) -> El {
    let (id, content) = match profile_shown(s) {
        Some(p) => ("side-profile", profile::pane(s, p, t)),
        None => ("side-thread", thread::view(s, s.pane(Slot::Thread), t)),
    };
    fade_through_pane(id, col().w_full().h_full().child(content))
        .w_full()
        .h_full()
}

/// The pane's title in bold, what it is about after it, its buttons ([`header_button`]) and
/// the rule under them, keyed `<prefix>-header`.
pub(super) fn header(
    prefix: &str,
    title: &'static str,
    about: Option<&str>,
    buttons: [Option<El>; 2],
    // "Show channel list", where this pane covers the messages' own header.
    first: Option<El>,
    t: &Theme,
) -> [El; 2] {
    let bar = row()
        .key(format!("{prefix}-header"))
        .w_full()
        .h(THREAD_HEADER_H)
        .px(THREAD_HEADER_PAD_X)
        .gap(z(8.0))
        .center_y()
        .children(first)
        .child(
            text(title)
                .font(TextStyle::new(THREAD_TITLE_FONT, 700.0))
                .color(t.text_strong),
        )
        .children(about.map(|words| {
            text(words.to_string())
                .font(TextStyle::new(THREAD_CHANNEL_FONT, 400.0))
                .color(t.text_secondary)
                .truncate()
        }))
        .child(spacer())
        .children(buttons.into_iter().flatten());
    [bar, el().w_full().h(THREAD_HEADER_RULE).fill(t.divider)]
}

/// A button of the pane's header.
pub(super) fn header_button<M>(
    key: &'static str,
    label: &'static str,
    glyph: &'static rune::Icon,
    act: impl IntoPressHandler<M>,
    t: &Theme,
) -> El {
    clickable(
        row()
            .key(key)
            .role("button")
            .label(label)
            .help(label)
            .size(THREAD_CLOSE_BUTTON, THREAD_CLOSE_BUTTON)
            .radius(TOOLBAR_BUTTON_RADIUS)
            .center()
            .child(icon(glyph, THREAD_CLOSE_GLYPH).color(t.toolbar_glyph)),
        t.hover_pane,
        Some(act),
    )
}

impl State {
    /// Whether the pane is open: a closed one still holds what it showed.
    #[cfg(feature = "test-support")]
    pub fn right_pane_is_open(&self) -> bool {
        self.open.thread_pane.is_open()
    }

    /// Closes the thread or the profile (Cmd+., a new search, a view over a covering pane).
    pub(super) fn close_right_pane(&mut self) -> bool {
        self.close_thread() || self.close_full_profile()
    }

    /// Closes the profile pane. Not under the edit dialog, which is about it.
    pub(super) fn close_full_profile(&mut self) -> bool {
        if self.view.full_profile.is_none() || self.profile_edit_shown().is_some() {
            return false;
        }
        self.command(Command::CloseFullProfile);
        true
    }

    /// Esc closes the profile pane, unless what has the keys has an Esc of its own.
    pub(super) fn esc_closes_profile(&mut self, ev: &KeyEvent) -> bool {
        let taken = ev.key != Key::Escape
            || ev.mods != Mods::NONE
            || self.overlay_open()
            || self.view.profile.is_some()
            || self.open.pins_open.is_some()
            || self.ac_open()
            || self.edit_focused()
            || self.scheduled_edit.is_some()
            || self.focused(self.pane(Slot::Channel)).is_some()
            || self.search.field.focused
            || self.new_msg.is_some()
            || (self.people.field.focused && !self.people.field.text.is_empty())
            || (self.dm_query.focused && !self.dm_query.text.is_empty())
            || self.files_text_to_clear();
        !taken && self.close_full_profile()
    }
}
