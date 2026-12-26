//! The Files view (D17): the newest files visible to you, one row each: a coloured type tile (no
//! thumbnails), the name, who shared it and where, and the size. What a row does is `file_actions`.

use super::{
    State, error_line, files_bar::clear_filters, footer_line, loading, message_line, not_ready,
};
use crate::ui::{
    clickable::{clickable, roomy_inner, tall},
    empty,
    file_actions::{Listed, item_key, joined, row_with_actions},
    files::{REVEAL_LABEL, card_button},
    icons,
    motion::Motion,
    theme::*,
};
use rune::{Color, El, GrowthSpec, Spring, TextStyle, col, el, icon, row, text};
use slack_core::{
    Command, DownloadState, FileClass, FileItem, FilesCommand, ViewData, ViewKind, ViewStatus,
};
use std::{borrow::Cow, time::Duration};

/// The view's content and its id: another id fades through.
pub(super) fn body(s: &State, data: &ViewData, t: &Theme) -> (&'static str, El) {
    let files = data.files().unwrap_or_default();
    let bar = &s.view_state().files_bar;
    if files.is_empty() {
        return match not_ready(data) {
            Some(ViewStatus::Error(msg)) => {
                ("error", error_line("view-error", msg, ViewKind::Files, t))
            }
            Some(_) => ("loading", loading(t)),
            // Pages with nothing of this filter yet.
            None => match &bar.more_error {
                Some(msg) => (
                    "more-error",
                    empty::block("files-empty").child(load_error(msg, t)),
                ),
                None if bar.has_more => ("loading", loading(t)),
                None if bar.active => (
                    "no-match",
                    empty::block("view-empty")
                        .gap(SEARCH_HEADER_GAP)
                        .child(empty::line(
                            "No files match",
                            TextStyle::new(BODY_FONT, 400.0),
                            t.text_tertiary,
                        ))
                        .child(clear_filters("files-empty-clear", t)),
                ),
                None => ("empty", message_line("view-empty", "No files yet", t)),
            },
        };
    }
    let footer = match &bar.more_error {
        Some(msg) => Some(load_error(msg, t).py(SEARCH_RETRY_PAD_Y)),
        None => bar
            .loading_more
            .then(|| footer_line("files-loading-more".into(), "Loading more…", t)),
    };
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
                    .and_then(|d| d.files()?.get(i).map(|f| item_key(&row_key(f))));
                Cow::Owned(key.unwrap_or_default())
            },
            move |s: &State, i| match s.view_state().view.as_ref().and_then(|d| d.files()?.get(i)) {
                Some(f) => file_row(s, f, None, &t),
                None => el(),
            },
        )
        .on_visible_rows(|s: &mut State, range| {
            s.files_ui.seen_end = range.end;
            s.files_page_if_needed();
            false
        });
    let list = super::list_scroll()
        .key("view-list")
        .child(rows)
        .children(footer);
    // The fade re-keys its content: the scroller keeps its own key inside it.
    ("list", col().w_full().grow(1.0).min_h(0.0).child(list))
}

/// The next page of the view failed.
fn load_error(msg: &str, t: &Theme) -> El {
    let load = Command::Files(FilesCommand::LoadMore);
    more_error(msg, "files-more-error", "files-retry", Some(load), t)
}

/// A page failed: what Slack said and Retry, which sends `again`; `None` while it is asked.
pub(in crate::ui) fn more_error(
    msg: &str,
    key: &'static str,
    retry_key: &'static str,
    again: Option<Command>,
    t: &Theme,
) -> El {
    let outline = row()
        .px(SEARCH_RETRY_PAD_X)
        .py(SEARCH_RETRY_PAD_Y)
        .border(SEARCH_RETRY_BORDER, t.border_strong)
        .child(
            text("Retry")
                .font(TextStyle::new(SECONDARY_FONT, 600.0))
                .color(t.text_strong),
        );
    let load = again.map(|again| move |s: &mut State| s.command(again.clone()));
    let enabled = load.is_some();
    let retry = roomy_inner(
        row().key(retry_key).role("button").label("Retry"),
        outline,
        tall(),
        SEARCH_RETRY_RADIUS,
        t.hover_pane,
        load,
    );
    let retry = match enabled {
        true => retry.press_on_return(),
        false => retry,
    };
    row()
        .key(key)
        .w_full()
        .flex_wrap()
        .center()
        .gap(SEARCH_HEADER_GAP)
        .px(GUTTER)
        .child(empty::line(
            msg,
            TextStyle::new(SECONDARY_FONT, 400.0),
            t.text_tertiary,
        ))
        .child(retry)
}

/// The next page is asked when this many rows are left below those in sight.
pub(in crate::ui) const NEAR_END: usize = 10;

/// Between the parts of a line under a title.
pub(in crate::ui) const DOT: &str = " \u{b7} ";

/// The key of the row of `f`.
pub(in crate::ui) fn row_key(f: &FileItem) -> String {
    file_row_key(&f.id)
}

/// As [`row_key`], by the file's id.
pub(in crate::ui) fn file_row_key(id: &str) -> String {
    format!("file-row-{id}")
}

/// "sharer · #channel · date", leaving out what is not known, and the channel without `place`.
fn detail(f: &FileItem, place: bool) -> String {
    let title = if place { &f.title } else { "" };
    joined(&[&f.sharer, title, &f.date_label], DOT)
}

/// The type and size, as the right edge of an idle row says them.
fn about(f: &FileItem) -> String {
    joined(&[&f.kind_label, &f.size_label], DOT)
}

fn status_text(f: &FileItem, status: String, t: &Theme) -> El {
    text(status)
        .key(format!("file-status-{}", f.id))
        .font(TextStyle::new(SECONDARY_FONT, 400.0))
        .color(t.text_tertiary)
}

/// A row of the Files view, or of the tab of `channel`: the look, with the row actions.
pub(in crate::ui) fn file_row(s: &State, f: &FileItem, channel: Option<&str>, t: &Theme) -> El {
    let status = match s.view_state().downloads.get(&f.id) {
        Some(DownloadState::Running) => "Downloading".to_string(),
        Some(DownloadState::Done) => "Downloaded".to_string(),
        Some(DownloadState::Failed) => "Failed".to_string(),
        None => about(f),
    };
    let key = row_key(f);
    let status = under_buttons(s, &key, status_text(f, status, t));
    let content = file_look(f, channel.is_none(), t).child(status.a11y_hidden());
    let listed = Listed::File { file: f, channel };
    row_with_actions(s, listed, &key, FILE_ROW_H, content, t)
}

/// What a row says where its buttons show: it goes while they do.
pub(in crate::ui) fn under_buttons(s: &State, row_key: &str, says: El) -> El {
    let fade = Motion::fade(Motion::SHORT, Duration::ZERO);
    let rest = if s.menu_target() == Some(row_key) {
        0.0
    } else {
        1.0
    };
    says.group_opacity(rest, 0.0)
        .group_motion(Motion::fade(Motion::INSTANT, Duration::ZERO), fade)
}

/// The tile, name and detail line of a file row, keyed `file-row-<id>`.
fn file_look(f: &FileItem, place: bool, t: &Theme) -> El {
    // A coloured tile per type with a white glyph; other types keep the grey tile.
    let (glyph, fill, ink) = match f.class {
        FileClass::Image => (&icons::FILE_IMAGE_22, t.file_image, Color::WHITE),
        FileClass::Pdf => (&icons::FILE_22, t.file_pdf, Color::WHITE),
        FileClass::Archive => (&icons::FILE_ARCHIVE_22, t.file_archive, Color::WHITE),
        FileClass::Code => (&icons::CODE_LINE_22, t.file_code, Color::WHITE),
        FileClass::Document => (&icons::FILE_22, t.file_code, Color::WHITE),
        FileClass::Spreadsheet => (&icons::FILE_22, t.file_image, Color::WHITE),
        FileClass::Other => (&icons::FILE_22, t.reaction_fill, t.text_tertiary),
    };
    let key = row_key(f);
    row_look(key, (glyph, fill, ink), f.name.clone(), detail(f, place), t)
}

/// A row of files and links: a coloured tile with its glyph, a title and a line under it.
pub(in crate::ui) fn row_look(
    key: String,
    (glyph, fill, ink): (&'static rune::Icon, Color, Color),
    title: String,
    under: String,
    t: &Theme,
) -> El {
    let tile = el()
        .size(FILE_TILE, FILE_TILE)
        .radius(FILE_TILE_RADIUS)
        .fill(fill)
        .center()
        .child(icon(glyph, FILE_GLYPH).color(ink));
    // The row's name says both lines.
    let lines = col()
        .a11y_hidden()
        .w(0.0)
        .grow(1.0)
        .min_w(0.0)
        .gap(z(2.0))
        .child(
            text(title)
                .font(TextStyle::new(BODY_FONT, 700.0))
                .color(t.text_strong)
                .truncate(),
        )
        .child(
            text(under)
                .font(TextStyle::new(SECONDARY_FONT, 400.0))
                .color(t.text_tertiary)
                .truncate(),
        );
    row()
        .key(key)
        .w_full()
        .h(FILE_ROW_H)
        .px(GUTTER)
        .gap(z(12.0))
        .center_y()
        .child(tile)
        .child(lines)
}

/// One file row for a given download state, without the row actions: the search results.
pub(in crate::ui) fn file_row_with(
    state: Option<&DownloadState>,
    can: bool,
    f: &FileItem,
    t: &Theme,
) -> El {
    // What the right edge says: how the download goes, else the type and size.
    let (status, enabled) = match state {
        Some(DownloadState::Running) => ("Downloading".to_string(), false),
        Some(DownloadState::Done) => (String::new(), false),
        Some(DownloadState::Failed) => ("Failed, click to retry".to_string(), can),
        None => (about(f), can),
    };
    let id = f.id.clone();
    let base = file_look(f, true, t);
    // A finished download offers Open and Show in the file manager, like the card.
    if matches!(state, Some(DownloadState::Done)) {
        let open = |reveal| {
            can.then(|| {
                let file_id = f.id.clone();
                move |s: &mut State| {
                    s.command(Command::Files(FilesCommand::OpenDownload {
                        file_id: file_id.clone(),
                        reveal,
                    }))
                }
            })
        };
        return base
            .role("group")
            .label(f.a11y_label(true, "Downloaded"))
            .child(card_button(
                format!("open-{}", f.id),
                "Open",
                t,
                open(false),
            ))
            .child(card_button(
                format!("reveal-{}", f.id),
                REVEAL_LABEL,
                t,
                open(true),
            ));
    }
    clickable(
        base.role("button")
            .label(f.a11y_label(true, &status))
            .child(status_text(f, status, t).a11y_hidden()),
        t.row_hover,
        enabled.then_some(move |s: &mut State| {
            s.command(Command::Files(FilesCommand::DownloadViewFile {
                id: id.clone(),
            }))
        }),
    )
    .w_full()
}
