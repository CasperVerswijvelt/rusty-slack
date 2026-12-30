//! The channel browser (Cmd+Shift+L): a "Channels" modal with a search field, a "Create channel"
//! button, the filters ([`filters`]) and the team's channels, as `slack_core::Browser` ordered
//! and filtered them. A press or Enter opens a channel you are not in as a preview; only Join
//! joins (D14), Leave leaves. The create channel form and the Add channels menu
//! live here too. The modal shows at once and fades out over `Motion::SHORT`.
//!
//! Core owns what is open: a query makes the browser, a join closes it (`ViewState.browser` goes
//! `None`), and this module follows (`track_browser`).

mod filters;
pub(super) use filters::chooser;

use super::details::Confirm;
use super::edit_flow::Return;
use super::{
    State,
    clickable::{clickable, waiting},
    empty, filter_chips,
    form_modal::{self, Spec},
    icons, list_counts,
    menu::{Anchor, Item, Menu},
    message_row,
    modal::{self, Kind},
    motion::Motion,
    pick_list,
    switcher::fade_through,
    theme::*,
};
use rune::{
    Color, El, GrowthSpec, Key, KeyEvent, LiveRegion, Mods, ScrollSpec, Spring, TextEdit,
    TextStyle, Tx, col, edit_access_opt, el, icon, row, spacer, text, text_input,
};
use rune_kit::Placement;
use slack_core::{Browser, BrowserRow, CHANNEL_NAME_MAX, Command, ViewState, live_channel_name};
use std::borrow::Cow;
use std::sync::Arc;
use std::time::Duration;

/// Key of the search field: focused on open.
pub(super) const INPUT_KEY: &str = "browser-input";
/// Key of the scrolling list.
const LIST_KEY: &str = "browser-list";

// Derived, in plain points like the quick switcher (Slack's browser was not measured).
const W: f32 = 640.0;
const TOP: f32 = 48.0;
/// The modal is as tall as the window less this, up to `MAX_H`.
const WINDOW_GAP: f32 = 96.0;
const MAX_H: f32 = 720.0;
/// Space under the last row, so it does not touch the modal's edge.
const LIST_PAD_B: f32 = 12.0;
const ROW_H: f32 = 56.0;
/// A row's tint reaches this far past its content, which lines up with the title and the field.
const ROW_INSET: f32 = z(6.0);
const FIELD_H: f32 = 36.0;
const ROW_FONT: f32 = 15.0;
const META_FONT: f32 = 12.5;
const PLACEHOLDER_ROWS: usize = 5;

/// What the create form watches in core's state to know it is done.
pub(super) struct CreateWatch {
    /// Core published a create state (its refusal or busy flag) at least once.
    seen: bool,
    /// The open conversation when the form opened: a created channel opens, so a change of it
    /// also means success (views are coalesced, the busy state may never be seen).
    selected: Option<String>,
}

/// The open browser.
pub(super) struct BrowserUi {
    query: TextEdit,
    selected: usize,
    /// The field that had the focus: it gets it back on close.
    from: Return,
    /// Core has published the browser at least once: from then on a `None` means it closed.
    seen: bool,
}

impl BrowserUi {
    pub(super) fn from(&self) -> Return {
        self.from
    }

    /// The field takes the focus back from a dialog over the browser.
    pub(super) fn focus(&mut self) {
        self.query.focused = true;
    }
}

impl State {
    /// Cmd+Shift+L, the More menu and the Add channels menu: opens the browser with an empty,
    /// focused field. Core starts loading the list.
    pub(super) fn open_browser(&mut self, tx: &mut Tx) {
        let Some(from) = self.begin_modal() else {
            return;
        };
        self.browser = Some(BrowserUi {
            query: TextEdit::default(),
            selected: 0,
            from,
            seen: false,
        });
        self.list_opened = tx.clock();
        self.command(Command::BrowseChannels {
            query: String::new(),
        });
        tx.focus(INPUT_KEY, true);
    }

    /// Closes the browser; the focus goes back to the composer it came from.
    fn close_browser(&mut self) {
        if let Some(b) = self.browser.take() {
            self.command(Command::CloseBrowser);
            self.restore_focus(b.from);
        }
    }

    /// Follows core: a join or an opened row closed the browser.
    pub(super) fn track_browser(&mut self) {
        let shown = self.view.browser.is_some();
        let Some(b) = self.browser.as_mut() else {
            return;
        };
        if shown {
            b.seen = true;
        } else if b.seen {
            let from = b.from;
            self.browser = None;
            self.restore_focus(from);
        }
    }

    /// Says how reading on went. When the notice goes with the whole list read, a focused
    /// button hands the focus to the search field. `before` is the view before this one.
    pub(super) fn browser_more_taken(&mut self, before: &ViewState, tx: &mut Tx) {
        let (Some(was), Some(now)) = (before.browser.as_deref(), self.view.browser.as_deref())
        else {
            return;
        };
        let same = was.query == now.query && was.choices == now.choices;
        if !same || !was.partial {
            return;
        }
        let failed = now.more_error.is_some() && was.more_error != now.more_error;
        if !(failed || !now.partial || was.loading_more && !now.loading_more) {
            return;
        }
        let said = now.more_error.as_ref().unwrap_or(&now.count);
        tx.announce(said.clone(), LiveRegion::Polite);
        if !now.partial && tx.focused() == Some("browser-more") {
            tx.focus(INPUT_KEY, false);
        }
    }

    /// The pointer moved over row `i`: it takes the selection from the keyboard.
    fn browser_hover(&mut self, i: usize) {
        if let Some(b) = &mut self.browser {
            b.selected = i;
        }
    }

    /// The pointer moved over row `i`. The focused button of another row is about to fade out,
    /// and Rune would give its focus to the dialog's first stop: the search field takes it.
    fn browser_pointed(&mut self, i: usize, tx: &mut Tx) {
        let button = |k: &str| k.starts_with("browse-join-") || k.starts_with("browse-leave-");
        if self.browser.as_ref().is_some_and(|b| b.selected != i)
            && tx.focused().is_some_and(button)
        {
            tx.focus(INPUT_KEY, tx.focus_visible());
        }
        self.browser_hover(i);
    }

    /// What the list shows: another id fades through. Loading until the first answer.
    pub(super) fn browser_list_id(&self) -> Option<&'static str> {
        self.browser.as_ref()?;
        let rows = self.browser_rows();
        Some(match self.view.browser.as_deref() {
            Some(v) if v.error.is_some() => "error",
            Some(v) if rows.is_empty() && !v.loading => "empty",
            Some(_) if !rows.is_empty() => "rows",
            _ => "loading",
        })
    }

    fn browser_rows(&self) -> &[BrowserRow] {
        self.view.browser.as_ref().map_or(&[], |b| &b.rows)
    }

    fn browser_query(&self) -> String {
        self.browser
            .as_ref()
            .map_or(String::new(), |b| b.query.text.clone())
    }

    pub(super) fn browser_listed(&self) -> Option<(usize, bool)> {
        let query = &self.browser.as_ref()?.query;
        if !query.focused {
            return None;
        }
        let Some(v) = self.view.browser.as_deref() else {
            return Some((0, true));
        };
        let pending = v.loading || v.query != query.text;
        v.error.is_none().then_some((v.rows.len(), pending))
    }

    /// Up or Down: moves the selection, wrapping, and keeps the row in view.
    fn browser_move(&mut self, down: bool, tx: &mut Tx) {
        let rows = self.browser_rows();
        let n = rows.len();
        if n == 0 {
            return;
        }
        let at = self.browser.as_ref().map_or(0, |b| b.selected).min(n - 1);
        let next = if down { (at + 1) % n } else { (at + n - 1) % n };
        let id = rows[next].id.clone();
        if let Some(b) = &mut self.browser {
            b.selected = next;
        }
        tx.scroll_into_view(format!("browse-{id}"));
    }

    /// Enter: picks the selected row.
    fn browser_enter(&mut self) {
        let at = self.browser.as_ref().map_or(0, |b| b.selected);
        let rows = self.browser_rows();
        if let Some(r) = rows.get(at.min(rows.len().saturating_sub(1))) {
            let channel = r.id.clone();
            self.browser_pick(channel);
        }
    }

    /// A press on a row opens its channel, one you are not in as a preview, and never joins,
    /// whatever the row was drawn as. The browser and its focus stay until core shows it.
    fn browser_pick(&mut self, channel: String) {
        self.command(Command::OpenLinked {
            channel,
            ts: None,
            thread_ts: None,
        });
    }

    /// The query changed: asks core for the new rows, the first one selected and at the top.
    fn browser_query_changed(&mut self, tx: &mut Tx) {
        if let Some(b) = &mut self.browser {
            b.selected = 0;
        }
        tx.scroll_to_y(LIST_KEY, 0.0);
        let query = self.browser_query();
        self.command(Command::BrowseChannels { query });
    }

    /// The Create channel button: the browser makes way for the form.
    fn browser_create(&mut self, tx: &mut Tx) {
        if self.browser.take().is_some() {
            self.command(Command::CloseBrowser);
        }
        self.open_create_channel(tx);
    }

    /// The Create a channel form (D18): the name shows as Slack will take it, Make private is the
    /// toggle. Core's `create_channel` state drives its error and busy state (`track_create`).
    pub(super) fn open_create_channel(&mut self, tx: &mut Tx) {
        let spec = Spec {
            title: "Create a channel".into(),
            label: "Name".into(),
            placeholder: "e.g. plan-budget".into(),
            primary: "Create".into(),
            toggle: Some("Make private".into()),
            toggle_note: Some("Only specific people can view and join".into()),
            live: Some(live_channel_name),
            hash: true,
            max_chars: Some(CHANNEL_NAME_MAX),
            ..Spec::default()
        };
        let submit: form_modal::Submit = Arc::new(|s, _, name, private| {
            s.command(Command::CreateChannel { name, private });
        });
        self.open_form(spec, submit, tx);
        if self.form.is_some() {
            self.creating = Some(CreateWatch {
                seen: false,
                selected: self.view.selected.clone(),
            });
        }
    }

    /// Follows core's create state: its refusal shows under the field, a create in flight
    /// disables the button, and a cleared state after a success closes the form.
    pub(super) fn track_create(&mut self) {
        let Some(w) = self.creating.as_ref() else {
            return;
        };
        let (seen, opened_on) = (w.seen, w.selected.clone());
        match self.view.create_channel.clone() {
            Some(c) => {
                if let Some(w) = self.creating.as_mut() {
                    w.seen = true;
                }
                self.set_form_error(c.error);
                self.set_form_busy(c.busy);
            }
            None if seen || opened_on != self.view.selected => {
                // Core closed it: nothing left to tell it, and the new channel is shown.
                self.dialog_leads_away();
                self.creating = None;
                self.close_form();
            }
            None => {}
        }
    }

    /// The Add channels row: Create a new channel, Browse channels.
    pub(super) fn open_add_channels_menu(&mut self) {
        let items = vec![
            Item::new("add-channels-create", "Create channel")
                .on(|s, tx| s.open_create_channel(tx)),
            Item::new("add-channels-browse", "Browse channels").on(|s, tx| s.open_browser(tx)),
        ];
        let anchor = Anchor::Element {
            key: ADD_CHANNELS_KEY.into(),
            placement: Placement::BottomStart,
            gap: z(2.0),
        };
        self.open_menu(Menu::new("add-channels-menu", anchor, items).target(ADD_CHANNELS_KEY));
    }
}

/// Key of the sidebar's Add channels row, which its menu is about.
pub(super) const ADD_CHANNELS_KEY: &str = "add-channels";

/// The modal and its scrim, while open.
pub(super) fn view(s: &State, t: &Theme, window_h: f32) -> Option<El> {
    let b = s.browser.as_ref()?;
    let title = row()
        .w_full()
        .center_y()
        .child(
            text("Channels")
                .role("heading")
                .font(TextStyle::new(MODAL_TITLE_FONT, 900.0))
                .color(t.text_strong),
        )
        .child(spacer())
        .child(
            clickable(
                row()
                    .key("browser-close")
                    .role("button")
                    .label("Close")
                    .help("Close")
                    .size(THREAD_CLOSE_BUTTON, THREAD_CLOSE_BUTTON)
                    .radius(TOOLBAR_BUTTON_RADIUS)
                    .center()
                    .child(icon(&icons::CLOSE_16, THREAD_CLOSE_GLYPH).color(t.toolbar_glyph)),
                t.hover_pane,
                Some(|s: &mut State| s.close_browser()),
            )
            // The field keeps the focus a modal gives its first control.
            .keyboard_focus_only(),
        );
    let field = text_input(&b.query, TextStyle::new(ROW_FONT, 400.0))
        .key(INPUT_KEY)
        .grow(1.0)
        .color(t.text_body)
        .placeholder("Search for channels", t.text_tertiary)
        .no_focus_ring()
        .label("Search for channels")
        .on_edit_opt(edit_access_opt(|s: &mut State| {
            s.browser.as_mut().map(|b| &mut b.query)
        }))
        .on_key_preview(|s: &mut State, ev: &KeyEvent, tx: &mut Tx| {
            if ev.mods != Mods::NONE {
                return false;
            }
            match ev.key {
                Key::Down => s.browser_move(true, tx),
                Key::Up => s.browser_move(false, tx),
                Key::Escape => s.close_browser(),
                _ => return false,
            }
            true
        })
        .on_submit(|s: &mut State, _: &mut Tx| s.browser_enter());
    let field = list_counts::counted(field, |s, tx| s.browser_query_changed(tx));
    let search = row()
        .grow(1.0)
        .h(FIELD_H)
        .px(z(10.0))
        .gap(z(8.0))
        .radius(MODAL_BUTTON_RADIUS)
        .border(z(0.8), t.composer_border)
        .center_y()
        .focus_visible_within_ring(z(0.8), 0.0, t.focus_ring)
        .child(icon(&icons::SEARCH_16, 15.0).color(t.text_tertiary))
        .child(field);
    let create = modal::button(
        "browser-create",
        "Create channel",
        Kind::Outline,
        modal::MEDIUM,
        t,
        |s: &mut State, tx: &mut Tx| s.browser_create(tx),
    );
    let tools = row()
        .w_full()
        .gap(MODAL_BUTTON_GAP)
        .center_y()
        .child(search)
        .child(create);
    let browser = s.view.browser.as_deref();
    let rows = s.browser_rows();
    let list = match browser {
        Some(v) if v.error.is_some() => error_state(v.error.as_deref().unwrap_or_default(), s, t),
        Some(v) if rows.is_empty() && !v.loading => empty_state(v, t),
        Some(_) if !rows.is_empty() => channel_list(rows.len(), t),
        _ => placeholders(t),
    };
    let list = col()
        .key(LIST_KEY)
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .child(
            fade_through(
                s.browser_list_id().unwrap_or("loading"),
                col()
                    .w_full()
                    .px(MODAL_PAD_X - ROW_INSET)
                    .pb(LIST_PAD_B)
                    .child(list),
            )
            .w_full(),
        );
    let mut surface = col()
        .key("channel-browser")
        .role("dialog")
        .label("Channels")
        .w(W)
        .h((window_h - WINDOW_GAP).min(MAX_H))
        .radius(MODAL_RADIUS)
        .fill(t.pane_bg)
        .border(z(0.8), t.popup_ring)
        .shadow(18.0, 48.0, t.modal_shadow)
        .child(
            col()
                .w_full()
                .px(MODAL_PAD_X)
                .pt(MODAL_TITLE_TOP)
                .pb(12.0)
                .gap(z(14.0))
                .child(title)
                .child(tools)
                .child(filters::filter_row(s, t)),
        )
        .child(hairline(t.divider).w_full())
        .child(list);
    if let Some(v) = browser.filter(|v| v.partial && !v.loading && v.error.is_none()) {
        surface = surface
            .child(hairline(t.divider).w_full())
            .child(partial_notice(v, t));
    }
    Some(modal::layer(
        "channel-browser-scrim",
        Some(TOP),
        true,
        t,
        surface,
        |s| s.close_browser(),
    ))
}

/// Under a list shown in part: what is missing, or why it could not be read, and the button
/// that reads on. While it reads, the button keeps its place and the focus.
fn partial_notice(v: &Browser, t: &Theme) -> El {
    let words = v.more_error.clone().unwrap_or_else(|| PARTIAL_NOTE.into());
    let label = match &v.more_error {
        _ if v.loading_more => "Loading\u{2026}",
        Some(_) => "Try again",
        None => "Load more",
    };
    let more = |s: &mut State, _: &mut Tx| s.command(Command::BrowseMore);
    let button = modal::button_opt(
        "browser-more",
        label,
        Kind::Outline,
        modal::SMALL,
        t,
        (!v.loading_more).then_some(more),
    );
    let button = match v.loading_more {
        true => waiting(button.disabled(false)),
        false => button,
    };
    row()
        .key("browser-partial")
        .w_full()
        .px(MODAL_PAD_X)
        .py(z(10.0))
        .gap(MODAL_BUTTON_GAP)
        .center_y()
        .child(
            col().grow(1.0).min_w(0.0).child(
                text(words)
                    .font(TextStyle::new(META_FONT, 400.0))
                    .color(t.text_tertiary),
            ),
        )
        .child(button)
}

/// What the browser (and the Channels tab of a search) says when only part of the list loaded.
pub(super) const PARTIAL_NOTE: &str =
    "Showing part of the channel list. Some channels may be missing.";

/// A channel's name line and its meta line (joined mark, members, topic). The search results
/// reuse it.
pub(super) fn channel_info(r: &BrowserRow, t: &Theme) -> El {
    let glyph = if r.private {
        icon(&icons::LOCK_14, 14.0).color(t.text_strong)
    } else {
        text("#")
            .font(TextStyle::new(ROW_FONT, 400.0))
            .color(t.text_strong)
    };
    let head = row().gap(z(6.0)).center_y().child(glyph).child(
        text(r.name.clone())
            .font(TextStyle::new(ROW_FONT, 700.0))
            .color(t.text_strong)
            .truncate(),
    );
    // Second line: "✓ Joined · 64 members · topic", the joined mark first and green.
    let archived = if r.archived { "Archived" } else { "" };
    let meta = [archived, r.members.as_str(), r.topic.as_str()]
        .into_iter()
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join(" \u{b7} ");
    let meta_font = TextStyle::new(META_FONT, 400.0);
    let mut second = row().min_w(0.0).gap(z(3.0)).center_y();
    if r.joined {
        second = second
            .child(
                row()
                    .key(format!("browse-joined-{}", r.id))
                    .gap(z(3.0))
                    .center_y()
                    .child(icon(&icons::CHECK, 11.0).color(t.success_text))
                    .child(text("Joined").font(meta_font).color(t.success_text)),
            )
            .children(
                (!meta.is_empty()).then(|| text("\u{b7}").font(meta_font).color(t.text_secondary)),
            );
    }
    if !meta.is_empty() {
        second = second.child(
            text(meta.clone())
                .font(meta_font)
                .color(t.text_secondary)
                .truncate(),
        );
    }
    let mut info = col().grow(1.0).min_w(0.0).gap(z(3.0)).child(head);
    if r.joined || !meta.is_empty() {
        info = info.child(second);
    }
    info
}

/// The `len` rows of the open browser, built only as they come into view. The list stays mounted
/// across queries, so a surviving row glides to its new place. No scroll anchoring: Rune would
/// otherwise hold that row where it was, under the top.
fn channel_list(len: usize, t: &Theme) -> El {
    let t = *t;
    // As the message list: Rune wants a growth stack under a virtual list.
    let growth = GrowthSpec {
        spring: Spring::NONE,
        ..GrowthSpec::default()
    };
    col()
        .key("browser-rows")
        .w_full()
        .growth(growth)
        .no_scroll_anchor()
        .virtual_rows(
            len,
            ROW_H,
            |s: &State, i| match s.browser_rows().get(i) {
                Some(r) => Cow::Owned(format!("browse-{}", r.id)),
                None => Cow::Borrowed(""),
            },
            move |s: &State, i| match s.browser_rows().get(i) {
                Some(r) => {
                    let browser = s.browser.as_ref();
                    let selected = browser.map_or(0, |b| b.selected);
                    let last = s.browser_rows().len() - 1;
                    let focused = browser.is_some_and(|b| b.query.focused);
                    channel_row(i, r, (i == selected.min(last), focused), &t)
                }
                None => el(),
            },
        )
}

fn channel_row(i: usize, r: &BrowserRow, (selected, field_focused): (bool, bool), t: &Theme) -> El {
    let info = channel_info(r, t);
    let id = r.id.clone();
    let button = if r.archived {
        None
    } else if r.joined {
        let (id, name, private) = (id.clone(), r.name.clone(), r.private);
        Some(
            modal::button(
                &format!("browse-leave-{}", r.id),
                "Leave",
                Kind::Outline,
                modal::SMALL,
                t,
                move |s: &mut State, tx: &mut Tx| match private {
                    true => s.ask_alone(Confirm::Leave, &id, &name, tx),
                    false => s.command(Command::Leave {
                        channel: id.clone(),
                    }),
                },
            )
            .label(r.action_label("Leave")),
        )
    } else {
        let id = id.clone();
        Some(
            modal::button(
                &format!("browse-join-{}", r.id),
                "Join",
                Kind::Primary,
                modal::SMALL,
                t,
                move |s: &mut State, _: &mut Tx| {
                    s.command(Command::Join {
                        channel: id.clone(),
                    })
                },
            )
            .label(r.action_label("Join")),
        )
    };
    // One highlighted row, by keyboard or pointer: only it shows its button. Tab onto a row or
    // its button takes the highlight along, so Enter never presses what is not seen. The others
    // keep the slot (the text wraps the same on every row) and fade it in when they get the row.
    let button = button.map(|b| {
        row()
            .opacity(if selected { 1.0 } else { 0.0 })
            .opacity_motion(Motion::fade(Motion::SHORT, Duration::ZERO))
            .child(
                b.on_focus_change(move |s: &mut State, on: bool, _: &mut Tx| {
                    if on {
                        s.browser_hover(i);
                    }
                }),
            )
    });
    let mut line = row()
        .key(format!("browse-{}", r.id))
        .role("button")
        .label(r.a11y_label())
        .on_focus_change(move |s: &mut State, on: bool, _: &mut Tx| {
            if on {
                s.browser_hover(i);
            }
        })
        .w_full()
        .h(ROW_H)
        .px(ROW_INSET)
        .gap(z(12.0))
        .radius(MODAL_BUTTON_RADIUS)
        .center_y()
        .child(info.a11y_hidden())
        .children(button)
        // Only a moving pointer chooses a row: a still one under changing rows does not.
        .on_pointer_move_local(move |s: &mut State, _, tx: &mut Tx| s.browser_pointed(i, tx));
    line = pick_list::active_option(line, selected, field_focused);
    if selected {
        line = line.fill(t.hover_pane);
    }
    // A reader is on the row while the field keeps the keys: the bar shows it.
    if selected && field_focused {
        line = message_row::keyed(line, false, t.focus_ring);
    }
    // The hover tint is the selection's fill: the pointer moves the selection.
    clickable(
        line,
        Color::TRANSPARENT,
        Some(move |s: &mut State| s.browser_pick(id.clone())),
    )
}

fn placeholders(t: &Theme) -> El {
    col()
        .key("browser-loading")
        .w_full()
        .children((0..PLACEHOLDER_ROWS).map(|i| {
            row().w_full().h(ROW_H).px(ROW_INSET).center_y().child(
                col()
                    .gap(z(8.0))
                    .child(
                        el().w(z(110.0 + 30.0 * (i % 3) as f32))
                            .h(z(10.0))
                            .radius(z(4.0))
                            .fill(t.badge_bg)
                            .opacity(0.3),
                    )
                    .child(
                        el().w(z(220.0 + 40.0 * (i % 2) as f32))
                            .h(z(8.0))
                            .radius(z(4.0))
                            .fill(t.badge_bg)
                            .opacity(0.2),
                    ),
            )
        }))
}

fn empty_state(v: &Browser, t: &Theme) -> El {
    let block = empty::block("browser-empty")
        .grow(0.0)
        .h(ROW_H * 2.0)
        .pt(z(20.0))
        .gap(z(12.0))
        .child(empty::line(
            v.empty.clone(),
            TextStyle::new(ROW_FONT, 400.0),
            t.text_tertiary,
        ));
    if !v.choices.filtered() {
        return block;
    }
    block.child(filter_chips::clear_button(
        "browser-clear",
        |s: &mut State, tx: &mut Tx| s.browse_clear_filters(tx),
        t,
    ))
}

fn error_state(error: &str, s: &State, t: &Theme) -> El {
    let query = s.browser_query();
    let again = move |s: &mut State| {
        s.command(Command::BrowseChannels {
            query: query.clone(),
        })
    };
    let (key, retry) = ("browser-error", "browser-retry");
    empty::failed(key, retry, error, true, Some(again), t)
        .grow(0.0)
        .h(ROW_H * 3.0)
}
