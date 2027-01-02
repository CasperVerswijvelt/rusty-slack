//! The GIFs tab of a composer's picker (slack-ui.md "GIF picker"): a search field over a grid of
//! GIFs from `slack-core` (`ViewState::gifs`), the featured ones without a query. A picked GIF
//! waits in the composer's strip. The popover around it is `emoji_picker`'s.

use super::{
    Pane, State, bounds,
    clickable::clickable,
    emoji_picker::{Picker, Tab, Target, search_box},
    empty, list_counts,
    motion::Motion,
    pick_list,
    switcher::fade_through,
    theme::*,
    views::info_in,
};
use rune::{
    El, GrowthSpec, Key, KeyEvent, Mods, Spring, SurfaceFit, TextEdit, TextStyle, Tx, col,
    edit_access_opt, el, row, text, text_input,
};
use slack_core::{
    Command, GifCommand, GifResults, GifStatus, GifTile, GridAt, GridKey, ViewState,
    gif_count_label, grid_step,
};
use std::borrow::Cow;
use std::sync::Arc;
use std::time::Duration;

const SEARCH_KEY: &str = "gif-search";
const PLACEHOLDER: &str = "Search all GIFs on Giphy";
const COLUMNS: usize = 3;
/// Rows of empty tiles while a search runs: the grid's height.
const LOADING_ROWS: usize = 4;

impl State {
    /// Opens the picker on its GIFs tab with `query` typed, hanging from `anchor`.
    pub(super) fn open_gif_picker(&mut self, pane: Pane, anchor: String, query: String) {
        self.menu = None;
        self.conv_ui_mut(pane).msg_focus = None;
        let mut p = Picker::new(Target::Composer(pane), anchor, &self.view);
        p.gif_search = TextEdit::new(query);
        self.picker = Some(p);
        self.show_picker_tab(Tab::Gifs);
    }

    /// The picker's tab `tab`, its search field focused.
    pub(super) fn show_picker_tab(&mut self, tab: Tab) {
        let Some(p) = self.picker.as_mut() else {
            return;
        };
        p.tab = tab;
        p.search.focused = tab == Tab::Emoji;
        p.gif_search.focused = tab == Tab::Gifs;
        let held = self
            .picker
            .as_ref()
            .and_then(|p| shown(p, &self.view))
            .is_some_and(|r| r.status == GifStatus::Ready);
        if tab == Tab::Gifs && !held {
            self.search_gifs();
        }
    }

    /// `/gif`: opens the picker of the pane whose composer ran it, once per command.
    pub(super) fn take_gif_open(&mut self, view: &ViewState) {
        let Some(open) = &view.gif_open else {
            return;
        };
        if open.seq == self.gif_seq {
            return;
        }
        self.gif_seq = open.seq;
        let cards = self.cards.borrow().clone();
        let pane = self
            .box_panes()
            .into_iter()
            .find(|p| info_in(&cards, view, p.slot).is_some_and(|i| i.id == open.key));
        let asked = self.takes_slash(open.window.as_deref());
        if let Some(pane) = pane.filter(|_| asked && !(self.taking_hidden && self.in_main())) {
            let anchor = format!("{}composer-emoji", pane.prefix());
            self.open_gif_picker(pane, anchor, open.query.clone());
        }
    }

    /// Asks core for what the search field says.
    fn search_gifs(&mut self) {
        if let Some(p) = self.picker.as_mut() {
            let query = p.gif_search.text.trim().to_string();
            p.gif_asked = query.clone();
            p.gif_active = None;
            self.command(Command::Gif(GifCommand::Search { query }));
        }
    }

    /// The search field changed; a space at either end asks for nothing new.
    fn gif_query_changed(&mut self) {
        let same = |p: &Picker| p.gif_search.text.trim() == p.gif_asked;
        if !self.picker.as_ref().is_some_and(same) {
            self.search_gifs();
        }
    }

    fn clear_gif_search(&mut self) {
        if let Some(p) = self.picker.as_mut() {
            p.gif_search = TextEdit::default();
            p.gif_search.focused = true;
        }
        self.search_gifs();
    }

    /// What the open GIFs tab shows: another id fades through (tiles, failed, none, the GIFs).
    pub(super) fn gif_list_id(&self) -> Option<String> {
        let p = self.picker.as_ref().filter(|p| p.tab == Tab::Gifs)?;
        Some(content_id(shown(p, &self.view)))
    }

    /// Enter in the search field: the GIF the arrows are on, else the first of what it found,
    /// none without a query.
    fn pick_first_gif(&mut self) {
        let Some(p) = self.picker.as_ref() else {
            return;
        };
        let searched = !p.gif_search.text.trim().is_empty();
        let at = p.gif_active.or(searched.then_some(0));
        let results = shown(p, &self.view);
        let tile = results.zip(at).and_then(|(r, i)| r.tiles.get(i)).cloned();
        if let Some(tile) = tile {
            self.pick_gif(&tile);
        }
    }

    /// An arrow in the search field, as in the emoji grid: Up and Down always move between the
    /// GIFs, Left and Right only once one is active, else they move the caret.
    fn gif_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        let key = match ev.key {
            Key::Up => GridKey::Up,
            Key::Down => GridKey::Down,
            Key::Left => GridKey::Left,
            Key::Right => GridKey::Right,
            _ => return false,
        };
        let results = self.picker.as_ref().and_then(|p| shown(p, &self.view));
        let len = results.map_or(0, |r| r.tiles.len());
        let Some(p) = self.picker.as_mut() else {
            return false;
        };
        let sideways = matches!(key, GridKey::Left | GridKey::Right);
        if ev.mods != Mods::NONE || len == 0 || (sideways && p.gif_active.is_none()) {
            return false;
        }
        let row_len = |row: usize| len.saturating_sub(row * COLUMNS).min(COLUMNS);
        let next = match p.gif_active {
            None => 0,
            Some(i) => {
                let at = GridAt {
                    row: i / COLUMNS,
                    col: i % COLUMNS,
                };
                let to = grid_step(len.div_ceil(COLUMNS), row_len, at, key);
                to.map_or(i, |to| to.row * COLUMNS + to.in_row(row_len(to.row)))
            }
        };
        p.gif_active = Some(next);
        tx.scroll_into_view(format!("gif-row-{}", next / COLUMNS));
        true
    }

    /// Says what the GIF tab shows once it has its answer: the count, none or the failure.
    pub(super) fn say_gifs(&mut self, tx: &mut Tx) {
        let open = self.picker.as_ref().filter(|p| p.tab == Tab::Gifs);
        let said = open.and_then(|p| {
            let r = shown(p, &self.view)?;
            let words = gif_count_label(r.status, r.tiles.len())?;
            Some((r.query.clone(), words))
        });
        let Some(p) = self.picker.as_mut() else {
            return;
        };
        if p.gif_said == said {
            return;
        }
        p.gif_said.clone_from(&said);
        if let Some((_, words)) = said {
            self.say_words(words, tx);
        }
    }

    /// Attaches `tile` to the composer the picker belongs to, which gets the focus back.
    fn pick_gif(&mut self, tile: &GifTile) {
        let key = self
            .picker
            .as_ref()
            .and_then(|p| self.pane_info(p.pane()?))
            .map(|i| i.id);
        self.close_picker();
        if let Some(key) = key {
            self.command(Command::Gif(GifCommand::Attach {
                key,
                tile: tile.clone(),
            }));
        }
    }
}

/// The results held for what the search field says; none of an older query.
fn shown<'a>(p: &Picker, v: &'a ViewState) -> Option<&'a Arc<GifResults>> {
    v.gifs
        .as_ref()
        .filter(|r| r.query == p.gif_search.text.trim())
}

fn content_id(results: Option<&Arc<GifResults>>) -> String {
    match results.map(|r| (r.status, r)) {
        Some((GifStatus::Ready, r)) if r.tiles.is_empty() => "gif-none".into(),
        // By the query: another search starts at the top.
        Some((GifStatus::Ready, r)) => format!("gif-grid-{}", r.query),
        Some((GifStatus::Failed, _)) => "gif-failed".into(),
        Some((GifStatus::Loading, _)) | None => "gif-loading".into(),
    }
}

/// The tab's content: the search field and the grid, or why there is none.
pub(super) fn body(s: &State, p: &Picker, t: &Theme) -> Vec<El> {
    let field = text_input(&p.gif_search, TextStyle::new(PICKER_SEARCH_FONT, 400.0))
        .key(SEARCH_KEY)
        .grow(1.0)
        .color(t.text_body)
        .placeholder(PLACEHOLDER, t.text_tertiary)
        .no_focus_ring()
        .label(PLACEHOLDER)
        // The grid's owner: a reader follows the arrows from here.
        .role("combobox")
        .on_edit_opt(edit_access_opt(|s: &mut State| {
            s.picker.as_mut().map(|p| &mut p.gif_search)
        }))
        .on_key_preview(|s: &mut State, ev: &KeyEvent, tx: &mut Tx| s.gif_key(ev, tx))
        .on_submit(|s: &mut State, _: &mut Tx| s.pick_first_gif());
    let field = list_counts::counted(field, |s, tx| {
        // Typing lands at once unless asked: the results fade to the empty tiles.
        tx.animated();
        s.gif_query_changed();
    });
    let results = shown(p, &s.view);
    let listed = results.is_some_and(|r| r.status == GifStatus::Ready && !r.tiles.is_empty());
    let field = field.expanded(listed);
    let field = match listed {
        true => field.controls(content_id(results)),
        false => field,
    };
    let header = col()
        .w_full()
        .px(GIF_PICKER_PAD)
        .py(GIF_PICKER_PAD)
        .child(search_box(field, t));
    let content = match results.map(|r| (r.status, r)) {
        Some((GifStatus::Ready, r)) if r.tiles.is_empty() => note(
            "No GIFs to show",
            "You've stumped the GIF search. Impressive.",
            clear_button(t),
            t,
        ),
        Some((GifStatus::Ready, r)) => grid(r, t),
        Some((GifStatus::Failed, _)) => note(
            "Couldn't load GIFs.",
            "Try again in a moment.",
            empty::retry_button("gif-note-button", t, Some(State::search_gifs)),
            t,
        ),
        Some((GifStatus::Loading, _)) | None => loading(t),
    };
    let content = fade_through(content_id(results), content)
        .w_full()
        .grow(1.0)
        .min_h(0.0);
    vec![header, content]
}

fn tile_row() -> El {
    row()
        .w_full()
        .h(GIF_TILE_H)
        .mb(GIF_TILE_GAP)
        .gap(GIF_TILE_GAP)
}

/// A tile's box: a third of the row, whatever its GIF's shape.
fn tile_box() -> El {
    el().grow(1.0)
        .w(0.0)
        .h(GIF_TILE_H)
        .radius(GIF_TILE_RADIUS)
        .clip_rounded(GIF_TILE_RADIUS)
}

fn loading(t: &Theme) -> El {
    col()
        .w_full()
        .h(0.0)
        .grow(1.0)
        .px(GIF_PICKER_PAD)
        .clip_soft(0.0)
        .children(
            (0..LOADING_ROWS)
                .map(|_| tile_row().children((0..COLUMNS).map(|_| tile_box().fill(t.hover_pane)))),
        )
}

/// Only the rows near the viewport are built, so only their GIFs load and play.
fn grid(r: &Arc<GifResults>, t: &Theme) -> El {
    let (r, t) = (r.clone(), *t);
    let growth = GrowthSpec {
        spring: Spring::NONE,
        ..GrowthSpec::default()
    };
    let frame = col()
        .role("listbox")
        .label("GIFs")
        .w_full()
        .grow(1.0)
        .px(GIF_PICKER_PAD);
    bounds::scrolling(frame).child(col().key("gif-rows").w_full().growth(growth).virtual_rows(
        r.tiles.len().div_ceil(COLUMNS),
        GIF_TILE_H + GIF_TILE_GAP,
        |_: &State, i| Cow::Owned(format!("gif-row-{i}")),
        move |s: &State, i| {
            let at = i * COLUMNS;
            let tiles = (at..at + COLUMNS).map(|i| match r.tiles.get(i) {
                Some(g) => tile(s, i, g, &t),
                None => tile_box(),
            });
            tile_row().children(tiles)
        },
    ))
}

fn tile(s: &State, i: usize, g: &GifTile, t: &Theme) -> El {
    let fill = || el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0));
    let picture = match s.message_image(&g.picture, 0.0) {
        Some(img) => fill().pixels_fit(img.pixels(), SurfaceFit::Fill),
        None => fill().fill(t.hover_pane),
    };
    let fade = Motion::fade(Motion::SHORT, Duration::ZERO);
    let picked = g.clone();
    let (active, focused) = s.picker.as_ref().map_or((false, false), |p| {
        (p.gif_active == Some(i), p.gif_search.focused)
    });
    let mut frame = s
        .plays_on_hover(tile_box(), &g.picture)
        .key(format!("gif-tile-{i}"))
        .role("option")
        .label(g.gif.alt.clone())
        .hover_group()
        .child(
            picture
                .group_opacity(1.0, GIF_TILE_HOVER_OPACITY)
                .group_motion(fade, fade),
        )
        .child(fill().radius(GIF_TILE_RADIUS).border(1.0, t.preview_edge));
    if active {
        frame = frame.child(fill().radius(GIF_TILE_RADIUS).border(2.0, t.focus_ring));
    }
    clickable(
        pick_list::active_option(frame, active, focused),
        t.hover_pane,
        Some(move |s: &mut State| s.pick_gif(&picked)),
    )
    // Not a Tab stop: the arrows move over the GIFs from the search field.
    .focusable(false)
}

/// Why there is no grid, and the button that may bring one.
fn note(title: &str, words: &str, button: El, t: &Theme) -> El {
    col()
        .w_full()
        .grow(1.0)
        .center()
        .gap(GIF_PICKER_PAD)
        .child(
            text(title.to_string())
                .font(TextStyle::new(BODY_FONT, 700.0))
                .color(t.text_strong),
        )
        .child(
            text(words.to_string())
                .font(TextStyle::new(PICKER_SEARCH_FONT, 400.0))
                .color(t.text_secondary),
        )
        .child(button)
}

fn clear_button(t: &Theme) -> El {
    let label = "Clear Search";
    clickable(
        row()
            .key("gif-note-button")
            .role("button")
            .label(label)
            .px(GIF_PICKER_PAD)
            .h(PICKER_SEARCH_H)
            .radius(PICKER_SEARCH_RADIUS)
            .border(1.0, t.composer_border)
            .center()
            .child(
                text(label)
                    .font(TextStyle::new(PICKER_SEARCH_FONT, 700.0))
                    .color(t.text_body),
            ),
        t.hover_pane,
        Some(State::clear_gif_search),
    )
}
