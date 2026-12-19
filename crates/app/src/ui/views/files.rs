//! The Files view (D17): the newest files visible to you, one row each: a type tile, the name,
//! who shared it and where, and the size. A click downloads it; the row says how that goes.

use super::{State, error_line, loading, message_line, not_ready};
use crate::ui::{clickable::clickable, icons, theme::*};
use rune::{El, GrowthSpec, Spring, TextStyle, col, el, icon, row, spacer, text};
use slack_core::{Command, DownloadState, FileItem, ViewData, ViewKind, ViewStatus};
use std::borrow::Cow;

/// The view's content and its id: another id fades through.
pub(super) fn body(data: &ViewData, t: &Theme) -> (&'static str, El) {
    let files = data.files().unwrap_or_default();
    if files.is_empty() {
        return match not_ready(data) {
            Some(ViewStatus::Error(msg)) => {
                ("error", error_line("view-error", msg, ViewKind::Files, t))
            }
            Some(_) => ("loading", loading(t)),
            None => ("empty", message_line("view-empty", "No files yet", t)),
        };
    }
    let t = *t;
    let growth = GrowthSpec {
        spring: Spring::NONE,
        ..GrowthSpec::default()
    };
    let rows = col()
        .key("file-rows")
        .w_full()
        .pb(LIST_BOTTOM_PAD)
        .growth(growth)
        .virtual_rows(
            files.len(),
            FILE_ROW_H,
            |s: &State, i| {
                let key = s
                    .view_state()
                    .view
                    .as_ref()
                    .and_then(|d| d.files()?.get(i).map(|f| format!("file-row-{}", f.id)));
                Cow::Owned(key.unwrap_or_default())
            },
            move |s: &State, i| match s.view_state().view.as_ref().and_then(|d| d.files()?.get(i)) {
                Some(f) => file_row(s, f, &t),
                None => el(),
            },
        );
    ("list", super::list_scroll("view-list").child(rows))
}

/// "sharer · #channel · date", leaving out what is not known.
fn detail(f: &FileItem) -> String {
    [&f.sharer, &f.title, &f.date_label]
        .iter()
        .filter(|p| !p.is_empty())
        .map(|p| p.as_str())
        .collect::<Vec<_>>()
        .join(" \u{b7} ")
}

fn file_row(s: &State, f: &FileItem, t: &Theme) -> El {
    let state = s.view_state().downloads.get(&f.id);
    let can = s.view_state().can_download;
    // What the right edge says: how the download goes, else the type and size.
    let (status, enabled) = match state {
        Some(DownloadState::Running) => ("Downloading".to_string(), false),
        Some(DownloadState::Done) => ("Downloaded".to_string(), false),
        Some(DownloadState::Failed) => ("Failed, click to retry".to_string(), can),
        None => (
            [&f.kind_label, &f.size_label]
                .iter()
                .filter(|p| !p.is_empty())
                .map(|p| p.as_str())
                .collect::<Vec<_>>()
                .join(" \u{b7} "),
            can,
        ),
    };
    let tile = el()
        .size(FILE_TILE, FILE_TILE)
        .radius(FILE_TILE_RADIUS)
        .fill(t.reaction_fill)
        .center()
        .child(icon(&icons::FILES, FILE_GLYPH).color(t.text_tertiary));
    let lines = col()
        .w(0.0)
        .grow(1.0)
        .min_w(0.0)
        .gap(z(2.0))
        .child(
            text(f.name.clone())
                .font(TextStyle::new(BODY_FONT, 700.0))
                .color(t.text_strong)
                .truncate(),
        )
        .child(
            text(detail(f))
                .font(TextStyle::new(SECONDARY_FONT, 400.0))
                .color(t.text_tertiary)
                .truncate(),
        );
    let id = f.id.clone();
    clickable(
        row()
            .key(format!("file-row-{}", f.id))
            .role("button")
            .label(f.name.clone())
            .w_full()
            .h(FILE_ROW_H)
            .px(GUTTER)
            .gap(z(12.0))
            .center_y()
            .child(tile)
            .child(lines)
            .child(spacer())
            .child(
                text(status)
                    .key(format!("file-status-{}", f.id))
                    .font(TextStyle::new(SECONDARY_FONT, 400.0))
                    .color(t.text_tertiary),
            ),
        t.row_hover,
        enabled.then_some(move |s: &mut State| {
            s.command(Command::DownloadViewFile { id: id.clone() })
        }),
    )
    .w_full()
}
