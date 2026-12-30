//! Files and GIFs on their way into a message: the strip above a composer's text, the file dialog (Cmd+O
//! and the "+" menu), drops on a pane and pastes. What is pending, its progress and whether Send
//! may go come from `slack-core` (`ViewState::pending_files`); this draws it and sends commands.
//! Sizes are in design units (slack-ui.md "Composer file preview strip and upload progress"):
//! the tile sizes are derived at 100%, so they are not `z`-scaled.

use super::richtext_edit::{doc_from_edit, edit_from_doc, empty_edit};
use super::{
    Pane, Slot, State,
    clickable::{Grow, roomy_inner},
    composer_room, icons,
    menu::{Anchor, Item, Menu},
    motion::Motion,
    pending_edit::{self, TILE_GAP},
    switcher::fade_through_slot,
    theme::*,
    viewer::{RING_EDGE, dark_ring},
};
use rune::{
    ClipboardContent, Color, El, FileDialogOptions, ScrollSpec, SurfaceFit, TextStyle, Tx, col, el,
    icon, row, text,
};
use rune_kit::{FloatingPlacement, Placement};
use slack_core::record::{RECORD_AUDIO_LABEL, RECORD_VIDEO_LABEL, RecordKind};
use slack_core::{
    Command, Doc, FileClass, NEW_MESSAGE_KEY, PendingFileRow, PendingGif, PendingStrip, ViewState,
    merge_restore_doc,
};
use std::path::PathBuf;
use std::time::Duration;

pub(super) const TILE: f32 = 72.0;
const TILE_RADIUS: f32 = 8.0;
/// A picture tile's corner radius (the file card keeps [`TILE_RADIUS`]).
pub(super) const PICTURE_RADIUS: f32 = 4.0;
pub(super) const STRIP_PAD: f32 = 12.0;
/// Room above the tiles for their focus ring inside the viewport they scroll in.
const RING_PAD: f32 = 4.0;
/// A file card: up to this wide, a 40 px type icon on the left.
const CARD_W: f32 = 240.0;
pub(super) const CARD_ICON: f32 = 40.0;
const CARD_PAD: f32 = 12.0;
const CARD_GAP: f32 = 10.0;
/// What Retry is pressed on above and below: 24 pt, and no further up than the name above it.
const RETRY_GROW: f32 = 2.0;
const RETRY_RADIUS: f32 = 10.0;
/// Retry's height.
const RETRY_H: f32 = 20.0;
/// Slack's dark round remove button.
pub(super) const REMOVE_FILL: u32 = 0x1d1c1dff;
pub(super) const REMOVE: f32 = 20.0;
const REMOVE_GLYPH: f32 = 10.0;
/// What Remove is pressed on beyond its circle, to make 24 pt.
pub(super) const REMOVE_GROW: f32 = 2.0;
const BAR_H: f32 = 3.0;
impl State {
    /// The pane a file command applies to: the one whose message or composer has the focus, the
    /// channel's otherwise.
    fn upload_pane(&self) -> Pane {
        if let Some(card) = self.in_card_box() {
            return card;
        }
        if let Some((pane, ..)) = &self.open.msg_focus {
            return *pane;
        }
        let thread = self
            .composer_of(self.pane(Slot::Thread))
            .is_some_and(|c| c.focused);
        // A thread over the channel is the only composer in sight.
        if thread || self.thread_full() {
            self.pane(Slot::Thread)
        } else {
            self.pane(Slot::Channel)
        }
    }

    /// The composer key `pane` attaches to, `None` when it has no composer to take files (no
    /// conversation, or a thread covers it). The New message pane covers the channel's.
    pub(super) fn upload_key(&self, pane: Pane) -> Option<String> {
        if pane.is_channel() && self.pane_full() {
            return None;
        }
        if pane.is_channel() && self.new_msg.is_some() {
            return Some(NEW_MESSAGE_KEY.into());
        }
        // The join bar stands where the box would be, and the "Files and links" tab hides
        // both: nothing goes into it.
        if self.composer_bar(pane).is_some() || (pane.is_channel() && self.files_tab(pane)) {
            return None;
        }
        // A card with no box has nowhere to show them.
        if pane.is_card() && !self.has_box(pane) {
            return None;
        }
        self.pane_info(pane).map(|p| p.id)
    }

    /// Cmd+O: the file dialog for the focused composer. False when there is none.
    pub(super) fn upload_key_pressed(&mut self, tx: &mut Tx) -> bool {
        if self.modal_open() {
            return false;
        }
        let pane = self.upload_pane();
        // A pane view covering the conversation hides its composer, not a card's or the thread's.
        if self.view_shown() && self.new_msg.is_none() && pane.is_channel() {
            return false;
        }
        self.open_upload_dialog(pane, tx)
    }

    /// "+" was clicked: another click there, as soon as a double click's, opens the file
    /// chooser.
    pub(super) fn plus_clicked(&mut self, pane: Pane, tx: &Tx) {
        self.plus_click = (!tx.by_keys()).then(|| (pane, tx.clock()));
    }

    /// The part of the open upload menu that lies over its "+": the menu takes every press, so
    /// the box's own button cannot hear a second click.
    pub(super) fn plus_cover(&self) -> Option<El> {
        let (pane, then) = self.plus_click?;
        let cover = col()
            .key("upload-menu-again")
            .size(COMPOSER_PLUS_W, COMPOSER_PLUS_H)
            // For the pointer alone: the menu's own items do the same by the keys.
            .a11y_hidden()
            .on_press(move |s: &mut State, tx: &mut Tx| {
                s.menu = None;
                if tx.clock() - then <= tx.double_click_interval() {
                    s.open_upload_dialog(pane, tx);
                }
            })
            .focusable(false);
        // Over the button itself: below it, pulled up by its height.
        let anchor = format!("{}composer-plus", pane.prefix());
        let placed = FloatingPlacement::new(Placement::BottomStart).gap(-COMPOSER_PLUS_H);
        Some(placed.apply(cover, &anchor))
    }

    /// Opens the file dialog; the files chosen go to `pane`'s composer as of now.
    pub(super) fn open_upload_dialog(&mut self, pane: Pane, tx: &mut Tx) -> bool {
        let Some(key) = self.upload_key(pane) else {
            return false;
        };
        let options = FileDialogOptions {
            title: "Upload from your computer".into(),
            ..FileDialogOptions::default()
        };
        tx.open_files(options, move |s: &mut State, res, _: &mut Tx| match res {
            Ok(Some(paths)) => s.attach_paths(key, paths),
            Ok(None) => {}
            Err(_) => s.file_dialog_failed(),
        });
        true
    }

    /// The "+" button's menu: GIFs when the workspace has them on, upload, and the two clips a
    /// narrow composer has no buttons for. GIF is disabled in the New message pane, which has no
    /// conversation to hold one yet, and next to files.
    pub(super) fn open_upload_menu(&mut self, pane: Pane, by_key: bool) {
        let anchor = Anchor::Element {
            key: format!("{}composer-plus", pane.prefix()),
            placement: Placement::TopStart,
            gap: MENU_GAP,
        };
        let item = Item::new("upload-computer", "Upload from your computer")
            .icon(&icons::FILE)
            .on(move |s: &mut State, tx: &mut Tx| {
                s.open_upload_dialog(pane, tx);
            });
        let composer = self.upload_key(pane);
        let record = |item: Item, kind: RecordKind| {
            let item = item.tip(self.record_help(kind));
            let composer = composer.clone();
            let Some(id) = composer.filter(|id| self.can_record_kind(id, kind)) else {
                return item;
            };
            let opener = format!("{}composer-plus", pane.prefix());
            item.on(move |s: &mut State, tx: &mut Tx| s.record_pressed(&id, kind, &opener, tx))
        };
        let video = Item::new("record-video", RECORD_VIDEO_LABEL).icon(&icons::VIDEO);
        let audio = Item::new("record-audio", RECORD_AUDIO_LABEL).icon(&icons::MIC);
        let mut items = vec![
            item,
            self.snippet_item(pane),
            record(video, RecordKind::Video),
            record(audio, RecordKind::Voice),
        ];
        if self.view.gifs_allowed {
            let mut gif = Item::new("attach-gif", "GIF").icon(&icons::GIF);
            let files = self
                .upload_key(pane)
                .and_then(|key| self.view.pending_files.get(&key))
                .is_some_and(|p| !p.files.is_empty());
            if (self.new_msg.is_none() || pane.is_reply()) && !files {
                gif = gif.on(move |s: &mut State, _: &mut Tx| {
                    let anchor = format!("{}composer-plus", pane.prefix());
                    s.open_gif_picker(pane, anchor, String::new());
                });
            }
            items.insert(0, gif);
        }
        let key = self.upload_key(pane);
        items.extend(self.save_draft_items(pane, key));
        let menu = Menu::new("upload-menu", anchor, items);
        self.open_menu(if by_key { menu.keyed() } else { menu });
    }

    fn attach_paths(&mut self, key: String, paths: Vec<PathBuf>) {
        // The pane may have closed under an open file dialog.
        if !paths.is_empty() && (key != NEW_MESSAGE_KEY || self.new_msg.is_some()) {
            self.command(Command::AttachFiles { key, paths });
        }
    }

    /// Files dropped on `pane`.
    pub(super) fn files_dropped(&mut self, pane: Pane, paths: &[PathBuf]) {
        self.conv_ui_mut(pane).drop_hover = None;
        if let Some(key) = self.upload_key(pane) {
            self.attach_paths(key, paths.to_vec());
        }
    }

    /// A file drag entered or left `pane`.
    pub(super) fn drop_hovered(&mut self, pane: Pane, on: bool) {
        if on {
            self.conv_ui_mut(pane).drop_hover = self.upload_key(pane).map(|_| pane);
        } else if self.conv_ui(pane).drop_hover == Some(pane) {
            self.conv_ui_mut(pane).drop_hover = None;
        }
    }

    /// A paste into `pane`'s composer: files or an image attach and the paste is taken; text
    /// goes on into the field.
    pub(super) fn paste_files(&mut self, pane: Pane, c: &ClipboardContent) -> bool {
        let Some(key) = self.upload_key(pane) else {
            return false;
        };
        // Text next to an image (a copied cell) pastes as text.
        if c.files().is_empty() && !c.text().is_empty() {
            return false;
        }
        if !c.files().is_empty() {
            self.attach_paths(key, c.files().to_vec());
        } else if let Some(img) = c.image() {
            self.command(Command::AttachBytes {
                key,
                name: None,
                bytes: img.png().to_vec(),
                mime: "image/png".into(),
            });
        } else {
            return false;
        }
        true
    }

    /// What Send may do for composer `id`: `None` without pending files or GIFs (text
    /// decides), else whether they may go.
    pub(super) fn files_gate(&self, id: &str) -> Option<bool> {
        let p = self.view.pending_files.get(id)?;
        (!p.is_empty()).then_some(p.can_send_files)
    }

    /// Empties the composer a scheduled message came from, once per `seq`, when it still holds
    /// the text that was scheduled (typing since is kept).
    pub(super) fn apply_cleared(&mut self, view: &ViewState) {
        let Some(c) = &view.composer_cleared else {
            return;
        };
        if self.cleared == Some(c.seq) {
            return;
        }
        self.cleared = Some(c.seq);
        let e = self.composer_mut(&c.key);
        let scheduled = c.doc.clone().unwrap_or_else(|| Doc::from_draft(&c.text));
        // What was scheduled has its last emoticon converted; the box may not.
        let held = doc_from_edit(e);
        if held == scheduled || slack_core::emoticons::sent(&held) == scheduled {
            let focused = e.focused;
            *e = empty_edit();
            e.focused = focused;
            self.draft_edited(&c.key);
        }
    }

    /// Puts the text of each failed send or slash command back into its composer, once per
    /// `seq`, after what is there ([`merge_restore_doc`]). The caret stays where it was in
    /// what was typed; the composer's own state is the app's.
    pub(super) fn apply_restore(&mut self, view: &ViewState) {
        let mut back: Vec<(&str, Doc)> = Vec::new();
        for r in view.composer_restores.iter() {
            if r.seq <= self.restored {
                continue;
            }
            self.restored = r.seq;
            let doc = r.doc.clone().unwrap_or_else(|| Doc::from_draft(&r.text));
            match back.iter_mut().find(|(key, _)| *key == r.key) {
                Some((_, all)) => *all = merge_restore_doc(all, &doc),
                None => back.push((&r.key, doc)),
            }
        }
        for (key, restored) in back {
            self.merge_back(key, &restored, view);
        }
    }

    /// Puts unsent text back into composer `key`, keeping what was typed since.
    pub(super) fn merge_back(&mut self, key: &str, restored: &Doc, view: &ViewState) {
        if key == NEW_MESSAGE_KEY {
            return self.merge_new_message(restored, view);
        }
        // A composer not opened yet starts from its stored draft.
        let e = self.composer_with(key, view);
        let (focused, anchor, focus) = (e.focused, e.anchor, e.focus);
        let own = doc_from_edit(e);
        *e = edit_from_doc(&merge_restore_doc(&own, restored), &view.pill_names);
        e.focused = focused;
        if !own.is_empty() {
            e.set_selection(anchor, focus);
        }
        self.draft_edited(key);
    }
}

/// The strip of composer `id`: a slot that grows and shrinks over `MEDIUM` as files come and go.
pub(super) fn strip(s: &State, t: &Theme, pane: Pane, id: &str, max_h: f32) -> El {
    let pre = pane.prefix();
    // A New message's text waits for its conversation with no file to show it by.
    let waiting = id == NEW_MESSAGE_KEY && s.new_msg.as_ref().is_some_and(|n| n.sending());
    let bare = PendingStrip {
        files: Vec::new(),
        gifs: Vec::new(),
        sending: true,
        can_send_files: false,
    };
    let content = s
        .view_state()
        .pending_files
        .get(id)
        .filter(|p| !p.is_empty())
        .or(waiting.then_some(&bare))
        .map(|p| {
            let tiles = composer_room::files(tiles(s, t, pre, id, p), pane);
            // In a low pane the tiles scroll.
            let view = col()
                .w_full()
                .mt(-RING_PAD)
                .max_h(max_h + RING_PAD)
                .scroll(ScrollSpec::default())
                .child(col().w_full().pt(RING_PAD).child(tiles));
            (
                format!("{pre}pending-strip"),
                composer_room::files_view(view, pane),
            )
        });
    fade_through_slot(content).w_full()
}

fn tiles(s: &State, t: &Theme, pre: &str, id: &str, p: &PendingStrip) -> El {
    let mut r = row()
        .w_full()
        .px(STRIP_PAD)
        .pb(STRIP_PAD)
        .gap(TILE_GAP)
        .flex_wrap()
        .items_center();
    for f in &p.files {
        let said = slack_core::pending_said_name(&p.files, f);
        r = r.child(tile(s, t, pre, id, f, &said, p.sending));
    }
    for g in &p.gifs {
        r = r.child(gif_tile(s, t, pre, id, g));
    }
    if p.sending {
        r = r.child(
            text("Sending")
                .key(format!("{pre}pending-sending"))
                .font(TextStyle::new(BODY_FONT, 400.0))
                .color(t.text_secondary),
        );
    }
    r
}

/// A picked GIF: a square thumbnail, its remove button always there.
fn gif_tile(s: &State, t: &Theme, pre: &str, id: &str, g: &PendingGif) -> El {
    let fill = || {
        el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .radius(PICTURE_RADIUS)
    };
    let picture = match s.image(&g.tile.picture) {
        Some(img) => fill().pixels_fit(img.pixels(), SurfaceFit::Fill),
        None => fill().fill(t.hover_pane),
    };
    let alt = &g.tile.gif.alt;
    el().key(format!("{pre}pending-{}", g.local_id))
        .label(alt.clone())
        .size(TILE, TILE)
        .radius(PICTURE_RADIUS)
        .clip_rounded(PICTURE_RADIUS)
        .child(picture)
        .child(fill().border(1.0, t.composer_border))
        .child(remove(t, pre, id, (g.local_id, alt), true, true))
}

/// One file: a square thumbnail for a picture, else a horizontal card. Both are `TILE` tall, with
/// the progress bar along the bottom edge inside.
fn tile(
    s: &State,
    t: &Theme,
    pre: &str,
    id: &str,
    f: &PendingFileRow,
    said: &str,
    sending: bool,
) -> El {
    let key = format!("{pre}pending-{}", f.local_id);
    let uploading = f.progress.is_some();
    let failed = f.failed.is_some();
    let picture = f.preview.is_some();
    let mut face = if picture {
        el().size(TILE, TILE)
    } else {
        row()
            .w(CARD_W)
            .h(TILE)
            .items_center()
            .gap(CARD_GAP)
            .px(CARD_PAD)
    };
    let radius = if picture { PICTURE_RADIUS } else { TILE_RADIUS };
    face = ground(t, face, radius).opacity_motion(Motion::fade(Motion::SHORT, Duration::ZERO));
    if picture {
        let opacity = if uploading { PENDING_OPACITY } else { 1.0 };
        face = face.children(preview(s, f).map(|img| img.opacity(opacity)));
    } else {
        face = face.child(card_body(t, pre, id, &key, f, said));
    }
    if failed && picture {
        face = face.child(error_mark(t));
        // Over a picture: the ring of the other controls over one.
        // Half way down, left of Remove and the pencil and above ALT.
        face = face.child(
            retry(t, pre, id, f, said, |b| dark_ring(b, RETRY_RADIUS, t)).pin(
                Some(ring_room(t)),
                None,
                None,
                Some((TILE - RETRY_H) / 2.0),
            ),
        );
    }
    // Over the picture, so the edge shows on a dark one too.
    let color = if failed { t.danger } else { t.composer_border };
    face = face.child(edge(radius, color));
    if uploading {
        let w = if picture { TILE } else { CARD_W };
        let fraction = f.progress.unwrap_or(0.0).clamp(0.0, 1.0);
        if picture {
            // A picture may be any colour: the bar's own ground.
            face = face.child(
                el().pin(Some(0.0), None, None, Some(0.0))
                    .w(w)
                    .h(BAR_H)
                    .radius(BAR_H / 2.0)
                    .fill(t.pane_bg),
            );
        }
        face = face.child(
            el().key(format!("{key}-bar"))
                .pin(Some(0.0), None, None, Some(0.0))
                .w(w * fraction)
                .h(BAR_H)
                .radius(BAR_H / 2.0)
                .fill(t.accent_blue)
                .role("progressbar")
                .label(slack_core::upload_bar_label(said))
                .range_value(f64::from(fraction), 0.0, 1.0),
        );
    }
    // While sending, Remove cancels the upload (core refuses once the post is on its way).
    // Hover-only, but always there on a failed file.
    let named = (f.local_id, said);
    face = face
        .children(f.alt.is_some().then(|| pending_edit::alt_mark(&key)))
        .child(remove(t, pre, id, named, failed, !f.completing))
        .child(pending_edit::edit_button(t, pre, f, said));
    let outer = el()
        .key(key)
        .role("listitem")
        .radius(radius)
        .focusable(true)
        .label(slack_core::upload_label(
            said,
            f.progress,
            failed,
            f.completing,
            sending,
            f.alt.is_some(),
        ))
        .hover_group()
        .opacity(if sending { PENDING_OPACITY } else { 1.0 })
        .child(face);
    pending_edit::movable(s, t, id, f, t.off_fill(outer))
}

/// The rounded ground of a tile's face.
pub(super) fn ground(t: &Theme, e: El, radius: f32) -> El {
    e.radius(radius).clip_rounded(radius).fill(t.pane_bg)
}

/// The image of a picture's tile, once it is loaded.
pub(super) fn preview(s: &State, f: &PendingFileRow) -> Option<El> {
    let img = f.preview.as_ref().and_then(|k| s.image(k))?;
    let fill = el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0));
    Some(
        fill.radius(PICTURE_RADIUS)
            .pixels_fit(img.pixels(), SurfaceFit::Fill),
    )
}

/// The 1 px edge over a tile's face.
pub(super) fn edge(radius: f32, color: Color) -> El {
    el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .radius(radius)
        .border(1.0, color)
}

/// A file's type icon on its colour.
pub(super) fn type_badge(t: &Theme, class: FileClass) -> El {
    let (glyph, fill) = match class {
        FileClass::Image => (&icons::FILE_IMAGE, t.file_image),
        FileClass::Pdf => (&icons::FILE, t.file_pdf),
        FileClass::Archive => (&icons::FILE_ARCHIVE, t.file_archive),
        FileClass::Document | FileClass::Code => (&icons::FILE, t.file_code),
        FileClass::Spreadsheet => (&icons::FILE, t.file_image),
        FileClass::Other => (&icons::FILE, t.text_tertiary),
    };
    el().size(CARD_ICON, CARD_ICON)
        .radius(8.0)
        .fill(fill)
        .center()
        .child(icon(glyph, 20.0).color(Color::WHITE))
}

/// A file card's inside: the type icon on the left, the name over the kind (or Retry).
fn card_body(t: &Theme, pre: &str, id: &str, key: &str, f: &PendingFileRow, said: &str) -> El {
    let badge = type_badge(t, f.class);
    let second = match &f.failed {
        Some(why) => row()
            .items_center()
            .gap(6.0)
            .child(
                text(why.clone())
                    .key(format!("{key}-why"))
                    .font(TextStyle::new(12.0, 400.0))
                    .color(t.danger)
                    .wrap()
                    .max_lines(2)
                    .min_w(0.0)
                    .grow(1.0)
                    .shrink(),
            )
            .child(retry(t, pre, id, f, said, |b| t.off_fill(b))),
        None => row().child(
            text(f.kind_label.clone())
                .font(TextStyle::new(12.0, 400.0))
                .color(t.text_tertiary)
                .truncate(),
        ),
    };
    let mut lines = col().w(0.0).grow(1.0).min_w(0.0).gap(2.0).child(
        text(f.title.clone())
            .key(format!("{key}-name"))
            .font(TextStyle::new(13.0, 700.0))
            .color(t.text_strong)
            .truncate(),
    );
    lines = lines.child(second);
    row()
        .w(0.0)
        .grow(1.0)
        .items_center()
        .gap(CARD_GAP)
        .child(badge)
        .child(lines)
}

/// The small red mark of a failed picture upload, on its corner. A file card has no mark: its
/// outline, the reason and Retry say it.
fn error_mark(t: &Theme) -> El {
    row()
        .pin(Some(4.0), Some(4.0), None, None)
        .size(14.0, 14.0)
        .radius(7.0)
        .center()
        .fill(t.danger_fill)
        .border(1.0, t.pane_bg)
        .child(
            text("!")
                .font(TextStyle::new(10.0, 900.0))
                .color(Color::WHITE),
        )
}

/// How far inside a tile a control keeps, so its whole focus ring shows within the 1 px edge.
pub(super) fn ring_room(t: &Theme) -> f32 {
    RING_W + RING_EDGE + t.ring_offset + 1.0
}

/// The remove button at the tile's top right, shown while the pointer is over the tile or, with
/// `always`, at all times: Slack's dark round button with a white X.
fn remove(
    t: &Theme,
    pre: &str,
    id: &str,
    (local_id, name): (u64, &str),
    always: bool,
    enabled: bool,
) -> El {
    let key = id.to_string();
    let fade_in = Motion::fade(Motion::SHORT, Duration::ZERO);
    // The tile clips: the ring is drawn on the circle, not on the larger target around it.
    let inset = ring_room(t);
    let target = row()
        .key(format!("{pre}pending-remove-{local_id}"))
        .role("button")
        .label(format!("Remove {name}"))
        .help(format!("Remove {name}"))
        .pin(None, Some(inset), Some(inset), None);
    let drawn = row()
        .size(REMOVE, REMOVE)
        .center()
        .fill(Color::srgba(REMOVE_FILL))
        .child(icon(&icons::CLOSE_11, REMOVE_GLYPH).color(Color::WHITE));
    let target = if always {
        target
    } else {
        target
            .group_opacity(0.0, 1.0)
            .group_motion(Motion::fade(Motion::INSTANT, Duration::ZERO), fade_in)
    };
    // Up and to the right only: the name is right under the circle.
    let grow = Grow {
        left: 0.0,
        right: 2.0 * REMOVE_GROW,
        top: 2.0 * REMOVE_GROW,
        bottom: 0.0,
    };
    roomy_inner(
        target,
        dark_ring(drawn, REMOVE / 2.0, t),
        grow,
        REMOVE / 2.0,
        Color::srgba(0xffffff28),
        // Core refuses while the post completes: the button is disabled then.
        enabled.then_some(move |s: &mut State, tx: &mut Tx| {
            s.pass_pending_focus(&key, local_id, tx);
            s.command(Command::RemovePending {
                key: key.clone(),
                local_id,
            });
        }),
    )
}

impl State {
    /// Pressed by the keys, a tile's Remove goes with its tile: the next one's takes the focus,
    /// else the message box.
    fn pass_pending_focus(&mut self, id: &str, local_id: u64, tx: &mut Tx) {
        if !tx.by_keys() {
            return;
        }
        let Some(p) = self.view_state().pending_files.get(id) else {
            return;
        };
        let files = p.files.iter().map(|f| f.local_id);
        let mut tiles = files.chain(p.gifs.iter().map(|g| g.local_id));
        tiles.find(|t| *t == local_id);
        let next = tiles.next();
        let slot = (tx.focused_path()).is_some_and(|p| p.contains("/side-thread/"));
        let pane = self.pane(if slot { Slot::Thread } else { Slot::Channel });
        match next {
            Some(next) => tx.focus(format!("{}pending-remove-{next}", pane.prefix()), true),
            None => self.focus_rest(pane, tx),
        }
    }
}

/// A small "Retry" button, placed by the caller where it covers nothing. `ring` draws its focus
/// ring, on the button.
fn retry(
    t: &Theme,
    pre: &str,
    id: &str,
    f: &PendingFileRow,
    said: &str,
    ring: impl FnOnce(El) -> El,
) -> El {
    let (key, local_id) = (id.to_string(), f.local_id);
    let target = row()
        .key(format!("{pre}pending-retry-{local_id}"))
        .role("button")
        .label(format!("Retry {said}"))
        .help(f.failed.clone().unwrap_or_default());
    let button = row().px(6.0).h(RETRY_H).center().fill(t.danger_fill).child(
        text("Retry")
            .font(TextStyle::new(11.0, 700.0))
            .color(Color::WHITE),
    );
    roomy_inner(
        target,
        ring(button),
        (0.0, RETRY_GROW),
        RETRY_RADIUS,
        t.hover_on_accent,
        Some(move |s: &mut State| {
            s.command(Command::RetryPending {
                key: key.clone(),
                local_id,
            });
        }),
    )
}

/// Makes `pane` a drop target: files dropped on it attach, and a tint with "Upload to …" fades
/// in over `SHORT` while a drag hovers it.
pub(super) fn drop_target(s: &State, t: &Theme, pane: Pane, e: El) -> El {
    e.on_drop_files(move |s: &mut State, paths: &[PathBuf], _: &mut Tx| {
        s.files_dropped(pane, paths)
    })
    .on_drop_hover(move |s: &mut State, on, _: &mut Tx| s.drop_hovered(pane, on))
    .child(overlay(s, t, pane))
}

fn overlay(s: &State, t: &Theme, pane: Pane) -> El {
    let label = match pane.slot {
        Slot::Channel if s.new_msg.is_some() => "Upload to new message".to_string(),
        Slot::Channel => format!("Upload to {}", s.conv(pane).channel_title),
        Slot::Thread | Slot::Card(_) => "Upload to thread".to_string(),
    };
    let on = s.conv_ui(pane).drop_hover == Some(pane);
    el().key(format!("{}drop-overlay", pane.prefix()))
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .inert()
        .opacity(if on { 1.0 } else { 0.0 })
        .opacity_motion(Motion::fade(Motion::SHORT, Duration::ZERO))
        .fill(t.drop_tint)
        .center()
        .child(
            el().pin(Some(8.0), Some(8.0), Some(8.0), Some(8.0))
                .radius(8.0)
                .border(2.0, t.accent_blue),
        )
        .child(
            row()
                .px(16.0)
                .py(8.0)
                .radius(8.0)
                .fill(t.accent_blue)
                .child(
                    text(label)
                        .font(TextStyle::new(BODY_FONT, 700.0))
                        .color(t.on_accent),
                ),
        )
}

/// Whether composer `pane` of the open conversation has files or GIFs pending.
pub(super) fn has_files(v: &ViewState, id: &str) -> bool {
    v.pending_files.get(id).is_some_and(|p| !p.is_empty())
}
