//! The "Files and links" tab of the open conversation: in place of its messages and message box
//! (`ConvView::channel_files`). Also what the UI does when the tab comes and goes. A row does
//! what `file_actions` says.

use super::{
    Pane, Slot, State, empty,
    file_actions::{Listed, item_key, joined, row_with_actions},
    icons, messages, switcher,
    theme::*,
    views::files::{DOT, NEAR_END, file_row, more_error, row_key, row_look, under_buttons},
};
use rune::{El, FocusGroupAxis, GrowthSpec, ScrollSpec, Spring, TextStyle, Tx, col, el};
use slack_core::{
    ChannelFileRow, ChannelFilesView, ChannelTab, Command, LinkItem, ViewState, ViewStatus,
};
use std::borrow::Cow;

const LIST_KEY: &str = "channel-files-list";
const EMPTY: &str = "No files or links in this conversation yet";

/// What the UI keeps of the tab, per workspace.
#[derive(Default)]
pub(super) struct ChannelUi {
    /// The end of the rows the list last reported in sight.
    seen_end: usize,
    /// Cmd+J left the tab: the list scrolls to its divider once it shows.
    pub(super) to_divider: bool,
    /// The last error lines for the files and the links: they fold shut with their words.
    lines: [Option<&'static str>; 2],
}

impl State {
    /// The open conversation shows its files and links, not its messages.
    pub(super) fn files_tab(&self, pane: Pane) -> bool {
        self.conv(pane).channel_tab == ChannelTab::Files
    }

    /// A header tab, Cmd+J, or a press on the open conversation.
    pub(super) fn show_channel_tab(&mut self, pane: Pane, tab: ChannelTab) {
        self.conv_ui_mut(pane).pins_open = None;
        if self.conv(pane).channel_tab != tab {
            self.command(Command::SetChannelTab(tab));
        }
    }

    /// A press on conversation `id` in the sidebar.
    pub(super) fn sidebar_open(&mut self, id: &str) {
        // Its command does not pass `command`.
        self.leave_list();
        if self.view.selected.as_deref() == Some(id) {
            self.show_channel_tab(self.pane(Slot::Channel), ChannelTab::Messages);
        }
        self.open_channel(id);
    }

    /// The tab of the open conversation came or went since `before`.
    pub(super) fn channel_tab_taken(&mut self, before: &ViewState) {
        if before.selected != self.view.selected {
            self.open.channel_ui = ChannelUi::default();
            return;
        }
        if before.channel_tab == self.view.channel_tab {
            if let Some(f) = &self.view.channel_files {
                let [files, links] = self.open.channel_ui.lines;
                self.open.channel_ui.lines = [f.files_error.or(files), f.links_error.or(links)];
            }
            return;
        }
        if self.files_tab(self.pane(Slot::Channel)) {
            self.open.channel_ui = ChannelUi::default();
            self.open.msg_focus = None;
            self.ac.clear();
            // Hidden fields take no keys.
            if let Some(id) = self.pane_info(self.pane(Slot::Channel)).map(|p| p.id)
                && let Some(edit) = self.composers.get_mut(&id)
            {
                edit.focused = false;
            }
            if let Some(e) = self.editing.as_mut().filter(|e| !e.pane.is_thread()) {
                e.edit.focused = false;
            }
        } else {
            // Seen again: reported afresh.
            self.open.reported = None;
            let elsewhere = self.composers.values().any(|c| c.focused)
                || self.edit_focused()
                || self.search.field.focused
                || self.overlay_open()
                || self.view_shown();
            if !elsewhere {
                self.focus_composer(self.pane(Slot::Channel));
            }
        }
    }

    /// The first pages of the tab just arrived, or an error line came or went.
    pub fn channel_files_turned(&self, before: &ViewState) -> bool {
        let (Some(old), Some(new)) = (&before.channel_files, &self.view.channel_files) else {
            return false;
        };
        let lines = |f: &ChannelFilesView| (f.files_error.is_some(), f.links_error.is_some());
        lines(old) != lines(new)
            || (old.status == ViewStatus::Loading && new.status != ViewStatus::Loading)
    }

    /// Asks for the next rows when the end is near, or none came yet and there is more. Core
    /// drops a second ask while one runs.
    pub(super) fn channel_files_page_if_needed(&mut self, pane: Pane) {
        if self.taking_hidden || self.view_shown() {
            return;
        }
        let Some(files) = &self.conv(pane).channel_files else {
            return;
        };
        if files.status != ViewStatus::Ready || !files.more || files.loading_more {
            return;
        }
        if self.conv_ui(pane).channel_ui.seen_end + NEAR_END >= files.rows.len() {
            self.command(Command::LoadMoreChannelFiles);
        }
    }

    pub(super) fn channel_tab_poll(&mut self, tx: &mut Tx) {
        if self.open.channel_ui.to_divider && !self.files_tab(self.pane(Slot::Channel)) {
            self.open.channel_ui.to_divider = false;
            self.scroll_shown_to_divider(tx);
        }
    }
}

/// The tab, under the channel header.
pub(super) fn pane(s: &State, pane: Pane, t: &Theme) -> El {
    let tab = col().key("channel-files").w_full().h_full().min_h(0.0);
    let Some(files) = s.conv(pane).channel_files.as_deref() else {
        return tab;
    };
    // In the tree before it opens and with its words until it is shut, so the list glides.
    let failed = |i: usize, now: Option<&'static str>, slug: &str, retry| {
        let again = (!files.loading_more).then_some(Command::RetryChannelFiles);
        let line = now
            .or(s.conv_ui(pane).channel_ui.lines[i])
            .map(|msg| more_error(msg, "tab-lost-line", retry, again, t).py(SEARCH_RETRY_PAD_Y));
        let line = col().w_full().children(line);
        switcher::fold(format!("tab-{slug}-error"), now.is_some(), line)
    };
    let files_error = failed(0, files.files_error, "files", "tab-files-retry");
    let links_error = failed(1, files.links_error, "links", "tab-links-retry");
    let note = files.links_note.map(|n| {
        let line = secondary(n, t).key("tab-links-note");
        col()
            .w_full()
            .items_center()
            .py(SEARCH_RETRY_PAD_Y)
            .child(line)
    });
    let (id, content) = body(files, pane, t);
    let body = switcher::fade_through(id, content);
    tab.child(files_error)
        .child(links_error)
        .children(note)
        .child(body.w_full().grow(1.0).min_h(0.0))
}

fn secondary(copy: &str, t: &Theme) -> El {
    empty::line(copy, TextStyle::new(SECONDARY_FONT, 400.0), t.text_tertiary)
}

/// What the tab shows and its id: another id fades through.
fn body(files: &ChannelFilesView, pane: Pane, t: &Theme) -> (&'static str, El) {
    if files.rows.is_empty() {
        return match &files.status {
            ViewStatus::Loading => ("tab-loading", messages::placeholders(t)),
            ViewStatus::Error(msg) => (
                "tab-error",
                empty::failed(
                    "tab-error-line",
                    "tab-retry",
                    msg,
                    true,
                    Some(|s: &mut State| s.command(Command::RetryChannelFiles)),
                    t,
                ),
            ),
            ViewStatus::Ready => {
                let lost = files.files_error.is_some() || files.links_error.is_some();
                match () {
                    _ if files.more && !lost => ("tab-loading", messages::placeholders(t)),
                    // The error line above says why there is nothing.
                    _ if lost => ("tab-lost", col().w_full()),
                    _ => (
                        "tab-empty",
                        empty::block("tab-nothing").child(empty::line(
                            EMPTY,
                            TextStyle::new(BODY_FONT, 400.0),
                            t.text_tertiary,
                        )),
                    ),
                }
            }
        };
    }
    let footer = files.loading_more.then(|| {
        let line = secondary("Loading more…", t).key("tab-loading-more");
        col()
            .w_full()
            .items_center()
            .py(SEARCH_RETRY_PAD_Y)
            .child(line)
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
        .focus_group()
        .focus_group_axis(FocusGroupAxis::Vertical)
        .focus_group_wrap(false)
        .focus_group_memory(true)
        .growth(growth)
        .virtual_rows(
            files.rows.len(),
            FILE_ROW_H,
            move |s: &State, i| Cow::Owned(row_at(s, pane, i).map_or_else(String::new, key_of)),
            move |s: &State, i| match row_at(s, pane, i) {
                Some(ChannelFileRow::File(f)) => {
                    file_row(s, f, s.conv(pane).selected.as_deref(), &t)
                }
                Some(ChannelFileRow::Link(l)) => link_row(s, l, &t),
                None => el(),
            },
        )
        .on_visible_rows(move |s: &mut State, range| {
            s.conv_ui_mut(pane).channel_ui.seen_end = range.end;
            s.channel_files_page_if_needed(pane);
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

fn row_at(s: &State, pane: Pane, i: usize) -> Option<&ChannelFileRow> {
    s.conv(pane).channel_files.as_ref()?.rows.get(i)
}

fn link_key(l: &LinkItem) -> String {
    format!("link-row-{}-{}", l.ts, l.url)
}

/// The key of the virtual row.
fn key_of(row: &ChannelFileRow) -> String {
    item_key(&match row {
        ChannelFileRow::File(f) => row_key(f),
        ChannelFileRow::Link(l) => link_key(l),
    })
}

/// A link: its title over "host · sender · date".
fn link_row(s: &State, l: &LinkItem, t: &Theme) -> El {
    let key = link_key(l);
    let under = joined(&[&l.host, &l.sender, &l.date_label], DOT);
    let tile = (&icons::LINK_LINE, t.reaction_fill, t.text_tertiary);
    let kind = secondary("Link", t);
    let content = row_look(key.clone(), tile, l.title.clone(), under, t)
        .child(under_buttons(s, &key, kind).a11y_hidden());
    row_with_actions(s, Listed::Link(l), &key, FILE_ROW_H, content, t)
}
