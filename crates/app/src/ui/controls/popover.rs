//! The menu of a select that searches or takes several picks: a search field over the rows core
//! lists ([`OpenMenu`]). A menu of one sends at its pick; one of several once, when it closes
//! with other picks. The caller names the element it hangs from and the message that owns it, so
//! a dialog can use it too.

use super::{PendingOwner, PendingUse, close_menu as close};
use crate::ui::{
    Pane, State, WsUi,
    attachments::spans,
    bounds, icons, list_counts,
    menu::{self, heading},
    modal, pick_list,
    switcher::{appear_now, fade_through},
    theme::*,
};
use rune::{
    El, Key, KeyEvent, Mods, TextEdit, TextStyle, Tx, col, edit_access_opt, icon, row, spacer,
    text, text_input,
};
use rune_kit::{FloatingPlacement, Placement};
use slack_core::interact::Stamp;
use slack_core::interact::control::{Control, Kind};
use slack_core::interact::menu::{MenuKey, MenuRow, MenuState, OpenMenu};
use slack_core::{Command, ViewState, option_label, spans_text};

/// Key of the search field: focused on open.
const FIELD_KEY: &str = "control-pop-field";

/// The open popover.
pub(crate) struct Popover {
    /// The message the control is in: the popover goes with it. `None` for a dialog's.
    pub owner: Option<(Pane, String)>,
    /// The key of the element it hangs from.
    pub anchor: String,
    pub control: Control,
    query: TextEdit,
    /// The highlighted row, counted over all groups.
    highlight: usize,
    /// Core's menu was in a view: its going then closes the popover.
    seen: bool,
    /// Closed by the user over a control with a confirm: not drawn while core says whether
    /// there is something to ask.
    closing: bool,
}

impl Popover {
    /// Core's menu for this control, once it is there.
    fn menu<'a>(&self, view: &'a ViewState) -> Option<&'a OpenMenu> {
        let menu = view.control_menu.as_deref();
        menu.filter(|m| Some(&m.id) == self.control.id.as_ref())
    }
}

fn rows(menu: &OpenMenu) -> Vec<&MenuRow> {
    match &menu.state {
        MenuState::Ready(groups) => groups.iter().flat_map(|g| &g.rows).collect(),
        _ => Vec::new(),
    }
}

/// The highlighted row of `rows`: `at`, or the first one that can be picked.
fn highlighted(rows: &[&MenuRow], at: usize) -> Option<usize> {
    let ok = |i: &usize| rows.get(*i).is_some_and(|r| r.enabled);
    Some(at).filter(ok).or_else(|| (0..rows.len()).find(ok))
}

fn row_key(i: usize) -> String {
    format!("control-pop-row-{i}")
}

impl State {
    /// Opens the popover of `control` under the element keyed `anchor`.
    pub(crate) fn open_control_popover(
        &mut self,
        owner: Option<(Pane, String)>,
        anchor: &str,
        control: &Control,
        tx: &mut Tx,
    ) {
        let Some(id) = control.id.clone() else {
            return;
        };
        self.drop_app_popups();
        self.menu = None;
        self.picker = None;
        self.control_popover = Some(Popover {
            owner,
            anchor: anchor.to_string(),
            control: control.clone(),
            query: TextEdit::default(),
            highlight: 0,
            seen: false,
            closing: false,
        });
        self.list_opened = tx.clock();
        self.command(Command::SearchControlOptions {
            id,
            query: Default::default(),
        });
        tx.focus(FIELD_KEY, true);
    }

    /// Escape and a press outside: core sends the picks of several when they changed. With a
    /// confirm, only core knows whether they did (a pick may be on its way): the popover waits.
    fn close_control_popover(&mut self) {
        let Some(p) = &mut self.control_popover else {
            return;
        };
        let multi = matches!(p.control.kind, Kind::Menu { multi: true, .. });
        if multi && p.control.confirm.is_some() {
            p.closing = true;
        } else {
            self.control_popover = None;
        }
        self.command(close(true, false));
    }

    /// A new view: the popover goes with its message or dialog and its control (`lost`), and with
    /// core's menu. One that is closing turns into the confirm when core asks for it.
    pub(crate) fn control_popover_view_taken(
        &mut self,
        next: &ViewState,
        lost: impl Fn(&PendingOwner, &str, Option<Stamp>) -> bool,
    ) {
        let Some(p) = &mut self.control_popover else {
            return;
        };
        if lost(&p.owner, &p.anchor, p.control.stamp) {
            return self.drop_control_popover();
        }
        let menu = p.menu(next);
        let asking = p.closing && menu.is_some_and(|m| m.asking);
        let closed = (p.seen || p.closing) && menu.is_none();
        p.seen |= menu.is_some();
        if closed {
            self.control_popover = None;
        } else if asking && let Some(p) = self.control_popover.take() {
            match p.control.confirm {
                Some(confirm) => {
                    self.confirm_use = Some(PendingUse {
                        owner: p.owner,
                        anchor: p.anchor,
                        stamp: p.control.stamp,
                        confirm,
                        command: close(true, true),
                        cancel: Some(close(false, false)),
                    });
                }
                None => self.command(close(false, false)),
            }
        }
    }

    /// What the popover's body shows: another one fades through.
    pub(crate) fn control_popover_body(&self) -> Option<&'static str> {
        let menu = self.control_popover.as_ref()?.menu(&self.view);
        Some(body_id(menu.map(|m| &m.state)))
    }

    fn control_popover_pick(&mut self, row: &MenuRow) {
        let Some(p) = &self.control_popover else {
            return;
        };
        let (Some(menu), true) = (p.menu(&self.view), row.enabled) else {
            return;
        };
        if menu.multi {
            let id = menu.id.clone();
            let key = row.key.clone();
            self.command(Command::ToggleControlOption { id, key });
        } else if let Some(p) = self.control_popover.take() {
            self.command(close(false, false));
            self.use_control(p.owner, &p.anchor, &p.control, row.choice.clone());
        }
    }

    fn control_popover_unpick(&mut self, key: MenuKey) {
        let id = self.control_popover.as_ref();
        if let Some(id) = id.and_then(|p| p.control.id.clone()) {
            self.command(Command::ToggleControlOption { id, key });
        }
    }

    /// Sends the typed search: at each change, and again after a failed one.
    fn control_popover_search(&mut self) {
        let Some(p) = &mut self.control_popover else {
            return;
        };
        p.highlight = 0;
        let query = p.query.text.clone().into();
        if let Some(id) = p.control.id.clone() {
            self.command(Command::SearchControlOptions { id, query });
        }
    }

    pub(in crate::ui) fn control_popover_listed(&self) -> Option<(usize, bool)> {
        let p = self.control_popover.as_ref().filter(|p| !p.closing)?;
        if !p.query.focused {
            return None;
        }
        let Some(menu) = p.menu(&self.view) else {
            return Some((0, true));
        };
        let stale = menu.query.0 != p.query.text;
        match &menu.state {
            MenuState::Loading => Some((0, true)),
            MenuState::Empty => Some((0, stale)),
            MenuState::Ready(_) => Some((rows(menu).len(), stale)),
            MenuState::TooShort(_) | MenuState::Failed => None,
        }
    }

    /// Return: picks the highlighted row of what was typed, or searches again after a failure.
    fn control_popover_enter(&mut self) {
        let Some(p) = &self.control_popover else {
            return;
        };
        let Some(menu) = p.menu(&self.view) else {
            return;
        };
        // Rows of an older search are not picked.
        if menu.query.0 != p.query.text {
            return;
        }
        if menu.state == MenuState::Failed {
            return self.control_popover_search();
        }
        let rows = rows(menu);
        if let Some(row) = highlighted(&rows, p.highlight).map(|i| rows[i].clone()) {
            self.control_popover_pick(&row);
        }
    }

    fn control_popover_move(&mut self, down: bool, tx: &mut Tx) -> bool {
        // Two fields of one workspace, borrowed apart.
        let ws: &mut WsUi = self;
        let Some(p) = &mut ws.control_popover else {
            return false;
        };
        let Some(rows) = p.menu(&ws.view).map(rows) else {
            return true;
        };
        let n = rows.len();
        if let Some(mut i) = highlighted(&rows, p.highlight) {
            for _ in 0..n {
                i = (i + if down { 1 } else { n - 1 }) % n;
                if rows[i].enabled {
                    break;
                }
            }
            p.highlight = i;
            tx.scroll_into_view(row_key(i));
        }
        true
    }

    fn control_popover_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if ev.mods != Mods::NONE {
            return false;
        }
        match ev.key {
            Key::Down => self.control_popover_move(true, tx),
            Key::Up => self.control_popover_move(false, tx),
            Key::Escape => {
                self.close_control_popover();
                true
            }
            Key::Backspace => {
                let p = self.control_popover.as_ref();
                let last = p
                    .filter(|p| p.query.text.is_empty())
                    .and_then(|p| p.menu(&self.view))
                    .and_then(|m| m.picked.last())
                    .map(|p| p.key.clone());
                let found = last.is_some();
                if let Some(key) = last {
                    self.control_popover_unpick(key);
                }
                found
            }
            _ => false,
        }
    }
}

/// The popover, while open.
pub(crate) fn view(s: &State, t: &Theme) -> Option<El> {
    let p = s.control_popover.as_ref().filter(|p| !p.closing)?;
    let menu = p.menu(&s.view);
    let input = text_input(&p.query, TextStyle::new(pick_list::TEXT_SIZE, 400.0))
        .key(FIELD_KEY)
        .min_w(z(80.0))
        .grow(1.0)
        .color(t.text_body)
        .placeholder("Search", t.text_tertiary)
        .no_focus_ring()
        .label("Search options")
        .on_edit_opt(edit_access_opt(|s: &mut State| {
            s.control_popover.as_mut().map(|p| &mut p.query)
        }))
        .on_key_preview(|s: &mut State, ev: &KeyEvent, tx: &mut Tx| s.control_popover_key(ev, tx))
        .on_submit(|s: &mut State, _: &mut Tx| s.control_popover_enter());
    let input = list_counts::counted(input, |s, _| s.control_popover_search());
    let picked = menu.map_or(&[][..], |m| &m.picked);
    let chips = picked.iter().enumerate().map(|(i, pick)| {
        let key = pick.key.clone();
        pick_list::chip(
            format!("control-pop-chip-{i}"),
            format!("control-pop-chip-remove-{i}"),
            &pick.label,
            None,
            pick_list::plain,
            move |s: &mut State| s.control_popover_unpick(key.clone()),
            t,
        )
    });
    let field = row()
        .w_full()
        .min_h(z(32.0))
        .px(MENU_ITEM_PAD_X)
        .py(MENU_PAD)
        .gap(MENU_PAD)
        .radius(MENU_ITEM_RADIUS)
        .border(TOOLBAR_RING, t.composer_border)
        .items_center()
        .flex_wrap()
        .focus_within_ring(TOOLBAR_RING, 0.0, t.focus_ring)
        .children(chips)
        .child(input);
    let state = menu.map(|m| &m.state);
    let body = body(s, state, p.highlight, p.query.focused, t);
    let surface = menu::surface("control-pop", t)
        .role("dialog")
        .label(p.control.label.clone())
        .w(CONTROL_MENU_W)
        .gap(MENU_PAD)
        .child(field)
        .children(menu.and_then(|m| m.note.clone()).map(|note| {
            text(note)
                .key("control-pop-note")
                .role("status")
                .px(MENU_ITEM_PAD_X)
                .font(TextStyle::new(SECONDARY_FONT, 400.0))
                .color(t.text_tertiary)
        }))
        .child(
            fade_through(body_id(state), body)
                .w_full()
                .shrink()
                .min_h(0.0),
        )
        .modal(true, |s: &mut State| s.close_control_popover());
    let placed = FloatingPlacement::new(Placement::BottomStart)
        .gap(MENU_GAP)
        .apply(bounds::surface(surface), &p.anchor);
    Some(appear_now(placed))
}

fn body_id(state: Option<&MenuState>) -> &'static str {
    match state {
        None | Some(MenuState::Loading) => "control-pop-loading",
        Some(MenuState::Ready(_)) => "control-pop-ready",
        Some(MenuState::Empty) => "control-pop-empty",
        Some(MenuState::TooShort(_)) => "control-pop-short",
        Some(MenuState::Failed) => "control-pop-failed",
    }
}

/// The rows, or the line that says why there are none.
fn body(
    s: &State,
    state: Option<&MenuState>,
    highlight: usize,
    field_focused: bool,
    t: &Theme,
) -> El {
    let line = |words: String| {
        row()
            .w_full()
            .min_h(pick_list::ROW_H)
            .px(MENU_ITEM_PAD_X)
            .gap(MENU_PAD)
            .center_y()
            .child(
                text(words)
                    .font(TextStyle::new(SIDEBAR_FONT, 400.0))
                    .color(t.text_tertiary),
            )
    };
    let groups = match state {
        None | Some(MenuState::Loading) => return line("Loading\u{2026}".into()),
        Some(MenuState::Empty) => return line("Nothing found".into()),
        Some(MenuState::TooShort(n)) => {
            let s = if *n == 1 { "" } else { "s" };
            return line(format!("Type at least {n} character{s}"));
        }
        Some(MenuState::Failed) => {
            return line("Could not load".into())
                .child(spacer())
                .child(modal::button(
                    "control-pop-retry",
                    "Try again",
                    modal::Kind::Outline,
                    modal::SMALL,
                    t,
                    |s: &mut State, _: &mut Tx| s.control_popover_search(),
                ));
        }
        Some(MenuState::Ready(groups)) => groups,
    };
    let rows: Vec<&MenuRow> = groups.iter().flat_map(|g| &g.rows).collect();
    let current = highlighted(&rows, highlight);
    let mut list = col()
        .key("control-pop-list")
        .role("listbox")
        .label("Options")
        .w_full()
        .max_h(CONTROL_MENU_MAX_H);
    let mut i = 0;
    for g in groups {
        if let Some(words) = &g.heading {
            list = list.child(heading(words, t));
        }
        for r in &g.rows {
            list = list.child(option_row(s, r, i, current == Some(i), field_focused, t));
            i += 1;
        }
    }
    col().w_full().min_h(0.0).child(bounds::scrolling(list))
}

fn option_row(
    s: &State,
    r: &MenuRow,
    i: usize,
    current: bool,
    field_focused: bool,
    t: &Theme,
) -> El {
    let one_line = |list: &[slack_core::Span], size: f32, weight: f32, color| {
        let lines = spans(s, list, t).into_iter();
        lines.map(move |e| {
            e.font(TextStyle::new(size, weight))
                .color(color)
                .max_lines(1)
        })
    };
    let mut line = pick_list::row_line(row_key(i));
    let words = match &r.lead {
        // A person or a place: the name, and the real name beside it.
        Some(lead) => {
            let id = match &r.key {
                MenuKey::Id(id) => id.as_str(),
                MenuKey::Option(_) => "",
            };
            line = line.child(pick_list::mark(
                s,
                lead.kind,
                lead.avatar.as_ref(),
                &lead.tile,
                ("control-pop", id),
                pick_list::ROW_AVATAR,
                t,
            ));
            row()
                .center_y()
                .gap(z(8.0))
                .children(one_line(
                    &r.label,
                    pick_list::TEXT_SIZE,
                    700.0,
                    t.text_strong,
                ))
                .children(
                    r.description
                        .iter()
                        .flat_map(|d| one_line(d, pick_list::TEXT_SIZE, 400.0, t.text_tertiary)),
                )
        }
        // An app's option: its description under it.
        None => col()
            .children(one_line(
                &r.label,
                pick_list::TEXT_SIZE,
                400.0,
                t.text_strong,
            ))
            .children(
                r.description
                    .iter()
                    .flat_map(|d| one_line(d, SIDEBAR_FONT - z(1.0), 400.0, t.text_tertiary)),
            ),
    };
    line = line.child(words.grow(1.0).shrink().min_w(0.0));
    if r.selected {
        line = line.child(icon(&icons::CHECK, z(12.0)).color(t.text_strong));
    }
    let action = r.enabled.then(|| {
        let r = r.clone();
        move |s: &mut State| s.control_popover_pick(&r)
    });
    let detail = r
        .description
        .as_deref()
        .map_or_else(String::new, spans_text);
    let label = option_label(&spans_text(&r.label), &detail, r.selected);
    line = line.label(label);
    pick_list::option(line, current, field_focused, action, t).on_hover_change(
        move |s: &mut State, inside: bool, _: &mut Tx| {
            if let Some(p) = s.control_popover.as_mut().filter(|_| inside) {
                p.highlight = i;
            }
        },
    )
}
