//! A message's attachments: image previews and file cards. Sizes in `slack-ui.md`
//! ("Attachment / image", "File card"): design units, which `z` scales (288 is 360 px at 100%).

use super::{Pane, State, clickable::clickable, icons, theme::*};
use rune::{El, SurfaceFit, TextStyle, col, el, icon, row, text};
use slack_core::{Command, DownloadState, FileRow, ImagePreview, MessageRow};

const CARD_W: f32 = z(288.0);
const CARD_RADIUS: f32 = z(8.0);
/// The icon tile (45 px at 100%), inset by `CARD_INSET` on the left, top and bottom.
const CARD_TILE: f32 = z(36.0);
const CARD_TILE_RADIUS: f32 = z(6.0);
const CARD_INSET: f32 = z(12.0);
const CARD_ICON: f32 = z(18.0);
/// Space above and below a card.
const CARD_GAP: f32 = z(8.0);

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
        .mt(z(4.0))
        .mb(z(3.0))
        .radius(CARD_RADIUS);
    let b = match s.image(&p.key) {
        Some(img) => b.pixels_fit(img.pixels(), SurfaceFit::Fill),
        None => b.fill(t.pane_bg_raised),
    };
    // Over the image, so the edge shows on a dark one too.
    b.child(
        el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .radius(CARD_RADIUS)
            .border(1.0, t.preview_edge),
    )
}

fn card(s: &State, m: &MessageRow, f: &FileRow, t: &Theme, pane: Pane) -> El {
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
            text(f.info.clone())
                .font(TextStyle::new(SECONDARY_FONT, 400.0))
                .color(t.text_tertiary),
        );
    row()
        .key(format!("file-{}", f.id))
        .w(CARD_W)
        .my(CARD_GAP)
        .px(CARD_INSET)
        .py(CARD_INSET)
        .gap(z(10.0))
        .center_y()
        .radius(CARD_RADIUS)
        .border(HAIRLINE, t.divider)
        .child(
            el().size(CARD_TILE, CARD_TILE)
                .radius(CARD_TILE_RADIUS)
                .fill(t.reaction_fill)
                .center()
                .child(icon(&icons::FILES, CARD_ICON).color(t.text_tertiary)),
        )
        .child(body)
        .child(download_button(s, m, f, t, pane))
}

/// The card's buttons. Not downloaded: `Command::Download` (disabled while running and with no
/// downloads folder). Downloaded: Open and Show in the file manager (`Command::OpenDownload`);
/// a file gone from disk leaves the downloaded state, so Download comes back.
fn download_button(s: &State, m: &MessageRow, f: &FileRow, t: &Theme, pane: Pane) -> El {
    let state = s.view_state().downloads.get(&f.id);
    let can = s.view_state().can_download;
    if state == Some(&DownloadState::Done) {
        let open = |reveal, key: &str, label| {
            let id = f.id.clone();
            let action = can.then_some(move |s: &mut State| {
                s.command(Command::OpenDownload {
                    file_id: id.clone(),
                    reveal,
                })
            });
            card_button(format!("{key}-{}", f.id), label, t, action)
        };
        return col()
            .gap(z(4.0))
            .child(open(false, "open", "Open"))
            .child(open(true, "reveal", REVEAL_LABEL));
    }
    let (label, enabled) = match state {
        Some(DownloadState::Running) => ("Download", false),
        Some(DownloadState::Failed) => ("Retry", can),
        _ => ("Download", can),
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
    card_button(format!("download-{}", f.id), label, t, action)
}

#[cfg(target_os = "macos")]
const REVEAL_LABEL: &str = "Show in Finder";
#[cfg(windows)]
const REVEAL_LABEL: &str = "Show in Explorer";
#[cfg(not(any(target_os = "macos", windows)))]
const REVEAL_LABEL: &str = "Show in folder";

fn card_button<M>(
    key: String,
    label: &str,
    t: &Theme,
    action: Option<impl rune::IntoPressHandler<M>>,
) -> El {
    clickable(
        row()
            .key(key)
            .role("button")
            .h(z(28.0))
            .px(z(10.0))
            .center_y()
            .radius(z(4.0))
            .border(1.0, t.border_strong)
            .child(
                text(label)
                    .font(TextStyle::new(SECONDARY_FONT, 600.0))
                    .color(t.text_strong),
            ),
        t.hover_pane,
        action,
    )
}
