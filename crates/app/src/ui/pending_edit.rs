//! Naming, describing and moving a file that waits in a composer: the tile's Edit button and ALT
//! mark, the dialog (a [`form_modal`]), and the order by drag and by keys. What may change and
//! where a file lands come from `slack-core`.

use super::{
    State,
    arrange_drag::{Axis, ListDrag},
    clickable::{Grow, roomy_inner},
    form_modal, icons,
    pending_files::{
        PICTURE_RADIUS, REMOVE, REMOVE_FILL, REMOVE_GROW, TILE, ring_room, type_badge,
    },
    theme::*,
    viewer::dark_ring,
};
use rune::{
    Color, El, Key, KeyEvent, LiveRegion, Mods, SurfaceFit, TextStyle, Tx, el, icon, row, text,
};
use slack_core::{
    Command, DESCRIPTION_MAX, FilesCommand, PendingFileRow, PendingStrip, description_left,
    description_problem,
};
use std::sync::Arc;

const EDIT_GLYPH: f32 = 12.0;
/// The mark's inset from the tile's edge.
const MARK_INSET: f32 = 4.0;
/// The space between two tiles, where the drop line goes.
pub(super) const TILE_GAP: f32 = 8.0;

#[cfg(target_os = "macos")]
const MOVE_HINT: &str = "Option+Left or Option+Right moves it";
#[cfg(not(target_os = "macos"))]
const MOVE_HINT: &str = "Alt+Left or Alt+Right moves it";

impl State {
    /// The strip that holds pending file `local_id` and the file. It can have moved from the New
    /// message pane to its conversation.
    fn pending_file(&self, local_id: u64) -> Option<(&PendingStrip, &PendingFileRow)> {
        let mut strips = self.view_state().pending_files.values();
        strips.find_map(|p| Some((p, p.files.iter().find(|f| f.local_id == local_id)?)))
    }

    /// Opens the dialog of pending file `local_id`; `back` is the button that opened it.
    fn open_pending_edit(&mut self, local_id: u64, back: String, tx: &mut Tx) {
        let Some((_, f)) = self.pending_file(local_id).filter(|(_, f)| f.can_edit) else {
            return;
        };
        let describe = f.can_describe;
        let spec = form_modal::Spec {
            title: "Edit file".into(),
            label: "File name".into(),
            primary: "Save".into(),
            initial: f.title.clone(),
            second: describe.then(|| {
                let alt = f.alt.clone().unwrap_or_default();
                ("Description".into(), String::new(), alt)
            }),
            second_limit: describe.then_some((description_left, description_problem)),
            hint: describe.then(|| {
                format!(
                    "Describe the picture for people who can\u{2019}t see it, in up to \
                     {DESCRIPTION_MAX} characters."
                )
            }),
            // A blank name is the file's own.
            allow_empty: true,
            file: Some(local_id),
            back: Some(back),
            ..form_modal::Spec::default()
        };
        let submit: form_modal::Submit = Arc::new(move |s, tx, title, _| {
            let description = s.form_second();
            s.command(Command::Files(FilesCommand::EditPending {
                local_id,
                title,
                description,
            }));
            s.dismiss_form(tx);
        });
        self.open_form(spec, submit, tx);
    }

    /// The dialog goes with its file, or when the file can no longer change.
    pub(super) fn track_pending_edit(&mut self) {
        let gone = |id| !self.pending_file(id).is_some_and(|(_, f)| f.can_edit);
        if self.form_file().is_some_and(gone) {
            self.close_form();
        }
    }

    /// Option+Left or Right (Alt elsewhere) with a file's tile or one of its buttons focused
    /// moves the file. The focus is on a keyed element, so it goes along.
    pub(super) fn move_file_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        let earlier = match ev.key {
            Key::Left => true,
            Key::Right => false,
            _ => return false,
        };
        if ev.mods != Mods::ALT || self.modal_open() {
            return false;
        }
        let Some(local_id) = tx.focused().and_then(tile_of) else {
            return false;
        };
        let Some((strip, _)) = self.pending_file(local_id) else {
            return false;
        };
        if let Some(m) = strip.step(local_id, earlier) {
            tx.announce(m.says, LiveRegion::Polite);
            self.command(m.command);
        }
        true
    }
}

/// The file whose tile, Edit or Remove button has key `key`.
fn tile_of(key: &str) -> Option<u64> {
    let key = key.strip_prefix("thread-").unwrap_or(key);
    let key = key.strip_prefix("pending-")?;
    let key = key.strip_prefix("edit-").unwrap_or(key);
    key.strip_prefix("remove-").unwrap_or(key).parse().ok()
}

/// The pencil at the tile's bottom right, under Remove and shown with it.
pub(super) fn edit_button(t: &Theme, pre: &str, f: &PendingFileRow) -> El {
    let (key, local_id) = (format!("{pre}pending-edit-{}", f.local_id), f.local_id);
    let label = format!("Edit {}", f.title);
    let inset = ring_room(t);
    let fade = super::motion::Motion::fade(super::motion::Motion::SHORT, std::time::Duration::ZERO);
    let target = row()
        .key(key.clone())
        .role("button")
        .label(label.clone())
        .help(label)
        .pin(None, None, Some(inset), Some(inset))
        .group_opacity(0.0, 1.0)
        .group_motion(
            super::motion::Motion::fade(super::motion::Motion::INSTANT, std::time::Duration::ZERO),
            fade,
        );
    let drawn = row()
        .size(REMOVE, REMOVE)
        .center()
        .fill(Color::srgba(REMOVE_FILL))
        .child(icon(&icons::PENCIL_16, EDIT_GLYPH).color(Color::WHITE));
    // Down and to the right only: the name is above and to the left.
    let grow = Grow {
        left: 0.0,
        right: 2.0 * REMOVE_GROW,
        top: 0.0,
        bottom: 2.0 * REMOVE_GROW,
    };
    roomy_inner(
        target,
        dark_ring(drawn, t),
        grow,
        REMOVE / 2.0,
        Color::srgba(0xffffff28),
        f.can_edit.then_some(move |s: &mut State, tx: &mut Tx| {
            s.open_pending_edit(local_id, key.clone(), tx)
        }),
    )
}

/// "ALT" at the bottom left of a file that has a description.
pub(super) fn alt_mark() -> El {
    row()
        .pin(Some(MARK_INSET), None, None, Some(MARK_INSET))
        .px(4.0)
        .h(14.0)
        .center()
        .radius(PICTURE_RADIUS)
        .fill(Color::srgba(REMOVE_FILL))
        .child(
            text("ALT")
                .font(TextStyle::new(9.0, 700.0))
                .color(Color::WHITE),
        )
}

/// The picture or type icon of pending file `local_id`, at a tile's size.
pub(super) fn thumb(s: &State, t: &Theme, local_id: u64) -> Option<El> {
    let (_, f) = s.pending_file(local_id)?;
    Some(picture(s, t, f).key("form-thumb"))
}

fn picture(s: &State, t: &Theme, f: &PendingFileRow) -> El {
    let e = el()
        .size(TILE, TILE)
        .radius(PICTURE_RADIUS)
        .clip_rounded(PICTURE_RADIUS)
        .fill(t.pane_bg)
        .border(1.0, t.composer_border)
        .center();
    match f.preview.as_ref().and_then(|k| s.image(k)) {
        Some(img) => e.child(
            el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .radius(PICTURE_RADIUS)
                .pixels_fit(img.pixels(), SurfaceFit::Fill),
        ),
        None => e.child(type_badge(t, f.class)),
    }
}

/// The files of composer `id` as a list to drag along. The order is that of every strip: a
/// strip's files stay together in it, and another composer's list has another name.
fn drag_list(id: &str) -> ListDrag {
    ListDrag {
        axis: Axis::Horizontal,
        name: format!("files-{id}"),
        order: |s| {
            let strips = s.view_state().pending_files.values();
            let ids = strips.flat_map(|p| p.files.iter().map(|f| f.local_id.to_string()));
            ids.collect()
        },
        gap: TILE_GAP,
        color: |t| t.accent_blue,
        drop: |s, id, anchor, side| {
            let (Ok(id), Ok(anchor)) = (id.parse(), anchor.parse()) else {
                return;
            };
            let moved = s.pending_file(id);
            if let Some(m) = moved.and_then(|(p, _)| p.move_beside(id, anchor, side)) {
                s.command(m.command);
            }
        },
    }
}

/// Tile `e` of file `f`, dragged to another place when there is one.
pub(super) fn movable(s: &State, t: &Theme, id: &str, f: &PendingFileRow, e: El) -> El {
    if !f.can_move {
        return e;
    }
    let e = e.description(MOVE_HINT);
    let (list, local_id) = (drag_list(id), f.local_id);
    let item = local_id.to_string();
    let e = list.source(s, e, &item, move |s, t| {
        let (_, f) = s.pending_file(local_id)?;
        Some(picture(s, t, f))
    });
    list.target(s, e, &item, t)
}
