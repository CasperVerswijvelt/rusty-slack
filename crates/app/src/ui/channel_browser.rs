//! The channel browser (Cmd+Shift+L): a "Channels" modal with a search field, a "Create channel"
//! button and the team's public channels, as `slack_core::Browser` ordered and filtered them.
//! Enter or Join joins (D14), Leave leaves. The create channel form and the Add channels menu
//! live here too. The modal shows at once and fades out over `Motion::SHORT`.
//!
//! Core owns what is open: a query makes the browser, a join closes it (`ViewState.browser` goes
//! `None`), and this module follows (`track_browser`).

use super::{
    Pane, State,
    clickable::clickable,
    form_modal::{self, Spec},
    icons,
    menu::{Anchor, Item, Menu},
    modal::{self, Kind},
    motion::Motion,
    switcher::appear_now,
    theme::*,
};
use rune::{
    Color, El, Key, KeyEvent, Mods, ScrollSpec, TextEdit, TextStyle, Tx, col, edit_access_opt, el,
    icon, row, spacer, text, text_input,
};
use rune_kit::Placement;
use slack_core::{BrowserRow, Command, live_channel_name};
use std::sync::Arc;
use std::time::Duration;

/// Key of the search field: focused on open.
pub(super) const INPUT_KEY: &str = "browser-input";

// Derived, in plain points like the quick switcher (Slack's browser was not measured).
const W: f32 = 640.0;
const TOP: f32 = 72.0;
const LIST_H: f32 = 380.0;
const ROW_H: f32 = 56.0;
const PAD: f32 = 20.0;
const FIELD_H: f32 = 34.0;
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
    /// The pane whose composer had the focus: it gets it back on close.
    from: Pane,
    /// Core has published the browser at least once: from then on a `None` means it closed.
    seen: bool,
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
        self.command(Command::BrowseChannels {
            query: String::new(),
        });
        tx.focus(INPUT_KEY, true);
    }

    /// Closes the browser; the focus goes back to the composer it came from.
    fn close_browser(&mut self) {
        if let Some(b) = self.browser.take() {
            self.command(Command::CloseBrowser);
            self.focus_composer(b.from);
        }
    }

    /// Follows core: a join closed the browser (the opened channel has the focus already).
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
            self.focus_composer(from);
        }
    }

    fn browser_rows(&self) -> &[BrowserRow] {
        self.view.browser.as_ref().map_or(&[], |b| &b.rows)
    }

    fn browser_query(&self) -> String {
        self.browser
            .as_ref()
            .map_or(String::new(), |b| b.query.text.clone())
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

    /// Enter: joins the selected row (a joined one just opens).
    fn browser_enter(&mut self) {
        let at = self.browser.as_ref().map_or(0, |b| b.selected);
        let rows = self.browser_rows();
        if let Some(r) = rows.get(at.min(rows.len().saturating_sub(1))) {
            let channel = r.id.clone();
            self.command(Command::Join { channel });
        }
    }

    /// The query changed: asks core for the new rows, the first one selected.
    fn browser_query_changed(&mut self) {
        if let Some(b) = &mut self.browser {
            b.selected = 0;
        }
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
                // Core closed it: nothing left to tell it.
                self.creating = None;
                self.close_form();
            }
            None => {}
        }
    }

    /// The Add channels row: Create a new channel, Browse channels.
    pub(super) fn open_add_channels_menu(&mut self) {
        let items = vec![
            Item::new("add-channels-create", "Create a new channel")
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
pub(super) fn view(s: &State, t: &Theme) -> Option<El> {
    let b = s.browser.as_ref()?;
    let title = row()
        .w_full()
        .center_y()
        .child(
            text("Channels")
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
                    .size(THREAD_CLOSE_BUTTON, THREAD_CLOSE_BUTTON)
                    .radius(TOOLBAR_BUTTON_RADIUS)
                    .center()
                    .child(icon(&icons::CLOSE, THREAD_CLOSE_GLYPH).color(t.toolbar_glyph)),
                t.hover_pane,
                Some(|s: &mut State| s.close_browser()),
            )
            // The field keeps the focus a modal gives its first control.
            .focusable(false),
        );
    let field = text_input(&b.query, TextStyle::new(MODAL_BODY_FONT + z(3.0), 400.0))
        .key(INPUT_KEY)
        .grow(1.0)
        .color(t.text_body)
        .placeholder("Search for channels", t.text_tertiary)
        .no_focus_ring()
        .label("Search for channels")
        .on_edit_opt(edit_access_opt(|s: &mut State| {
            s.browser.as_mut().map(|b| &mut b.query)
        }))
        .on_input_change(|s: &mut State, _: &mut Tx| s.browser_query_changed())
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
    let search = row()
        .grow(1.0)
        .h(FIELD_H)
        .px(z(10.0))
        .gap(z(8.0))
        .radius(MODAL_BUTTON_RADIUS)
        .border(z(0.8), t.composer_border)
        .center_y()
        .child(icon(&icons::SEARCH, 15.0).color(t.text_tertiary))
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
    let selected = b.selected;
    let browser = s.view.browser.as_deref();
    let rows = s.browser_rows();
    let list = match browser {
        Some(v) if v.error.is_some() => error_state(v.error.as_deref().unwrap_or_default(), s, t),
        Some(v) if rows.is_empty() && !v.loading => empty_state(&v.query, t),
        Some(_) if !rows.is_empty() => col().w_full().children(
            rows.iter()
                .enumerate()
                .map(|(i, r)| channel_row(r, i == selected.min(rows.len() - 1), t)),
        ),
        _ => placeholders(t),
    };
    let list = col()
        .key("browser-list")
        .w_full()
        .h(LIST_H)
        .scroll(ScrollSpec::default())
        .child(list);
    let mut surface = col()
        .key("channel-browser")
        .role("dialog")
        .label("Channels")
        .w(W)
        .radius(MODAL_RADIUS)
        .fill(t.pane_bg)
        .border(z(0.8), t.popup_ring)
        .shadow(18.0, 48.0, t.modal_shadow)
        .child(
            col()
                .w_full()
                .px(PAD)
                .pt(PAD * 0.8)
                .pb(PAD * 0.6)
                .gap(z(14.0))
                .child(title)
                .child(tools),
        )
        .child(el().w_full().h(HAIRLINE).fill(t.divider))
        .child(list);
    if browser.is_some_and(|v| v.partial && !rows.is_empty()) {
        surface = surface
            .child(el().w_full().h(HAIRLINE).fill(t.divider))
            .child(
                row()
                    .key("browser-partial")
                    .w_full()
                    .px(PAD)
                    .py(z(10.0))
                    .child(
                        text("Showing part of the channel list. Some channels may be missing.")
                            .font(TextStyle::new(META_FONT, 400.0))
                            .color(t.text_tertiary),
                    ),
            );
    }
    // Esc and a press outside close it.
    let surface = surface.modal(true, |s: &mut State| s.close_browser());
    let layer = col()
        .key("channel-browser-scrim")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .items_center()
        .pt(TOP)
        .fill(t.scrim)
        .child(surface);
    Some(appear_now(layer))
}

fn channel_row(r: &BrowserRow, selected: bool, t: &Theme) -> El {
    let glyph = if r.private {
        icon(&icons::LOCK, 14.0).color(t.text_strong)
    } else {
        text("#")
            .font(TextStyle::new(ROW_FONT, 400.0))
            .color(t.text_strong)
    };
    let mut head = row().gap(z(6.0)).center_y().child(glyph).child(
        text(r.name.clone())
            .font(TextStyle::new(ROW_FONT, 700.0))
            .color(t.text_strong)
            .truncate(),
    );
    if r.joined {
        head = head.child(
            row()
                .key(format!("browse-joined-{}", r.id))
                .gap(z(3.0))
                .center_y()
                .pl(z(6.0))
                .child(icon(&icons::CHECK, 11.0).color(t.primary_bg))
                .child(
                    text("Joined")
                        .font(TextStyle::new(META_FONT - 1.0, 400.0))
                        .color(t.primary_bg),
                ),
        );
    }
    let meta = [r.members.as_str(), r.topic.as_str()]
        .into_iter()
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join(" \u{b7} ");
    let mut info = col().grow(1.0).min_w(0.0).gap(z(3.0)).child(head);
    if !meta.is_empty() {
        info = info.child(
            text(meta)
                .font(TextStyle::new(META_FONT, 400.0))
                .color(t.text_secondary)
                .truncate(),
        );
    }
    let id = r.id.clone();
    let button = if r.joined {
        let id = id.clone();
        modal::button(
            &format!("browse-leave-{}", r.id),
            "Leave",
            Kind::Outline,
            modal::SMALL,
            t,
            move |s: &mut State, _: &mut Tx| {
                s.command(Command::Leave {
                    channel: id.clone(),
                })
            },
        )
    } else {
        let id = id.clone();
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
    };
    // The button shows on hover and on the keyboard selection.
    let button = if selected {
        row().child(button)
    } else {
        row()
            .group_opacity(0.0, 1.0)
            .group_motion(
                Motion::fade(Motion::INSTANT, Duration::ZERO),
                Motion::fade(Motion::SHORT, Duration::ZERO),
            )
            .child(button)
    };
    let mut line = row()
        .hover_group_pointer()
        .key(format!("browse-{}", r.id))
        .role("button")
        .label(r.name.clone())
        .w_full()
        .h(ROW_H)
        .px(PAD - z(6.0))
        .gap(z(12.0))
        .radius(MODAL_BUTTON_RADIUS)
        .center_y()
        .child(info)
        .child(button);
    let hover = if selected {
        line = line.fill(t.hover_pane);
        Color::TRANSPARENT
    } else {
        t.hover_pane
    };
    clickable(
        line,
        hover,
        Some(move |s: &mut State| {
            s.command(Command::Join {
                channel: id.clone(),
            })
        }),
    )
}

fn placeholders(t: &Theme) -> El {
    col()
        .key("browser-loading")
        .w_full()
        .children((0..PLACEHOLDER_ROWS).map(|i| {
            row().w_full().h(ROW_H).px(PAD - z(6.0)).center_y().child(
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

fn empty_state(query: &str, t: &Theme) -> El {
    let line = if query.trim().is_empty() {
        "No channels to browse".to_string()
    } else {
        format!("No channels match \u{201c}{}\u{201d}", query.trim())
    };
    col()
        .key("browser-empty")
        .w_full()
        .h(ROW_H * 2.0)
        .center()
        .child(
            text(line)
                .font(TextStyle::new(ROW_FONT, 400.0))
                .color(t.text_tertiary),
        )
}

fn error_state(error: &str, s: &State, t: &Theme) -> El {
    let query = s.browser_query();
    col()
        .key("browser-error")
        .w_full()
        .h(ROW_H * 3.0)
        .center()
        .gap(z(12.0))
        .child(
            text(error.to_string())
                .font(TextStyle::new(ROW_FONT, 400.0))
                .color(t.danger),
        )
        .child(modal::button(
            "browser-retry",
            "Try again",
            Kind::Outline,
            modal::MEDIUM,
            t,
            move |s: &mut State, _: &mut Tx| {
                s.command(Command::BrowseChannels {
                    query: query.clone(),
                })
            },
        ))
}
