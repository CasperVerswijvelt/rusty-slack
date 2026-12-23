//! A video clip in the picture viewer: the same player, with the clip's one bar in place of
//! rotate and zoom. What opens it, what closes it and what it draws in the viewer's stage.

use super::clip_player::{gone, video_key};
use super::{Pane, State, clips, pane_info, theme::*};
use rune::{El, SurfaceFit, Tx, col, el};
use slack_core::clip::clip_of;
use slack_core::{ClipKey, ImageViewer, MessageRow, SendState, ViewState};
use std::sync::Arc;

/// What the video and its bar share, so the pointer or the focus on either shows the bar.
const HOVER: &str = "viewer-clip";
const MENU_KEY: &str = "viewer-menu";

/// Message `ts` among `rows`, and its file `file_id`.
fn find<'a>(
    rows: &'a [Arc<MessageRow>],
    ts: &str,
    file_id: &str,
) -> Option<(&'a MessageRow, &'a slack_core::FileRow)> {
    let m = rows.iter().find(|m| m.ts == ts)?;
    Some((m, m.files.iter().find(|f| f.id == file_id)?))
}

fn key_of(v: &ImageViewer) -> ClipKey {
    ClipKey {
        channel: v.channel.clone(),
        ts: v.ts.clone(),
        file_id: v.file_id.clone(),
    }
}

impl State {
    /// Opens video `key` of `pane` large, with the focus on its Play.
    pub(super) fn open_clip(&mut self, pane: Pane, key: &ClipKey, tx: &mut Tx) {
        let Some(info) = pane_info(&self.view, pane) else {
            return;
        };
        let thread = info.thread_ts.map(str::to_string);
        let viewer = find(info.rows, &key.ts, &key.file_id).and_then(|(m, f)| {
            let sent = m.send_state == SendState::Sent;
            ImageViewer::for_clip(Some(&key.channel), &m.ts, &m.author, sent, f)
                .map(|v| v.from_message(m))
        });
        let Some(viewer) = viewer else { return };
        self.open_viewer(viewer, pane, tx);
        if self.viewer_shows(pane, &key.file_id) {
            self.viewer_thread = thread;
            tx.focus(
                video_key(true, pane, "play", &key.file_id),
                tx.focus_visible(),
            );
        }
    }

    /// The inline control the focus goes back to as the large view of video `v` closes.
    pub(super) fn clip_return_key(&self, v: &ImageViewer) -> String {
        let pane = self.viewer_pane;
        // A clip that ended has no bar, only the big button.
        let part = match self.clip_view(pane, &key_of(v)).phase {
            super::ClipPhase::Playing | super::ClipPhase::Paused => "large",
            _ => "big",
        };
        video_key(false, pane, part, &v.file_id)
    }

    /// Closes the large view of a clip; a picture's stays.
    pub(super) fn close_clip_viewer(&mut self) {
        if self.viewer.as_ref().is_some_and(|v| v.video) {
            self.close_menu_keyed(MENU_KEY);
            self.viewer = None;
        }
    }

    pub(super) fn clip_viewer_view_taken(&mut self, view: &ViewState) {
        let Some(v) = self.viewer.as_ref().filter(|v| v.video) else {
            return;
        };
        let thread = self.viewer_thread.as_deref();
        if gone(view, self.viewer_pane, thread, &key_of(v)) {
            self.close_clip_viewer();
        }
    }

    /// The player of `key` told its video's size.
    pub(super) fn fit_clip_viewer(&mut self, pane: Pane, key: &ClipKey, size: Option<(u32, u32)>) {
        if self.viewer_shows(pane, &key.file_id)
            && let Some(v) = self.viewer.as_mut()
        {
            v.fit_player(size);
        }
    }

    /// Plays or pauses the video that is open large.
    pub(super) fn toggle_large_clip(&mut self) {
        let Some(key) = self.viewer.as_ref().filter(|v| v.video).map(key_of) else {
            return;
        };
        self.toggle_clip(self.viewer_pane, &key);
    }
}

/// The frames of the video `v` over its poster in `image`, which plays or pauses on a click.
pub(super) fn video(s: &State, v: &ImageViewer, image: El) -> El {
    let player = s.clip_view(s.viewer_pane, &key_of(v)).player;
    let frames = player.map(|p| {
        el().key("viewer-clip-surface")
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .radius(z(4.0))
            .video(&p, SurfaceFit::Fill)
    });
    let play = video_key(true, s.viewer_pane, "play", &v.file_id);
    image
        .hover_group_shared(HOVER)
        .cursor(rune::Cursor::Pointer)
        .a11y_hidden()
        // The press would leave the focus on Close, and Space would then close.
        .on_press(move |s: &mut State, tx: &mut Tx| {
            s.toggle_large_clip();
            tx.focus(play.clone(), false);
        })
        .focusable(false)
        .children(frames)
}

/// The bar of video `v`, for the place rotate and zoom have under a picture.
pub(super) fn controls(s: &State, v: &ImageViewer, t: &Theme) -> Option<El> {
    let info = pane_info(&s.view, s.viewer_pane)?;
    let (m, f) = find(info.rows, &v.ts, &v.file_id)?;
    let c = clip_of(info.rows, &v.ts, &v.file_id)?;
    let bar = clips::large_bar(s, m, f, c, t, s.viewer_pane);
    // The group is around the bar: its own hiding follows an ancestor's.
    // It takes the presses its bar does not, or they would close the viewer.
    Some(
        col()
            .h_full()
            .hover_group_shared(HOVER)
            .on_drag(|_: &mut State, _, _| {})
            .child(bar),
    )
}
