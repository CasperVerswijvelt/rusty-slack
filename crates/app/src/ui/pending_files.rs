//! Files on their way into a message: the strip above a composer's text, the file dialog (Cmd+O
//! and the "+" menu), drops on a pane and pastes. What is pending, its progress and whether Send
//! may go come from `slack-core` (`ViewState::pending_files`); this draws it and sends commands.
//! Sizes are in design units (slack-ui.md "Composer file preview strip and upload progress"):
//! the tile sizes are derived at 100%, so they are not `z`-scaled.

use super::{
    Pane, State,
    clickable::clickable,
    icons,
    menu::{Anchor, Item, Menu},
    motion::Motion,
    switcher::fade_through_slot,
    theme::*,
};
use rune::{
    ClipboardContent, El, FileDialogOptions, SurfaceFit, TextStyle, Tx, col, el, icon, row, text,
};
use rune_kit::Placement;
use slack_core::{Command, PendingFileRow, PendingStrip, ViewState};
use std::path::PathBuf;
use std::time::Duration;

const TILE: f32 = 72.0;
const TILE_GAP: f32 = 8.0;
const TILE_RADIUS: f32 = 4.0;
const STRIP_PAD: f32 = 12.0;
const REMOVE: f32 = 20.0;
const REMOVE_GLYPH: f32 = 10.0;
const BAR_H: f32 = 3.0;
/// A thumbnail while its upload runs (slack-ui.md: 50% opacity while pending).
const PENDING_OPACITY: f32 = 0.5;

impl State {
    /// The pane a file command applies to: the one whose message or composer has the focus, the
    /// channel's otherwise.
    fn upload_pane(&self) -> Pane {
        if let Some((pane, ..)) = &self.msg_focus {
            return *pane;
        }
        let thread = super::pane_info(&self.view, Pane::Thread)
            .is_some_and(|p| self.composers.get(&p.id).is_some_and(|c| c.focused));
        if thread { Pane::Thread } else { Pane::Channel }
    }

    /// The composer key `pane` attaches to, `None` when it has no composer to take files (no
    /// conversation, or the New message pane covers the channel's).
    fn upload_key(&self, pane: Pane) -> Option<String> {
        if pane == Pane::Channel && self.new_msg.is_some() {
            return None;
        }
        super::pane_info(&self.view, pane).map(|p| p.id)
    }

    /// Cmd+O: the file dialog for the focused composer. False when there is none.
    pub(super) fn upload_key_pressed(&mut self, tx: &mut Tx) -> bool {
        if self.modal_open() {
            return false;
        }
        let pane = self.upload_pane();
        self.open_upload_dialog(pane, tx)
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
        tx.open_files(options, move |s: &mut State, res, _: &mut Tx| {
            if let Ok(Some(paths)) = res {
                s.attach_paths(key, paths);
            }
        });
        true
    }

    /// The "+" button: a menu with the one item.
    pub(super) fn open_upload_menu(&mut self, pane: Pane) {
        let anchor = Anchor::Element {
            key: format!("{}composer-plus", pane.prefix()),
            placement: Placement::TopStart,
            gap: MENU_GAP,
        };
        let item = Item::new("upload-computer", "Upload from your computer")
            .icon(&icons::FILES)
            .on(move |s: &mut State, tx: &mut Tx| {
                s.open_upload_dialog(pane, tx);
            });
        self.open_menu(Menu::new("upload-menu", anchor, vec![item]));
    }

    fn attach_paths(&mut self, key: String, paths: Vec<PathBuf>) {
        if !paths.is_empty() {
            self.command(Command::AttachFiles { key, paths });
        }
    }

    /// Files dropped on `pane`.
    pub(super) fn files_dropped(&mut self, pane: Pane, paths: &[PathBuf]) {
        self.drop_hover = None;
        if let Some(key) = self.upload_key(pane) {
            self.attach_paths(key, paths.to_vec());
        }
    }

    /// A file drag entered or left `pane`.
    pub(super) fn drop_hovered(&mut self, pane: Pane, on: bool) {
        if on {
            self.drop_hover = self.upload_key(pane).map(|_| pane);
        } else if self.drop_hover == Some(pane) {
            self.drop_hover = None;
        }
    }

    /// A paste into `pane`'s composer: files or an image attach and the paste is taken; text
    /// goes on into the field.
    pub(super) fn paste_files(&mut self, pane: Pane, c: &ClipboardContent) -> bool {
        let Some(key) = self.upload_key(pane) else {
            return false;
        };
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

    /// What Send may do for composer `id`: `None` without pending files (text decides), else
    /// whether the files may go.
    pub(super) fn files_gate(&self, id: &str) -> Option<bool> {
        let p = self.view.pending_files.get(id)?;
        (!p.files.is_empty()).then_some(p.can_send_files)
    }

    /// Puts the text of a failed send back into its composer, once per `seq` (the composer's
    /// own state is the app's).
    pub(super) fn apply_restore(&mut self, view: &ViewState) {
        let Some(r) = &view.composer_restore else {
            return;
        };
        if self.restored == Some(r.seq) {
            return;
        }
        self.restored = Some(r.seq);
        let e = self.composer_mut(&r.key);
        let focused = e.focused;
        *e = rune::TextEdit::new(r.text.clone());
        e.set_caret(r.text.len());
        e.focused = focused;
        self.draft_edited(&r.key);
    }
}

/// The strip of composer `id`: a slot that grows and shrinks over `MEDIUM` as files come and go.
pub(super) fn strip(s: &State, t: &Theme, pre: &str, id: &str) -> El {
    let content = s
        .view_state()
        .pending_files
        .get(id)
        .filter(|p| !p.files.is_empty())
        .map(|p| (format!("{pre}pending-strip"), tiles(s, t, pre, id, p)));
    fade_through_slot(content).w_full()
}

fn tiles(s: &State, t: &Theme, pre: &str, id: &str, p: &PendingStrip) -> El {
    let mut r = row()
        .w_full()
        .padding(STRIP_PAD)
        .pb(STRIP_PAD - BAR_H)
        .gap(TILE_GAP)
        .flex_wrap()
        .items_start();
    for f in &p.files {
        r = r.child(tile(s, t, pre, id, f, p.sending));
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

fn tile(s: &State, t: &Theme, pre: &str, id: &str, f: &PendingFileRow, sending: bool) -> El {
    let key = format!("{pre}pending-{}", f.local_id);
    let uploading = f.progress.is_some();
    let failed = f.failed.is_some();
    let image = f.preview.as_ref().and_then(|k| s.image(k));
    let mut face = el().size(TILE, TILE).radius(TILE_RADIUS);
    face = match &image {
        Some(img) => face
            .pixels_fit(img.pixels(), SurfaceFit::Fill)
            .opacity(if uploading { PENDING_OPACITY } else { 1.0 }),
        None => face
            .fill(t.reaction_fill)
            .child(file_label(t, f).opacity(if failed { 0.35 } else { 1.0 })),
    };
    // Over the picture, so the edge shows on a dark one too.
    let edge = if failed { t.danger } else { t.preview_edge };
    let edge_w = if failed { 1.0 } else { HAIRLINE };
    face = face.child(
        el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .radius(TILE_RADIUS)
            .border(edge_w, edge),
    );
    if failed {
        face = face.child(retry(t, pre, id, f));
    }
    if !sending {
        face = face.child(remove(t, pre, id, f));
    }
    let fraction = f.progress.unwrap_or(0.0).clamp(0.0, 1.0);
    // The bar row is always there, so a finishing upload does not move the tiles.
    let bar = el().w(TILE).h(BAR_H).mt(2.0).children(uploading.then(|| {
        el().w(TILE * fraction)
            .h(BAR_H)
            .radius(BAR_H / 2.0)
            .fill(t.accent_blue)
            .key(format!("{key}-bar"))
    }));
    col()
        .key(key)
        .label(f.name.clone())
        .hover_group()
        .opacity(if sending { PENDING_OPACITY } else { 1.0 })
        .opacity_motion(Motion::fade(Motion::SHORT, Duration::ZERO))
        .child(face)
        .child(bar)
}

/// A file without a picture: its icon, name and kind.
fn file_label(t: &Theme, f: &PendingFileRow) -> El {
    col()
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .padding(6.0)
        .gap(2.0)
        .center()
        .child(icon(&icons::FILES, 18.0).color(t.text_tertiary))
        .child(
            text(f.name.clone())
                .font(TextStyle::new(11.0, 700.0))
                .color(t.text_strong)
                .truncate(),
        )
        .child(
            text(f.kind_label.clone())
                .font(TextStyle::new(10.0, 400.0))
                .color(t.text_tertiary)
                .truncate(),
        )
}

/// The remove button at the tile's top right, shown while the pointer is over the tile.
fn remove(t: &Theme, pre: &str, id: &str, f: &PendingFileRow) -> El {
    let (key, local_id) = (id.to_string(), f.local_id);
    let fade_in = Motion::fade(Motion::SHORT, Duration::ZERO);
    clickable(
        row()
            .key(format!("{pre}pending-remove-{local_id}"))
            .role("button")
            .label(format!("Remove {}", f.name))
            .pin(None, Some(4.0), Some(4.0), None)
            .size(REMOVE, REMOVE)
            .radius(REMOVE / 2.0)
            .center()
            .fill(t.popup_bg)
            .border(TOOLBAR_RING, t.popup_ring)
            .group_opacity(0.0, 1.0)
            .group_motion(Motion::fade(Motion::INSTANT, Duration::ZERO), fade_in)
            .child(icon(&icons::CLOSE, REMOVE_GLYPH).color(t.toolbar_glyph)),
        t.hover_pane,
        Some(move |s: &mut State| {
            s.command(Command::RemovePending {
                key: key.clone(),
                local_id,
            });
        }),
    )
}

/// "Retry" on a failed tile.
fn retry(t: &Theme, pre: &str, id: &str, f: &PendingFileRow) -> El {
    let (key, local_id) = (id.to_string(), f.local_id);
    clickable(
        row()
            .key(format!("{pre}pending-retry-{local_id}"))
            .role("button")
            .label(format!("Retry {}", f.name))
            .help(f.failed.clone().unwrap_or_default())
            .pin(Some(13.0), Some(26.0), None, None)
            .px(8.0)
            .h(20.0)
            .radius(10.0)
            .center()
            .fill(t.danger)
            .child(
                text("Retry")
                    .font(TextStyle::new(11.0, 700.0))
                    .color(t.sidebar_selected_text),
            ),
        t.hover_accent,
        Some(move |s: &mut State| {
            s.command(Command::RetryPending {
                key: key.clone(),
                local_id,
            });
        }),
    )
}

/// Makes `pane` a drop target: files dropped on it attach, and a tint with "Upload to ..." fades
/// in over `SHORT` while a drag hovers it.
pub(super) fn drop_target(s: &State, t: &Theme, pane: Pane, e: El) -> El {
    e.on_drop_files(move |s: &mut State, paths: &[PathBuf], _: &mut Tx| {
        s.files_dropped(pane, paths)
    })
    .on_drop_hover(move |s: &mut State, on, _: &mut Tx| s.drop_hovered(pane, on))
    .child(overlay(s, t, pane))
}

fn overlay(s: &State, t: &Theme, pane: Pane) -> El {
    let label = match pane {
        Pane::Channel => format!("Upload to {}", s.view_state().channel_title),
        Pane::Thread => "Upload to thread".to_string(),
    };
    let on = s.drop_hover == Some(pane);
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
                        .color(t.sidebar_selected_text),
                ),
        )
}

/// Whether composer `pane` of the open conversation has files pending.
pub(super) fn has_files(v: &ViewState, id: &str) -> bool {
    v.pending_files.get(id).is_some_and(|p| !p.files.is_empty())
}
