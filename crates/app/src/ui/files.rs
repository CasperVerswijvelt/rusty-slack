//! A message's attachments: image previews and file cards. Sizes in `slack-ui.md`
//! ("Attachment / image", "File card", derived, not measured).

use super::{Pane, State, clickable::clickable, icons, theme::*};
use rune::{El, SurfaceFit, TextStyle, col, el, icon, row, text};
use slack_core::{Command, DownloadState, FileRow, ImagePreview, MessageRow};

const CARD_W: f32 = z(360.0);
const CARD_H: f32 = z(56.0);
const CARD_RADIUS: f32 = z(8.0);
const CARD_ICON: f32 = z(36.0);

/// The files of `m`, one element each, in order.
pub(super) fn files(s: &State, m: &MessageRow, t: &Theme, pane: Pane) -> Vec<El> {
    m.files
        .iter()
        .map(|f| match &f.preview {
            Some(p) => preview(s, f, p, t),
            None => card(s, m, f, t, pane),
        })
        .collect()
}

/// The final size from the first frame: an empty rounded box until the image is decoded.
fn preview(s: &State, f: &FileRow, p: &ImagePreview, t: &Theme) -> El {
    let b = el()
        .key(format!("preview-{}", f.id))
        .w(z(p.display_w as f32))
        .h(z(p.display_h as f32))
        .my(z(3.0))
        .radius(CARD_RADIUS)
        .border(HAIRLINE, t.divider);
    match s.image(&p.key) {
        Some(img) => b.pixels_fit(img.pixels(), SurfaceFit::Fill),
        None => b.fill(t.pane_bg_raised),
    }
}

fn card(s: &State, m: &MessageRow, f: &FileRow, t: &Theme, pane: Pane) -> El {
    let info = match (f.size_label.is_empty(), f.kind_label.is_empty()) {
        (false, false) => format!("{} \u{b7} {}", f.size_label, f.kind_label),
        (false, true) => f.size_label.clone(),
        _ => f.kind_label.clone(),
    };
    let body = col()
        .grow(1.0)
        .shrink()
        .child(
            text(f.name.clone())
                .font(TextStyle::new(BODY_FONT, 700.0))
                .color(t.text_strong)
                .truncate(),
        )
        .child(
            text(info)
                .font(TextStyle::new(SECONDARY_FONT, 400.0))
                .color(t.text_tertiary),
        );
    row()
        .key(format!("file-{}", f.id))
        .w(CARD_W)
        .h(CARD_H)
        .my(z(3.0))
        .px(z(10.0))
        .gap(z(10.0))
        .center_y()
        .radius(CARD_RADIUS)
        .border(HAIRLINE, t.divider)
        .child(icon(&icons::FILES, CARD_ICON).color(t.text_tertiary))
        .child(body)
        .child(download_button(s, m, f, t, pane))
}

/// Sends `Command::Download`. Disabled while running and once done.
fn download_button(s: &State, m: &MessageRow, f: &FileRow, t: &Theme, pane: Pane) -> El {
    let state = s.view_state().downloads.get(&f.id);
    let (label, enabled) = match state {
        Some(DownloadState::Running) => ("Download", false),
        Some(DownloadState::Done) => ("Downloaded", false),
        Some(DownloadState::Failed) => ("Retry", true),
        None => ("Download", true),
    };
    let channel = s.pane_channel(pane).map(str::to_string).unwrap_or_default();
    let (ts, file_id) = (m.ts.clone(), f.id.clone());
    let action = enabled.then_some({
        move |s: &mut State| {
            s.command(Command::Download {
                channel: channel.clone(),
                ts: ts.clone(),
                file_id: file_id.clone(),
            })
        }
    });
    clickable(
        row()
            .key(format!("download-{}", f.id))
            .role("button")
            .px(z(8.0))
            .py(z(3.0))
            .radius(z(4.0))
            .border(HAIRLINE, t.divider)
            .child(
                text(label)
                    .font(TextStyle::new(SECONDARY_FONT, 600.0))
                    .color(t.text_strong),
            ),
        t.hover_pane,
        action,
    )
}
