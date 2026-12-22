//! The search menu: the panel under the title bar's search field, as Slack draws it. What it
//! lists, in which order, what each row does and which starts selected is `slack_core`
//! (`ViewState::search_menu`); this draws the rows, moves the selection and runs `MenuRow.action`.
//! Numbers: `docs/reference/slack-ui.md` "Search menu". Motion: the panel fades in with a slight
//! scale from the bar's top edge; rows that stay glide, new rows fade in once the glide is done
//! and rows that go vanish at once, so two rows are never drawn over each other.

use super::{
    State, avatar, bounds,
    clickable::clickable,
    icons,
    motion::Motion,
    search,
    switcher::{dialog_backdrop, fade_in_out},
    theme::{PRESENCE_DOT_LARGE, TITLE_SEARCH_W, TITLE_SEARCH_X, Theme, z},
};
use rune::{Color, El, Icon, Key, Span, TextStyle, Transition, Tx, col, el, icon, rich, row, text};
use slack_core::{
    Command, JumpItem, JumpKind, MenuAction, MenuItem, MenuLead, MenuModifier, MenuOpen, MenuRow,
    SearchMenu,
};
use std::time::Duration;

/// Panel width, corner radius and the gap from the window's top edge (pt at 100%).
const PANEL_W: f32 = 668.0;
const RADIUS: f32 = 10.0;
const TOP: f32 = 2.0;
/// The field row: height, side padding, magnifier and the gap after it.
const FIELD_H: f32 = 52.0;
const FIELD_PAD: f32 = 22.0;
const FIELD_ICON: f32 = 18.0;
const FIELD_GAP: f32 = 16.0;
/// A row: pitch, side padding, icon cell, gap to the text, font sizes.
const ROW_H: f32 = 40.0;
const ROW_PAD_X: f32 = 17.0;
const CELL: f32 = 24.0;
const CELL_GAP: f32 = 12.0;
const FONT: f32 = 15.0;
const FONT_MUTED: f32 = 13.0;
const ICON: f32 = 16.0;
const TILE_RADIUS: f32 = 4.0;
/// Space above the first row and under the last, and around a divider line.
const LIST_TOP: f32 = 8.0;
const LIST_BOTTOM: f32 = 12.0;
const DIVIDER_PAD: f32 = 8.0;
/// A section heading and the clear space above it.
const HEADING_H: f32 = 28.0;
const HEADING_GAP: f32 = 12.0;
const FOOTER_H: f32 = 45.0;
/// The lines between field, sections and footer.
const LINE: f32 = 0.5;
const KEY_CAP: f32 = 20.0;
/// The icon cell of a conversation row, shared with the history list.
pub(super) const GLYPH: f32 = 24.0;
/// The channel and lock glyphs, centred in the `GLYPH` cell.
const MARK: f32 = 16.0;

static SEARCH_LINES: Icon = Icon {
    name: "rs-search-lines",
    view: 24.0,
    body: r#"<g fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M3 6h11M3 11h5M3 16h5"/><circle cx="15" cy="14" r="4"/><path d="m18 17 3 3"/></g>"#,
};
static TRI_UP: Icon = Icon {
    name: "rs-tri-up",
    view: 24.0,
    body: r#"<path d="M12 7 19 16H5z" fill="currentColor"/>"#,
};
static TRI_DOWN: Icon = Icon {
    name: "rs-tri-down",
    view: 24.0,
    body: r#"<path d="M12 17 5 8h14z" fill="currentColor"/>"#,
};

impl State {
    /// The menu shows while the field has focus, unless dismissed.
    pub(super) fn search_menu_open(&self) -> bool {
        self.search.field.focused && !self.shows_signin()
    }

    fn menu(&self) -> SearchMenu {
        let f = &self.search.field;
        self.view
            .search_menu(&f.text, f.range().1, self.search.open)
    }

    /// The selected row: the user's choice, else core's start selection.
    fn menu_selected(&self, m: &SearchMenu) -> usize {
        let n = m.rows().count();
        self.search
            .sel
            .unwrap_or(m.selected)
            .min(n.saturating_sub(1))
    }

    /// The text changed: whether the items that stay keep their order decides if they glide.
    pub(super) fn menu_changed(&mut self) {
        let keys = item_keys(&self.menu());
        let kept = |a: &[String], b: &[String]| -> Vec<String> {
            a.iter().filter(|k| b.contains(k)).cloned().collect()
        };
        // The first change of a menu does not know what it replaces: nothing glides.
        self.search.glide = !self.search.shown.is_empty()
            && kept(&self.search.shown, &keys) == kept(&keys, &self.search.shown);
        self.search.shown = keys;
    }

    /// Keeps the selected row in view when the list scrolls.
    pub(super) fn menu_show_selected(&self, tx: &mut Tx) {
        let m = self.menu();
        if let Some(r) = m.rows().nth(self.menu_selected(&m)) {
            tx.scroll_into_view(format!("sm-{}", r.key));
        }
    }

    /// Up or Down: moves the selection, wrapping, and keeps its row in view.
    pub(super) fn menu_move(&mut self, down: bool, tx: &mut Tx) {
        let m = self.menu();
        let n = m.rows().count();
        if n == 0 {
            return;
        }
        let at = self.menu_selected(&m);
        self.search.sel = Some(if down { (at + 1) % n } else { (at + n - 1) % n });
        self.menu_show_selected(tx);
    }

    /// Enter in the field: the selected row, or the plain search when the menu is closed.
    pub(super) fn menu_enter(&mut self, tx: &mut Tx) {
        if !self.search_menu_open() {
            self.run_search(tx);
            return;
        }
        let m = self.menu();
        let i = self.menu_selected(&m);
        match m.rows().nth(i) {
            Some(r) => self.menu_act(r.action.clone(), tx),
            None => self.run_search(tx),
        }
    }

    fn menu_act(&mut self, action: MenuAction, tx: &mut Tx) {
        match action {
            MenuAction::Search(q) | MenuAction::SearchInConversation(q) => {
                self.set_search_text(q);
                self.run_search(tx);
            }
            MenuAction::Open(id) => {
                if self.view.selected.as_deref() == Some(id.as_str()) {
                    // Nothing else refocuses the open conversation.
                    self.close_menu(tx);
                } else {
                    self.search.live = false;
                    self.search.field.focused = false;
                    tx.blur();
                    self.search.shown.clear();
                    self.search.field.clear();
                    self.search.open = MenuOpen::Click;
                }
                self.command(Command::OpenChannel(id));
            }
            MenuAction::Complete(h) => self.pick_hint(&h),
        }
    }
}

/// The keys of the items of `m`, top to bottom, as `panel` gives them.
fn item_keys(m: &SearchMenu) -> Vec<String> {
    let mut d = 0;
    m.items
        .iter()
        .map(|i| match i {
            MenuItem::Row(r) => format!("sm-{}", r.key),
            MenuItem::Heading(h) => format!("sm-head-{h}"),
            MenuItem::Divider => {
                d += 1;
                format!("sm-div-{d}")
            }
        })
        .collect()
}

fn fade(d: Duration) -> rune::Anim {
    Motion::fade(d, Duration::ZERO)
}

/// A row, heading or divider of the list. It glides to its new place over `MEDIUM` with the
/// panel's height (at once when the change reorders the ones that stay: they would cross); a
/// new one fades in after that, and one that goes is gone at once, so the things on screen
/// never overlap. The first list of a menu comes in with the panel, without that wait.
fn glide(e: El, (glides, fresh): (bool, bool)) -> El {
    let size = if glides {
        Motion::size(Motion::MEDIUM)
    } else {
        Motion::size(Motion::INSTANT)
    };
    e.frame_motion(size)
        .transition(Transition::opacity())
        .transition_opacity_motion(fade(Motion::HALF_MEDIUM), fade(Motion::INSTANT))
        .enter_delay(if fresh {
            0.0
        } else {
            Motion::fade_of(Motion::MEDIUM).as_secs_f32()
        })
}

/// The menu and its layer, while open. `window_h` caps its height; the panel is centred on a
/// window `window_w` wide and grows from the bar above it.
pub(super) fn panel(s: &State, t: &Theme, window_w: f32, window_h: f32) -> Option<El> {
    if !s.search_menu_open() {
        return None;
    }
    let m = s.menu();
    let sel = s.menu_selected(&m);
    let glides = (s.search.glide, s.search.shown.is_empty());
    let ease = || Motion::size(Motion::MEDIUM);
    let mut list = col()
        .key("sm-list")
        .w_full()
        .pt(LIST_TOP)
        .pb(LIST_BOTTOM)
        .frame_motion(ease());
    let (mut n, mut d, mut first) = (0, 0, true);
    for item in m.items {
        list = list.child(match item {
            MenuItem::Row(r) => {
                n += 1;
                first = false;
                row_el(s, t, r, (n - 1, n - 1 == sel), glides)
            }
            MenuItem::Heading(h) => {
                let e = heading(h, t, first, glides);
                first = false;
                e
            }
            MenuItem::Divider => {
                d += 1;
                divider(d, t, glides)
            }
        });
    }
    // The panel grows from the bar: its scale starts at the bar's centre, on the top edge.
    let width = PANEL_W.min((window_w - 16.0).max(1.0));
    let bar_x = TITLE_SEARCH_X + TITLE_SEARCH_W / 2.0 - (window_w - width) / 2.0;
    // The surface only fades; its backdrop scales, so the field on it never moves.
    let backdrop = dialog_backdrop(
        el().key("search-menu-backdrop")
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .radius(RADIUS)
            .fill(t.popup_bg)
            .border(0.8, t.popup_ring)
            .shadow(6.0, 18.0, t.modal_shadow)
            .origin((bar_x / width).clamp(0.0, 1.0), 0.0),
    );
    let surface = bounds::surface(col().key("search-menu"))
        .role("listbox")
        .label("Search")
        .w(PANEL_W)
        .max_w_full()
        .max_h((window_h - TOP - 8.0).max(ROW_H))
        .frame_motion(ease())
        .child(backdrop)
        .child(field_row(s, t))
        .child(el().w_full().h(LINE).fill(t.row_hover))
        .child(bounds::scrolling(list).frame_motion(ease()))
        .child(footer(t).frame_motion(ease()));
    Some(
        col()
            .key("search-menu-layer")
            .absolute(0.0, 0.0)
            .w_full()
            .px(8.0)
            .pt(TOP)
            .items_center()
            .child(fade_in_out(surface)),
    )
}

fn field_row(s: &State, t: &Theme) -> El {
    // Nothing to clear in an empty field: no button, rather than an invisible one.
    // Kept in the layout so typing the first letter does not move the field; with nothing to
    // clear it is invisible and has no action.
    let empty = s.search.field.text.is_empty();
    let action = (!empty).then_some(|s: &mut State| {
        s.set_search_text(String::new());
        s.search.field.focused = true;
    });
    let clear = clickable(
        row()
            .key("sm-clear")
            .role("button")
            .label("Clear")
            .px(8.0)
            .py(4.0)
            .radius(TILE_RADIUS)
            .child(
                text("Clear")
                    .font(TextStyle::new(FONT_MUTED, 400.0))
                    .color(t.text_tertiary),
            )
            .opacity(if empty { 0.0 } else { 1.0 })
            .opacity_motion(fade(Motion::SHORT)),
        t.hover_pane,
        action,
    )
    .focusable(false);
    row()
        .w_full()
        .h(FIELD_H)
        .px(FIELD_PAD)
        .gap(FIELD_GAP)
        .center_y()
        .child(icon(&icons::SEARCH, FIELD_ICON).color(t.text_secondary))
        .child(search::field_input(
            s,
            FONT,
            t.text_strong,
            t.text_tertiary,
            true,
        ))
        .child(clear)
}

fn heading(label: &'static str, t: &Theme, first: bool, glides: (bool, bool)) -> El {
    // Clear space above a section, except at the very top of the list.
    glide(
        col()
            .key(format!("sm-head-{label}"))
            .w_full()
            .pt(if first { 0.0 } else { HEADING_GAP })
            .child(
                row().w_full().h(HEADING_H).px(ROW_PAD_X).center_y().child(
                    text(label)
                        .font(TextStyle::new(FONT_MUTED, 400.0))
                        .color(t.text_tertiary),
                ),
            ),
        glides,
    )
}

fn divider(n: usize, t: &Theme, glides: (bool, bool)) -> El {
    glide(
        col()
            .key(format!("sm-div-{n}"))
            .w_full()
            .py(DIVIDER_PAD)
            .child(el().w_full().h(LINE).fill(t.row_hover)),
        glides,
    )
}

fn footer(t: &Theme) -> El {
    let cap = |glyph: &'static Icon| {
        row()
            .size(KEY_CAP, KEY_CAP)
            .radius(TILE_RADIUS)
            .fill(t.row_hover)
            .center()
            .child(icon(glyph, 12.0).color(t.text_secondary))
    };
    col()
        .w_full()
        .child(el().w_full().h(LINE).fill(t.row_hover))
        .child(
            row()
                .w_full()
                .h(FOOTER_H - LINE)
                .px(ROW_PAD_X)
                .gap(4.0)
                .center_y()
                .child(cap(&TRI_UP))
                .child(cap(&TRI_DOWN))
                .child(
                    text("Select")
                        .font(TextStyle::new(FONT_MUTED, 400.0))
                        .color(t.text_tertiary)
                        .ml(4.0),
                ),
        )
}

/// A tile cell with a `#` or a lock.
fn mark_tile(private: bool, t: &Theme) -> El {
    let tile = el()
        .size(CELL, CELL)
        .radius(TILE_RADIUS)
        .fill(t.row_hover)
        .center();
    if private {
        tile.child(icon(&icons::LOCK, 14.0).color(t.text_secondary))
    } else {
        tile.child(
            text("#")
                .font(TextStyle::new(ICON, 400.0))
                .color(t.text_secondary),
        )
    }
}

/// The group DM's mark: a small avatar with the head count on a tile over its corner.
fn group_mark(s: &State, t: &Theme, item: &JumpItem) -> El {
    let small = avatar::tile(
        s,
        item.avatar.as_ref(),
        item.tile.clone(),
        16.0,
        TILE_RADIUS,
        9.0,
        (t.badge_text, t.badge_bg),
    );
    // The people besides you.
    let count = item.members.saturating_sub(1).max(1);
    el().size(CELL, CELL).child(small).child(
        el().size(16.0, 16.0)
            .radius(TILE_RADIUS)
            .fill(t.row_hover)
            .center()
            .child(
                text(count.to_string())
                    .font(TextStyle::new(10.0, 400.0))
                    .color(t.text_secondary),
            )
            .pin(None, None, Some(0.0), Some(0.0)),
    )
}

fn lead_el(s: &State, t: &Theme, key: &str, lead: &MenuLead) -> El {
    let cell = row().key(format!("sm-lead-{key}")).w(CELL).h(CELL).center();
    let glyph = |i: &'static Icon| cell_icon(i, t);
    match lead {
        MenuLead::Search => cell.child(glyph(&icons::SEARCH)),
        MenuLead::SearchInConversation => cell.child(glyph(&SEARCH_LINES)),
        MenuLead::Recent => cell.child(glyph(&icons::CLOCK)),
        MenuLead::Modifier(m) => cell.child(glyph(match m {
            MenuModifier::From => &icons::MENTION,
            MenuModifier::In => &icons::CHANNELS,
            MenuModifier::Has => &icons::LINK,
            MenuModifier::Date => &icons::CLOCK,
        })),
        MenuLead::Conversation(i) => match i.kind {
            JumpKind::Channel => cell.child(mark_tile(false, t)),
            JumpKind::PrivateChannel => cell.child(mark_tile(true, t)),
            JumpKind::GroupDm => cell.child(group_mark(s, t, i)),
            JumpKind::Dm => cell.child(item_glyph(s, t, i, t.text_secondary, t.popup_bg)),
        },
    }
}

fn cell_icon(i: &'static Icon, t: &Theme) -> El {
    icon(i, ICON).color(t.text_strong)
}

fn row_el(
    s: &State,
    t: &Theme,
    r: MenuRow,
    (index, selected): (usize, bool),
    glides: (bool, bool),
) -> El {
    let label = r.label.as_str();
    let byte = |ci: usize| label.char_indices().nth(ci).map_or(label.len(), |(b, _)| b);
    let spans: Vec<Span> = r
        .hits
        .iter()
        .map(|&ci| Span::new(byte(ci), byte(ci + 1)).bold())
        .collect();
    let mut content = row().grow(1.0).shrink().min_w(0.0).gap(6.0).center_y();
    if !r.pre.is_empty() {
        content = content.child(
            text(r.pre.clone())
                .font(TextStyle::new(FONT, 400.0))
                .color(t.text_tertiary),
        );
    }
    content = content.child(
        rich(r.label.clone(), spans)
            .font(TextStyle::new(FONT, 400.0))
            .color(t.text_strong)
            .truncate()
            .shrink(),
    );
    if !r.tail.is_empty() {
        let muted = |s: String| {
            text(s)
                .font(TextStyle::new(FONT_MUTED, 400.0))
                .color(t.text_tertiary)
        };
        content = content
            .child(muted("\u{b7}".into()))
            .child(muted(r.tail.clone()).truncate().shrink());
    }
    let chip = row()
        .px(6.0)
        .py(2.0)
        .radius(TILE_RADIUS)
        .fill(t.row_hover)
        .child(
            text("Enter")
                .font(TextStyle::new(FONT_MUTED, 400.0))
                .color(t.text_secondary),
        )
        .opacity(if selected { 1.0 } else { 0.0 })
        .opacity_motion(fade(Motion::SHORT));
    // The selection: a tint that fades from row to row, over `SHORT`, as the hover does.
    let tint = el()
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .fill(t.row_hover)
        .opacity(if selected { 1.0 } else { 0.0 })
        .opacity_motion(fade(Motion::SHORT));
    let line = glide(
        row()
            .key(format!("sm-{}", r.key))
            .role("option")
            .a11y_selected(selected)
            .label(r.label.clone())
            .w_full()
            .h(ROW_H)
            .px(ROW_PAD_X)
            .gap(CELL_GAP)
            .center_y()
            .child(tint)
            .child(lead_el(s, t, &r.key, &r.lead))
            .child(content)
            .child(chip),
        glides,
    )
    // Only a moving pointer chooses a row: a still one under changing results does not.
    .on_pointer_move(move |s: &mut State, _| {
        if s.search.sel != Some(index) {
            s.search.sel = Some(index);
        }
    });
    let action = r.action.clone();
    // The tint is the selection's, so there is no hover colour of its own.
    clickable(
        line,
        Color::TRANSPARENT,
        Some(move |s: &mut State, tx: &mut Tx| s.menu_act(action.clone(), tx)),
    )
    .focusable(false)
}

/// Whether a key is Up or Down (for the field's key handler).
pub(super) fn is_arrow(k: &Key) -> Option<bool> {
    match k {
        Key::Down => Some(true),
        Key::Up => Some(false),
        _ => None,
    }
}

/// The icon cell of a conversation: `#`, a lock, or the avatar with its presence dot. `ink` draws
/// the marks; `ring` is the row colour under the dot.
pub(super) fn item_glyph(s: &State, t: &Theme, item: &JumpItem, ink: Color, ring: Color) -> El {
    match item.kind {
        JumpKind::Channel => text("#").font(TextStyle::new(MARK, 400.0)).color(ink),
        JumpKind::PrivateChannel => icon(&icons::LOCK, MARK).color(ink),
        JumpKind::Dm | JumpKind::GroupDm => {
            let tile = avatar::tile(
                s,
                item.avatar.as_ref(),
                item.tile.clone(),
                GLYPH,
                z(3.0),
                11.0,
                (t.badge_text, t.badge_bg),
            );
            let d = avatar::Dot {
                size: PRESENCE_DOT_LARGE,
                ring: 0.0,
                ring_color: ring,
                away_ink: ink,
            };
            avatar::with_presence(
                &format!("jump-{}", item.id),
                tile,
                GLYPH,
                item.presence,
                d,
                t,
            )
        }
    }
}
