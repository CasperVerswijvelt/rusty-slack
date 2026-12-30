//! The composer autocomplete popover (slack-ui.md "Composer autocomplete popover"): `@`, `#`, `:`
//! and `/` lists above the composer box. Every decision (when a list opens, which rows, what an
//! accepted row inserts) is `slack_core::autocomplete`'s. This file maps the field to the text
//! core reads, puts the accepted insertion back, and draws the rows. It shows at once and fades
//! out over `Motion::SHORT`.

use super::{
    Pane, State,
    announce::say_count,
    avatar,
    clickable::clickable,
    format_strip::Field,
    icons,
    pick_list::active_option,
    profile,
    richtext_edit::styled_replace_with_pill,
    switcher::appear_now,
    theme::{HAIRLINE, PRESENCE_DOT_LARGE, Theme},
};
use rune::{
    Block, El, Key, KeyEvent, Mark, Mods, ScrollSpec, SurfaceFit, TextEdit, TextStyle, Tx, col, el,
    icon, row, text,
};
use rune_kit::{FloatingPlacement, Placement};
use slack_core::autocomplete::{
    AcIcon, AcKind, AcRow, Accept, Autocomplete, FieldText, Insertion, PILL, TriggerKind, trigger,
};
use slack_core::record::ScreenFlags;
use slack_core::{Command, Status, ViewState};
use std::sync::Arc;

/// Pixels at 100% (slack-ui.md, all Measured from the CSS).
const WIDTH: f32 = 480.0;
const COMMAND_WIDTH: f32 = 512.0;
const MAX_H: f32 = 220.0;
const COMMAND_MAX_H: f32 = 262.0;
const RADIUS: f32 = 6.0;
const COMMAND_RADIUS: f32 = 8.0;
const BODY_PAD: f32 = 8.0;
const ROW_H: f32 = 32.0;
const COMMAND_ROW_H: f32 = 60.0;
const ROW_PAD_X: f32 = 16.0;
const ROW_GAP: f32 = 8.0;
const HELP_H: f32 = 32.0;
const HELP_PAD_X: f32 = 20.0;
const HELP_GAP: f32 = 16.0;
const HELP_FONT: f32 = 12.0;
const PRIMARY_FONT: f32 = 15.0;
const SECONDARY_FONT: f32 = 13.0;
const AVATAR: f32 = 20.0;
const AVATAR_RADIUS: f32 = 4.0;
const GLYPH: f32 = 20.0;
const CHANNEL_GLYPH: f32 = 16.0;
const TILE: f32 = 36.0;
const TILE_RADIUS: f32 = 4.0;
const HEADING_PAD: [f32; 3] = [16.0, 16.0, 8.0];
/// The gap between the box's top edge and the popover.
const ANCHOR_GAP: f32 = 4.0;
const OFFLINE_HELP: &str = "No connection. Some results may not be available.";

/// One composer's list and what it belongs to.
pub(super) struct AcUi {
    ac: Autocomplete,
    pane: Pane,
    /// The New message composer.
    new: bool,
}

fn row_key(i: usize) -> String {
    format!("ac-row-{i}")
}

fn field_of(id: &str, new: bool) -> Field {
    if new {
        Field::New
    } else {
        Field::Composer(id.to_string())
    }
}

/// The field as core reads it: pills as one [`PILL`] char each, the caret as a char index. The
/// second value is the byte offset of every char of that text, and a last one for the end.
fn field_text(edit: &TextEdit) -> (FieldText, Vec<usize>) {
    let (caret_byte, _) = edit.range();
    let pills: Vec<_> = edit.pills().map(|(r, _)| r).collect();
    let (mut text, mut offsets) = (String::new(), Vec::new());
    let (mut caret, mut at, mut next) = (None, 0, 0);
    while at < edit.text.len() {
        if at == caret_byte {
            caret = Some(offsets.len());
        }
        offsets.push(at);
        while pills.get(next).is_some_and(|r| r.start < at) {
            next += 1;
        }
        match pills.get(next).filter(|r| r.start == at) {
            Some(r) => {
                text.push(PILL);
                at = r.end;
            }
            None => {
                let c = edit.text[at..].chars().next().unwrap_or(' ');
                text.push(c);
                at += c.len_utf8();
            }
        }
    }
    let caret = caret.unwrap_or(offsets.len());
    offsets.push(edit.text.len());
    let in_code = edit.active_block() == Block::Code || edit.has_mark(&Mark::Code);
    (
        FieldText {
            text,
            caret,
            in_code,
        },
        offsets,
    )
}

impl State {
    /// The open list whose message box is on screen. A list left in a box that is hidden or
    /// gone is not drawn and takes no key.
    pub(super) fn ac_showing(&self) -> Option<(&str, &AcUi)> {
        self.ac
            .iter()
            .find(|(id, u)| u.ac.is_open() && self.ac_box_shown(id, u))
            .map(|(id, u)| (id.as_str(), u))
    }

    fn ac_box_shown(&self, id: &str, u: &AcUi) -> bool {
        if u.new {
            return self.new_msg.is_some() && !self.pane_full();
        }
        self.recorder_shown(&self.record_target(id), ScreenFlags::default())
    }

    /// The text of composer `id` changed: core says whether a list is open and for what.
    pub(super) fn ac_changed(&mut self, id: &str, pane: Pane, new: bool, tx: &mut Tx) {
        let Some(edit) = self.field_mut(&field_of(id, new)) else {
            return;
        };
        let (field, _) = field_text(edit);
        let (a, b) = edit.range();
        let trig = (a == b).then(|| trigger(&field)).flatten();
        if trig.is_none() && !self.ac.contains_key(id) {
            return;
        }
        let data = self.conv(pane).autocomplete.clone();
        let channel = self.pane_channel(pane).map(str::to_string);
        let u = self.ac.entry(id.to_string()).or_insert_with(|| AcUi {
            ac: Autocomplete::new(id),
            pane,
            new,
        });
        let was_open = u.ac.is_open();
        u.ac.update(trig, &data);
        if was_open && u.ac.is_open() {
            tx.scroll_into_view(row_key(u.ac.selected()));
        }
        let ask = u.ac.search_request();
        say_count(u.ac.announcement(), tx);
        if let Some(r) = ask {
            self.command(Command::AutocompleteSearch {
                composer: r.composer,
                seq: r.seq,
                query: r.query,
                channel,
            });
        }
    }

    /// Says the counts of lists on screen that a new view changed.
    pub(super) fn announce_ac_counts(&mut self, tx: &mut Tx) {
        let shown: Vec<String> = self
            .ac
            .iter()
            .filter(|(id, u)| self.ac_box_shown(id, u))
            .map(|(id, _)| id.clone())
            .collect();
        for id in shown {
            if let Some(u) = self.ac.get_mut(&id) {
                say_count(u.ac.announcement(), tx);
            }
        }
    }

    /// Whether a list is open: it takes Esc.
    pub(super) fn ac_open(&self) -> bool {
        self.ac_showing().is_some()
    }

    /// A key in composer `id` while its list is open: Up and Down move, Tab and Enter accept,
    /// Esc closes. True when the key was one of them.
    pub(super) fn ac_key(&mut self, id: &str, ev: &KeyEvent, tx: &mut Tx) -> bool {
        let Some(u) = self.ac.get_mut(id).filter(|u| u.ac.is_open()) else {
            return false;
        };
        if ev.mods != Mods::NONE {
            return false;
        }
        match ev.key {
            Key::Up => u.ac.move_up(),
            Key::Down => u.ac.move_down(),
            Key::Escape => u.ac.close(),
            Key::Tab | Key::Enter => {
                self.ac_accept(id, None);
                return true;
            }
            _ => return false,
        }
        tx.scroll_into_view(row_key(u.ac.selected()));
        true
    }

    /// Row `index` of the showing list was clicked.
    fn ac_click(&mut self, index: usize) {
        let id = self.ac_showing().map(|(id, _)| id.to_string());
        if let Some(id) = id {
            self.ac_accept(&id, Some(index));
        }
    }

    /// Puts the accepted row into composer `id`, in place of what was typed.
    fn ac_accept(&mut self, id: &str, index: Option<usize>) {
        let Some(u) = self.ac.get_mut(id) else {
            return;
        };
        let (pane, new) = (u.pane, u.new);
        let accepted = match index {
            Some(i) => u.ac.accept_at(i),
            None => u.ac.accept(),
        };
        let Some(Accept { range, insertion }) = accepted else {
            return;
        };
        let field = field_of(id, new);
        let Some(edit) = self.field_mut(&field) else {
            return;
        };
        let (_, offsets) = field_text(edit);
        let at = |c: usize| offsets[c.min(offsets.len() - 1)];
        let bytes = at(range.start)..at(range.end);
        match insertion {
            Insertion::Pill {
                id: pill,
                label,
                trailing_space,
            } => {
                styled_replace_with_pill(edit, bytes, pill, &label);
                if trailing_space {
                    edit.insert(" ");
                }
            }
            Insertion::Text(t) => {
                edit.set_selection(bytes.start, bytes.end);
                edit.insert(&t);
            }
        }
        if !new {
            self.draft_edited(id);
        }
        self.focus_composer(pane);
    }

    /// The `@` and `/` buttons (`/` only on an empty field): the character goes in at the caret (after a space unless the caret
    /// follows whitespace, or the field start, so the trigger rules see it) and the list opens.
    pub(super) fn ac_insert_char(&mut self, pane: Pane, id: &str, new: bool, c: char, tx: &mut Tx) {
        let Some(edit) = self.field_mut(&field_of(id, new)) else {
            return;
        };
        let (a, _) = edit.range();
        let after_space = edit.text[..a]
            .chars()
            .next_back()
            .is_none_or(char::is_whitespace);
        edit.insert(&if after_space {
            c.to_string()
        } else {
            format!(" {c}")
        });
        if !new {
            self.draft_edited(id);
        }
        self.focus_composer(pane);
        self.ac_changed(id, pane, new, tx);
    }

    /// A published view: lists whose data changed build their rows again, a people search answer
    /// joins them, and a search the new query needs goes out.
    pub(super) fn ac_view_taken(&mut self, next: &ViewState) {
        let data_changed = !Arc::ptr_eq(&next.autocomplete, &self.view.autocomplete);
        let answer = next.autocomplete_search.as_ref().filter(|r| {
            self.view
                .autocomplete_search
                .as_ref()
                .is_none_or(|old| !Arc::ptr_eq(old, r))
        });
        if self.ac.is_empty() || (!data_changed && answer.is_none()) {
            return;
        }
        let data = next.autocomplete.clone();
        let mut asks = Vec::new();
        for u in self.ac.values_mut() {
            if data_changed {
                u.ac.refresh(&data);
            }
            if let Some(r) = answer {
                u.ac.apply_search(r, &data);
            }
            asks.extend(u.ac.search_request());
        }
        for r in asks {
            // Of the box's own conversation: a card's is not the selected one.
            let channel = match self.ac.get(&r.composer).map(|u| u.pane) {
                Some(pane) if !pane.is_channel() => self.pane_channel(pane).map(str::to_string),
                _ => next.selected.clone(),
            };
            self.command(Command::AutocompleteSearch {
                composer: r.composer,
                seq: r.seq,
                query: r.query,
                channel,
            });
        }
    }

    /// The list that is open, for tests.
    #[cfg(feature = "test-support")]
    pub fn autocomplete_list(&self) -> Option<&Autocomplete> {
        self.ac.values().map(|u| &u.ac).find(|a| a.is_open())
    }
}

/// The list over the composer box, while one is open.
pub(super) fn popover(s: &State, t: &Theme) -> Option<El> {
    let (id, u) = s.ac_showing()?;
    let ac = &u.ac;
    let field = match u.new {
        true => s.new_msg.as_ref().map(|n| &n.text),
        false => s.composers.get(id),
    };
    let field_focused = field.is_some_and(|e| e.focused);
    let rows = ac.rows();
    let command = ac.trigger().is_some_and(|t| t.kind == TriggerKind::Command);
    let selected = ac.selected();
    let (row_h, max_h, width, radius) = if command {
        (COMMAND_ROW_H, COMMAND_MAX_H, COMMAND_WIDTH, COMMAND_RADIUS)
    } else {
        (ROW_H, MAX_H, WIDTH, RADIUS)
    };
    let heading = command.then(|| {
        row()
            .w_full()
            .pt(HEADING_PAD[0])
            .px(HEADING_PAD[1])
            .pb(HEADING_PAD[2])
            .child(
                text("Commands")
                    .font(TextStyle::new(SECONDARY_FONT, 700.0))
                    .color(t.text_secondary),
            )
    });
    let head_h = if command { 42.0 } else { BODY_PAD };
    let body_h = (head_h + rows.len() as f32 * row_h + BODY_PAD).min(max_h);
    let list = col()
        .key("autocomplete-list")
        .w_full()
        .h(body_h)
        .scroll(ScrollSpec::default())
        .child(
            col()
                .w_full()
                .pt(if command { 0.0 } else { BODY_PAD })
                .pb(BODY_PAD)
                .children(heading)
                .children(
                    rows.iter()
                        .enumerate()
                        .map(|(i, r)| row_view(s, t, i, r, i == selected, field_focused)),
                ),
        );
    let surface = col()
        .key("autocomplete")
        .role("listbox")
        .label("Suggestions")
        .w(width)
        .h(HELP_H + body_h)
        .radius(radius)
        .fill(t.pane_bg_raised)
        .border(1.0, t.popup_ring)
        .padding(1.0)
        .shadow(4.0, 12.0, t.modal_shadow)
        .clip_soft(0.0)
        .child(help_bar(s, t))
        .child(list);
    let anchor = format!("{}composer", u.pane.prefix());
    let placed = FloatingPlacement::new(Placement::TopStart)
        .gap(ANCHOR_GAP)
        .apply(surface, &anchor);
    Some(appear_now(placed))
}

/// The bar of key hints on top, or the offline line.
fn help_bar(s: &State, t: &Theme) -> El {
    let hint = |label: &'static str| {
        text(label)
            .font(TextStyle::new(HELP_FONT, 400.0))
            .color(t.text_secondary)
    };
    let bar = row()
        .key("autocomplete-help")
        .w_full()
        .h(HELP_H)
        .px(HELP_PAD_X)
        .gap(HELP_GAP)
        .center_y()
        .border_sides([0.0, 0.0, HAIRLINE, 0.0], t.divider);
    if s.view.status == Status::Offline {
        return bar.child(hint(OFFLINE_HELP));
    }
    bar.child(hint("\u{2191} \u{2193} to navigate"))
        .child(hint("\u{21b5} to select"))
        .child(hint("esc to dismiss"))
}

/// One row; the selected one is filled and its text white.
fn row_view(s: &State, t: &Theme, i: usize, r: &AcRow, selected: bool, field_focused: bool) -> El {
    let (primary, secondary) = if selected {
        (t.send_text, t.send_text)
    } else {
        (t.text_body, t.text_secondary)
    };
    // An emoji row is its `:name:` in regular weight, the others bold.
    let weight = if r.kind == AcKind::Emoji {
        400.0
    } else {
        700.0
    };
    let name = |label: &str| {
        text(label.to_string())
            .font(TextStyle::new(PRIMARY_FONT, weight))
            .color(primary)
            .truncate()
    };
    let note = |label: &str| {
        text(label.to_string())
            .font(TextStyle::new(SECONDARY_FONT, 400.0))
            .color(secondary)
            .truncate()
    };
    let lead = lead_icon(s, t, r, selected, primary);
    let body = if r.kind == AcKind::Command {
        let top = row()
            .gap(ROW_GAP)
            .child(name(&r.primary))
            .children(r.hint.as_deref().map(note));
        col()
            .grow(1.0)
            .min_w(0.0)
            .child(top)
            .children(r.secondary.as_deref().map(note))
    } else {
        let line = row().grow(1.0).min_w(0.0).gap(ROW_GAP).center_y();
        let key = format!("ac-status-{}", r.key);
        let named = profile::with_status(s, name(&r.primary), r.status.as_ref(), key, t);
        let line = line.child(named);
        // An emoji row is its glyph and `:name:`; the others carry a second text.
        match r.kind {
            AcKind::Emoji => line,
            _ => line.children(r.secondary.as_deref().map(note)),
        }
    };
    let h = if r.kind == AcKind::Command {
        COMMAND_ROW_H
    } else {
        ROW_H
    };
    let frame = row()
        .key(row_key(i))
        .role("option")
        .label(r.spoken().into_owned())
        .w_full()
        .h(h)
        .px(ROW_PAD_X)
        .gap(if r.kind == AcKind::Command {
            12.0
        } else {
            ROW_GAP
        })
        .center_y()
        // The row's name says all these show.
        .child(lead.a11y_hidden())
        .child(body.a11y_hidden())
        .children(r.context.as_deref().map(|c| note(c).a11y_hidden()));
    let frame = active_option(frame, selected, field_focused);
    let (frame, hover) = if selected {
        (frame.fill(t.accent_blue), rune::Color::TRANSPARENT)
    } else {
        (frame, t.hover_pane)
    };
    clickable(frame, hover, Some(move |s: &mut State| s.ac_click(i)))
}

/// The row's picture: avatar, glyph, emoji or command tile.
fn lead_icon(s: &State, t: &Theme, r: &AcRow, selected: bool, ink: rune::Color) -> El {
    match &r.icon {
        AcIcon::Avatar {
            avatar: key,
            tile,
            presence,
        } => {
            let picture = avatar::tile(
                s,
                key.as_ref(),
                tile.clone(),
                AVATAR,
                AVATAR_RADIUS,
                10.0,
                (t.badge_text, t.badge_bg),
            );
            let dot = avatar::Dot {
                place: avatar::Place::Pane,
                size: PRESENCE_DOT_LARGE,
                ring: 0.0,
                ring_color: if selected {
                    t.accent_blue
                } else {
                    t.pane_bg_raised
                },
                away_ink: ink,
            };
            let dot = dot.on_blue(selected, *presence, t.on_accent);
            avatar::with_presence(&format!("ac-{}", r.key), picture, AVATAR, *presence, dot, t)
        }
        AcIcon::Channel { private: true } => {
            glyph_box(icon(&icons::LOCK_16, CHANNEL_GLYPH).color(ink))
        }
        AcIcon::Channel { private: false } => glyph_box(
            text("#")
                .font(TextStyle::new(PRIMARY_FONT, 700.0))
                .color(ink),
        ),
        AcIcon::Group | AcIcon::Broadcast => {
            glyph_box(icon(&icons::MENTION_16, CHANNEL_GLYPH).color(ink))
        }
        AcIcon::Emoji { unicode, image } => match (unicode, image) {
            (Some(u), _) => glyph_box(
                text(u.clone())
                    .font(TextStyle::new(GLYPH, 400.0))
                    .color(t.text_body),
            ),
            (None, Some(key)) => {
                let b = el().size(GLYPH, GLYPH).role("img").label(r.primary.clone());
                match s.image_sized(key, GLYPH) {
                    Some(img) => b
                        .key(format!("ac-emoji-image-{}", r.key))
                        .pixels_fit(img.pixels(), SurfaceFit::Fit),
                    None => b
                        .key(format!("ac-emoji-box-{}", r.key))
                        .radius(AVATAR_RADIUS)
                        .fill(t.hover_pane),
                }
            }
            (None, None) => glyph_box(text(String::new())),
        },
        AcIcon::Command => el()
            .size(TILE, TILE)
            .radius(TILE_RADIUS)
            .fill(if selected {
                t.rail_selected_tile
            } else {
                t.popup_ring
            })
            .center()
            .child(icon(&icons::SLASH, GLYPH - 2.0).color(ink)),
    }
}

/// A fixed box for a text glyph, so rows line up.
fn glyph_box(content: El) -> El {
    row().size(GLYPH, GLYPH).center().child(content)
}
