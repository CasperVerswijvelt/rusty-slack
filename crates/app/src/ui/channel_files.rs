//! The "Files and links" tab of the open conversation: in place of its messages and message box
//! (`ViewState::channel_files`). Also what the UI does when the tab comes and goes. A row does
//! what `file_actions` says.

use super::{
    Pane, State, empty,
    file_actions::{Listed, row_with_actions},
    icons, messages, pane_info, switcher,
    theme::*,
    views::files::{file_row, more_error, row_look, under_buttons},
};
use rune::{El, GrowthSpec, ScrollSpec, Spring, TextStyle, Tx, col, el, text};
use slack_core::{
    ChannelFileRow, ChannelFilesView, ChannelTab, Command, LinkItem, ViewState, ViewStatus,
};
use std::borrow::Cow;

const LIST_KEY: &str = "channel-files-list";
/// The next rows are asked for this many rows before the end.
const NEAR_END: usize = 10;
const EMPTY: &str = "No files or links in this conversation yet";

/// What the UI keeps of the tab, per workspace.
#[derive(Default)]
pub(super) struct ChannelUi {
    /// The end of the rows the list last reported in sight.
    seen_end: usize,
    /// Cmd+J left the tab: the list scrolls to its divider once it shows.
    pub(super) to_divider: bool,
}

impl State {
    /// The open conversation shows its files and links, not its messages.
    pub(super) fn files_tab(&self) -> bool {
        self.view.channel_tab == ChannelTab::Files
    }

    /// A header tab, Cmd+J, or a press on the open conversation.
    pub(super) fn show_channel_tab(&mut self, tab: ChannelTab) {
        self.pins_open = None;
        if self.view.channel_tab != tab {
            self.command(Command::SetChannelTab(tab));
        }
    }

    /// A press on conversation `id` in the sidebar.
    pub(super) fn sidebar_open(&mut self, id: &str) {
        if self.view.selected.as_deref() == Some(id) {
            self.show_channel_tab(ChannelTab::Messages);
        }
        self.open_channel(id);
    }

    /// The tab of the open conversation came or went since `before`.
    pub(super) fn channel_tab_taken(&mut self, before: &ViewState) {
        if before.selected != self.view.selected {
            self.channel_ui = ChannelUi::default();
            return;
        }
        if before.channel_tab == self.view.channel_tab {
            return;
        }
        if self.files_tab() {
            self.channel_ui = ChannelUi::default();
            self.msg_focus = None;
            self.ac.clear();
            // Hidden fields take no keys.
            if let Some(id) = pane_info(&self.view, Pane::Channel).map(|p| p.id)
                && let Some(edit) = self.composers.get_mut(&id)
            {
                edit.focused = false;
            }
            if let Some(e) = self.editing.as_mut().filter(|e| e.pane == Pane::Channel) {
                e.edit.focused = false;
            }
        } else {
            // Seen again: reported afresh.
            self.reported = None;
            let elsewhere = self.composers.values().any(|c| c.focused)
                || self.edit_focused()
                || self.search.field.focused
                || self.overlay_open()
                || self.view_shown();
            if !elsewhere {
                self.focus_composer(Pane::Channel);
            }
        }
    }

    /// The first pages of the tab just arrived.
    pub(super) fn channel_files_loaded(&self, before: &ViewState) -> bool {
        let status = |v: &ViewState| v.channel_files.as_ref().map(|f| f.status.clone());
        status(before) == Some(ViewStatus::Loading)
            && status(&self.view).is_some_and(|s| s != ViewStatus::Loading)
    }

    /// Asks for the next rows when the end is near, or none came yet and there is more. Core
    /// drops a second ask while one runs.
    pub(super) fn channel_files_page_if_needed(&mut self) {
        if self.taking_hidden || self.view_shown() {
            return;
        }
        let Some(files) = &self.view.channel_files else {
            return;
        };
        if files.status != ViewStatus::Ready || !files.more || files.loading_more {
            return;
        }
        if self.channel_ui.seen_end + NEAR_END >= files.rows.len() {
            self.command(Command::LoadMoreChannelFiles);
        }
    }

    pub(super) fn channel_tab_poll(&mut self, tx: &mut Tx) {
        if self.channel_ui.to_divider && !self.files_tab() {
            self.channel_ui.to_divider = false;
            self.scroll_shown_to_divider(tx);
        }
    }
}

/// The tab, under the channel header.
pub(super) fn pane(s: &State, t: &Theme) -> El {
    let tab = col().key("channel-files").w_full().h_full().min_h(0.0);
    let Some(files) = s.view_state().channel_files.as_deref() else {
        return tab;
    };
    let failed = |msg: &'static str, key, retry| {
        more_error(msg, key, retry, Command::RetryChannelFiles, t).py(SEARCH_RETRY_PAD_Y)
    };
    let files_error = files
        .files_error
        .map(|m| failed(m, "tab-files-error", "tab-files-retry"));
    let links_error = files
        .links_error
        .map(|m| failed(m, "tab-links-error", "tab-links-retry"));
    let (id, content) = body(files, t);
    tab.children(files_error).children(links_error).child(
        switcher::fade_through(id, content)
            .w_full()
            .grow(1.0)
            .min_h(0.0),
    )
}

/// What the tab shows and its id: another id fades through.
fn body(files: &ChannelFilesView, t: &Theme) -> (&'static str, El) {
    let line = |key: &'static str, copy: &str| {
        empty::line(copy, TextStyle::new(SECONDARY_FONT, 400.0), t.text_tertiary).key(key)
    };
    let note = files.links_note.map(|n| line("tab-links-note", n));
    if files.rows.is_empty() {
        return match &files.status {
            ViewStatus::Loading => ("tab-loading", messages::placeholders(t)),
            ViewStatus::Error(msg) => (
                "tab-error",
                empty::block("tab-failed").child(more_error(
                    msg,
                    "tab-error-line",
                    "tab-retry",
                    Command::RetryChannelFiles,
                    t,
                )),
            ),
            ViewStatus::Ready => {
                let lost = files.files_error.is_some() || files.links_error.is_some();
                match () {
                    _ if files.more && !lost => ("tab-loading", messages::placeholders(t)),
                    // The error line above says why there is nothing.
                    _ if lost => ("tab-lost", col().w_full().children(note)),
                    _ => (
                        "tab-empty",
                        empty::block("tab-nothing")
                            .gap(SEARCH_HEADER_GAP)
                            .child(empty::line(
                                EMPTY,
                                TextStyle::new(BODY_FONT, 400.0),
                                t.text_tertiary,
                            ))
                            .children(note),
                    ),
                }
            }
        };
    }
    let footer = note
        .into_iter()
        .chain(
            files
                .loading_more
                .then(|| line("tab-loading-more", "Loading more")),
        )
        .map(|l| {
            col()
                .w_full()
                .items_center()
                .py(SEARCH_RETRY_PAD_Y)
                .child(l)
        });
    let t = *t;
    let growth = GrowthSpec {
        spring: Spring::NONE,
        ..GrowthSpec::default()
    };
    let rows = col()
        .key("channel-files-rows")
        .w_full()
        .pb(LIST_BOTTOM_PAD)
        .growth(growth)
        .virtual_rows(
            files.rows.len(),
            FILE_ROW_H,
            |s: &State, i| Cow::Owned(row_at(s, i).map_or_else(String::new, item_key)),
            move |s: &State, i| match row_at(s, i) {
                Some(ChannelFileRow::File(f)) => {
                    file_row(s, f, s.view_state().selected.as_deref(), &t)
                }
                Some(ChannelFileRow::Link(l)) => link_row(s, l, &t),
                None => el(),
            },
        )
        .on_visible_rows(|s: &mut State, range| {
            s.channel_ui.seen_end = range.end;
            s.channel_files_page_if_needed();
            false
        });
    let list = col()
        .key(LIST_KEY)
        .w_full()
        .grow(1.0)
        .scroll(ScrollSpec::default())
        .child(rows)
        .children(footer);
    // The fade re-keys its content: the scroller keeps its own key inside it.
    ("tab-rows", col().w_full().grow(1.0).min_h(0.0).child(list))
}

fn row_at(s: &State, i: usize) -> Option<&ChannelFileRow> {
    s.view_state().channel_files.as_ref()?.rows.get(i)
}

fn link_key(l: &LinkItem) -> String {
    format!("link-row-{}-{}", l.ts, l.url)
}

/// The key of the virtual row, as `row_with_actions` sets it.
fn item_key(row: &ChannelFileRow) -> String {
    match row {
        ChannelFileRow::File(f) => format!("file-row-{}-item", f.id),
        ChannelFileRow::Link(l) => format!("{}-item", link_key(l)),
    }
}

/// A link: its title over "host · sender · date".
fn link_row(s: &State, l: &LinkItem, t: &Theme) -> El {
    let key = link_key(l);
    let under = [&l.host, &l.sender, &l.date_label]
        .iter()
        .filter(|p| !p.is_empty())
        .map(|p| p.as_str())
        .collect::<Vec<_>>()
        .join(" \u{b7} ");
    let tile = (&icons::LINK_LINE, t.reaction_fill, t.text_tertiary);
    let kind = text("Link")
        .font(TextStyle::new(SECONDARY_FONT, 400.0))
        .color(t.text_tertiary);
    let content =
        row_look(key.clone(), tile, l.title.clone(), under, t).child(under_buttons(s, &key, kind));
    row_with_actions(s, Listed::Link(l), &key, FILE_ROW_H, content, t)
}
