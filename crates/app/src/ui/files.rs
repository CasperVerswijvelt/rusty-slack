//! A message's attachments: image previews and file cards. Sizes in `slack-ui.md`
//! ("Attachment / image", "File card"): design units, which `z` scales (288 is 360 px at 100%).

use super::{
    Pane, State,
    clickable::{DISABLED, clickable, waiting},
    icons,
    motion::Motion,
    theme::*,
    viewer::dark_ring,
};
use rune::{Color, El, SurfaceFit, TextStyle, Tx, col, el, icon, row, row_reverse, text};
use slack_core::{
    Command, DownloadState, FILES_FOLD_ID, FileButton, FileLook, FileRow, FilesCommand,
    ImagePreview, ImageViewer, MessageRow, SendState, card_open_label, file_button_label,
    file_said_name, image_fold, picture_name,
};
use std::time::Duration;

/// The same in both themes: black at 65% (the buttons over an image) and at 95% (their hover and
/// the viewer's scrim).
pub(super) fn overlay_button_fill() -> Color {
    Color::srgba(0x000000a6)
}
pub(super) fn overlay_dark() -> Color {
    Color::srgba(0x000000f2)
}
const CARD_W: f32 = z(288.0);
pub(super) const CARD_RADIUS: f32 = z(8.0);
/// The icon tile (45 px at 100%), inset by `CARD_INSET` on the left, top and bottom.
const CARD_TILE: f32 = z(36.0);
const CARD_TILE_RADIUS: f32 = z(6.0);
const CARD_INSET: f32 = z(12.0);
/// The least width of a card's name and info line beside the tile.
const CARD_WORDS: f32 = z(96.0);
const CARD_ICON: f32 = z(18.0);
/// Space above and below a card.
pub(super) const CARD_GAP: f32 = z(8.0);

/// The files of `m`, in order. The image files share the title line core gives them
/// (`slack_core::image_fold`), with a caret that folds them, above the first. With file previews
/// off each is a plain card, sound apart ([`FileRow::look`]).
pub(super) fn files(s: &State, m: &MessageRow, t: &Theme, pane: Pane) -> Vec<El> {
    let previews = s.settings.file_previews;
    let line = previews.then(|| image_fold(&m.files)).flatten();
    let fold = format!("{}|{FILES_FOLD_ID}", m.ts);
    let folded = line.is_some() && s.is_folded(&fold, pane);
    let mut out = Vec::new();
    let mut after_image = false;
    for (i, f) in m.files.iter().enumerate() {
        match f.look(previews) {
            FileLook::Clip(c) => out.extend(super::clips::clip(s, m, f, c, t, pane)),
            FileLook::Image(p) => {
                if let Some(line) = line.as_ref().filter(|l| l.first == i) {
                    out.push(super::picture::file_title(
                        s,
                        pane,
                        &fold,
                        (&line.title, &line.title),
                        t,
                    ));
                }
                // The gap after an image is the next item's extra top margin, so the last image
                // ends the content.
                if !folded {
                    out.push(preview(s, m, f, p, t, pane, after_image));
                    after_image = true;
                }
                continue;
            }
            FileLook::Text(text) => out.push(super::text_files::card(s, m, f, text, t, pane)),
            FileLook::Card => out.push(card(s, m, f, t, pane)),
        }
        after_image = false;
    }
    if let Some(command) = download_all(s, m, pane) {
        out.push(download_all_row(m, command, t, pane));
    }
    out
}

/// "Download all" for message `m`: `None` when it is not offered (core: fewer than 2 files to
/// save), else its command, `None` inside while it cannot be pressed.
pub(super) fn download_all(s: &State, m: &MessageRow, pane: Pane) -> Option<Option<Command>> {
    let channel = s.pane_channel(pane).or(s.conv(pane).selected.as_deref())?;
    let can = s.view_state().download_all(channel, m)?;
    Some(can.then(|| {
        Command::Files(FilesCommand::DownloadAll {
            channel: channel.to_string(),
            ts: m.ts.clone(),
        })
    }))
}

/// Under the last file, revealed as the buttons over an image are: by the pointer on the
/// message, or the focus in it.
fn download_all_row(m: &MessageRow, command: Option<Command>, t: &Theme, pane: Pane) -> El {
    let (pre, ts) = (pane.prefix(), &m.ts);
    let press = command.map(|c| move |s: &mut State| s.command(c.clone()));
    row()
        .key(format!("{pre}download-all-row-{ts}"))
        .my(z(4.0))
        .group_opacity(0.0, 1.0)
        .group_motion(
            Motion::fade(Motion::INSTANT, Duration::ZERO),
            Motion::fade(Motion::SHORT, Duration::ZERO),
        )
        .child(
            card_button(format!("{pre}download-all-{ts}"), "Download all", t, press)
                .label("Download all"),
        )
}

/// The final size from the first frame: an empty rounded box until the image is decoded.
/// Pressing the image opens the viewer (when it cannot open it is a plain image); the download
/// button at its top-right corner shows while the pointer is on the image and works either way.
fn preview(
    s: &State,
    m: &MessageRow,
    f: &FileRow,
    p: &ImagePreview,
    t: &Theme,
    pane: Pane,
    after_image: bool,
) -> El {
    // A thread whose rows are still loading has no channel of its own: the open one is it.
    let channel = s.pane_channel(pane).or(s.conv(pane).selected.as_deref());
    let sent = m.send_state == SendState::Sent;
    let viewer = ImageViewer::open(channel, &m.ts, &m.author, sent, f).map(|v| v.from_message(m));
    // The original, not the preview drawn here.
    let clicked = viewer.as_ref().and_then(|v| v.copy.clone());
    let b = el()
        .key(format!("preview-open-{}", f.id))
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .radius(CARD_RADIUS);
    // The picture is its own element: while the viewer shows this file it leaves the tree, so
    // the viewer's image flies out of its place (and back into it on close).
    let picture = el()
        .key(format!("preview-image-{}", f.id))
        .matched(super::viewer::matched_id(pane, &f.id))
        .matched_motion(Motion::viewer_flight())
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .radius(CARD_RADIUS);
    let pt = super::attachments::long_side(p.display_w, p.display_h);
    let picture = match s.message_image(&p.key, pt) {
        Some(img) => picture.pixels_fit(img.pixels(), SurfaceFit::Fill),
        None => picture.fill(t.pane_bg_raised),
    };
    let b = if s.viewer_shows(pane, &f.id) {
        b
    } else {
        b.child(picture)
    };
    // Over the image, so the edge shows on a dark one too.
    let b = b.child(
        el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .radius(CARD_RADIUS)
            .border(1.0, t.preview_edge),
    );
    let open = viewer.map(|v| move |s: &mut State, tx: &mut Tx| s.open_viewer(v.clone(), pane, tx));
    // The download button is the image's sibling: it works with or without the image's button.
    let boxed = super::attachments::fitted(s.plays_on_hover(el(), &p.key), p);
    let boxed = match clicked {
        Some(copy) => boxed.data(super::right_click::ClickedPicture(copy)),
        None => boxed,
    };
    boxed
        .key(format!("preview-{}", f.id))
        .hover_group()
        // No margin below: the image is the end of the content, so the row's own bottom padding is
        // the whole gap to the hover fill's edge (`docs/reference/messages.md`).
        .mt(z(if after_image { 7.0 } else { 4.0 }))
        .child(super::picture::openable(
            b,
            format!(
                "Open {}",
                picture_name(f.alt.as_deref(), Some(&file_said_name(&m.files, f)))
            ),
            open,
        ))
        .child(
            row()
                .key(format!("preview-actions-{}", f.id))
                .pin(None, Some(z(8.0)), Some(z(8.0)), None)
                .group_opacity(0.0, 1.0)
                .group_motion(
                    Motion::fade(Motion::INSTANT, Duration::ZERO),
                    Motion::fade(Motion::SHORT, Duration::ZERO),
                )
                .child(overlay_download(
                    s,
                    format!("preview-download-{}", f.id),
                    (channel.unwrap_or_default(), &m.ts, &f.id),
                    &file_said_name(&m.files, f),
                    t,
                )),
        )
}

/// Where a file's download stands.
#[derive(PartialEq)]
enum Phase {
    Idle,
    Running,
    Failed,
    Done,
}

/// What a file's download button does now, for the file card and the dark button over an image
/// alike. Not downloaded: `Command::Download` (disabled while running and with no downloads
/// folder; Retry after a failure). Downloaded: `Command::OpenDownload`. A file gone from disk
/// leaves the downloaded state, so Download comes back.
struct Plan {
    phase: Phase,
    can: bool,
    command: Command,
}

impl Plan {
    fn new(s: &State, channel: &str, ts: &str, file_id: &str) -> Self {
        let phase = match s.view_state().downloads.get(file_id) {
            Some(DownloadState::Running) => Phase::Running,
            Some(DownloadState::Failed) => Phase::Failed,
            Some(DownloadState::Done) => Phase::Done,
            _ => Phase::Idle,
        };
        let command = if phase == Phase::Done {
            Command::Files(FilesCommand::OpenDownload {
                file_id: file_id.to_string(),
                reveal: false,
            })
        } else if channel.is_empty() {
            // Opened from a list: no message names the file.
            Command::Files(FilesCommand::DownloadViewFile {
                id: file_id.to_string(),
            })
        } else {
            Command::Files(FilesCommand::Download {
                channel: channel.to_string(),
                ts: ts.to_string(),
                file_id: file_id.to_string(),
            })
        };
        Plan {
            phase,
            can: s.view_state().can_download,
            command,
        }
    }

    /// The press action, `None` while it runs or with no downloads folder.
    fn action(&self) -> Option<impl Fn(&mut State) + 'static + use<>> {
        let command = self.command.clone();
        (self.can && self.phase != Phase::Running)
            .then_some(move |s: &mut State| s.command(command.clone()))
    }

    /// Its button waits for the download: it keeps its place and the focus.
    fn waits(&self) -> bool {
        self.can && self.phase == Phase::Running
    }

    /// The name of its button on the file called `name`.
    fn label(&self, name: &str) -> String {
        let button = match self.phase {
            Phase::Done => FileButton::Open,
            Phase::Running => FileButton::Downloading,
            Phase::Failed => FileButton::Retry,
            Phase::Idle => FileButton::Download,
        };
        file_button_label(button, name)
    }
}

fn dimmed(button: El) -> El {
    waiting(button).opacity(DISABLED_OPACITY)
}

/// The dark square download button over an image and in the viewer's bar. Once downloaded it
/// shows the Open glyph.
pub(super) fn overlay_download(
    s: &State,
    key: String,
    (channel, ts, file_id): (&str, &str, &str),
    name: &str,
    t: &Theme,
) -> El {
    let (help, glyph, action) = download_parts(s, channel, ts, file_id);
    let plan = Plan::new(s, channel, ts, file_id);
    let button = row()
        .key(key)
        .role("button")
        .label(plan.label(name))
        .help(help)
        .size(z(32.0), z(32.0))
        .radius(z(6.0))
        .fill(overlay_button_fill())
        .center()
        .child(icon(glyph, z(18.0)).color(rune::Color::WHITE));
    let button = match plan.waits() {
        true => dimmed(button),
        false => clickable(button, overlay_dark(), action),
    };
    dark_ring(button, z(6.0), t)
}

/// The download of this file runs: its button waits, and keeps the focus.
pub(super) fn download_waits(s: &State, channel: &str, ts: &str, file_id: &str) -> bool {
    Plan::new(s, channel, ts, file_id).waits()
}

/// A download button's label, glyph and press action (`None` is disabled).
pub(super) fn download_parts(
    s: &State,
    channel: &str,
    ts: &str,
    file_id: &str,
) -> (
    &'static str,
    &'static rune::Icon,
    Option<impl Fn(&mut State) + 'static>,
) {
    let plan = Plan::new(s, channel, ts, file_id);
    let (label, glyph) = match plan.phase {
        Phase::Done => ("Open downloaded file", &icons::OPEN),
        Phase::Running => ("Downloading", &icons::DOWNLOAD),
        Phase::Failed => ("Retry download", &icons::DOWNLOAD),
        Phase::Idle => ("Download", &icons::DOWNLOAD),
    };
    (label, glyph, plan.action())
}

/// The Download button of a large view that has nothing to show. It never says Retry: beside
/// it that word loads the file again.
pub(super) fn viewer_download(s: &State, key: String, v: &ImageViewer, t: &Theme) -> El {
    let plan = Plan::new(s, &v.channel, &v.ts, &v.file_id);
    let label = match plan.phase {
        Phase::Done => "Open",
        Phase::Running => "Downloading",
        Phase::Idle | Phase::Failed => "Download",
    };
    let can = v.downloadable && s.can_still_download(v);
    if can && plan.waits() {
        return dimmed(card_look(key, label, t));
    }
    card_button(key, label, t, plan.action().filter(|_| can))
}

/// The command that opens a file already downloaded; `None` before that, or with no downloads
/// folder.
pub(super) fn open_command(s: &State, channel: &str, ts: &str, file_id: &str) -> Option<Command> {
    let plan = Plan::new(s, channel, ts, file_id);
    (plan.phase == Phase::Done && plan.can).then_some(plan.command)
}

fn card(s: &State, m: &MessageRow, f: &FileRow, t: &Theme, pane: Pane) -> El {
    head(s, m, f, t, pane)
        .key(format!("file-{}", f.id))
        // CARD_W is the widest: a narrow column gets a narrower card, its button kept whole.
        .w_full()
        .max_w(CARD_W)
        .my(CARD_GAP)
        .radius(CARD_RADIUS)
        .border(HAIRLINE, t.divider)
}

/// The large view a text file of `m` opens in; `None` when it is not offered.
pub(super) fn text_viewer(
    s: &State,
    m: &MessageRow,
    f: &FileRow,
    pane: Pane,
) -> Option<ImageViewer> {
    let channel = s.pane_channel(pane).or(s.conv(pane).selected.as_deref());
    let sent = m.send_state == SendState::Sent;
    ImageViewer::for_text(channel, &m.ts, &m.author, sent, f).map(|v| v.from_message(m))
}

/// The large view a PDF of `m` opens in, where this system draws PDFs.
fn pdf_viewer(s: &State, m: &MessageRow, f: &FileRow, pane: Pane) -> Option<ImageViewer> {
    let channel = s.pane_channel(pane).or(s.conv(pane).selected.as_deref());
    let sent = m.send_state == SendState::Sent;
    ImageViewer::for_pdf(channel, &m.ts, &m.author, sent, f)
        .filter(|v| v.shows(s.view_state().can_view_pdf))
        .map(|v| v.from_message(m))
}

/// The large view a picture drawn as a card opens in.
fn picture_viewer(s: &State, m: &MessageRow, f: &FileRow, pane: Pane) -> Option<ImageViewer> {
    if s.settings.file_previews {
        return None;
    }
    let channel = s.pane_channel(pane).or(s.conv(pane).selected.as_deref());
    let sent = m.send_state == SendState::Sent;
    ImageViewer::open(channel, &m.ts, &m.author, sent, f).map(|v| v.from_message(m))
}

/// A card's one line: tile, name and kind, and its buttons.
pub(super) fn head(s: &State, m: &MessageRow, f: &FileRow, t: &Theme, pane: Pane) -> El {
    // A text file, a PDF or a picture opens in the large view; the card's button stays its own.
    let picture = picture_viewer(s, m, f, pane);
    let steps = picture.is_some();
    let viewer = text_viewer(s, m, f, pane)
        .or_else(|| pdf_viewer(s, m, f, pane))
        .or(picture);
    let open_key = format!("{}file-open-{}", pane.prefix(), f.id);
    let said = file_said_name(&m.files, f);
    let name = text(f.name.clone())
        .font(TextStyle::new(BODY_FONT, 700.0))
        .color(t.text_strong)
        .truncate();
    let info = text(f.info.clone())
        .font(TextStyle::new(SECONDARY_FONT, 400.0))
        .color(t.text_tertiary)
        .truncate();
    // On a button the words are its name and description, not text of their own.
    let (name, info) = match viewer {
        Some(_) => (name.a11y_hidden(), info.a11y_hidden()),
        None => (name, info),
    };
    let body = col()
        .h(CARD_TILE)
        .grow(1.0)
        .flex_basis(CARD_WORDS)
        .min_w(0.0)
        .justify_center()
        .child(name)
        .child(info);
    row()
        .px(CARD_INSET)
        .py(CARD_INSET)
        .gap(z(10.0))
        .center_y()
        .child(match viewer {
            Some(v) => {
                let (key, back) = (open_key.clone(), open_key);
                clickable(
                    card_face(body, t)
                        .key(key)
                        .role("button")
                        .label(card_open_label(&said, f.alt.as_deref()))
                        .append_control_description(f.info.clone())
                        .radius(CARD_TILE_RADIUS),
                    t.row_hover,
                    Some(move |s: &mut State, tx: &mut Tx| {
                        let (v, back) = (v.clone(), back.clone());
                        match steps {
                            true => s.open_card_viewer(v, pane, back, tx),
                            false => s.open_listed_viewer(v, back, tx),
                        }
                    }),
                )
            }
            None => card_face(body, t),
        })
        .child(download_button(s, m, f, t, pane))
}

/// A card's icon tile and words. Where the words would get less than `CARD_WORDS`, the tile
/// wraps to a second line that the clip hides.
fn card_face(body: El, t: &Theme) -> El {
    row_reverse()
        .flex_wrap()
        .clip_rounded(0.0)
        .h(CARD_TILE)
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .gap(z(10.0))
        .child(body)
        .child(
            el().size(CARD_TILE, CARD_TILE)
                .radius(CARD_TILE_RADIUS)
                .fill(t.reaction_fill)
                .center()
                .child(icon(&icons::FILE_22, CARD_ICON).color(t.text_tertiary)),
        )
}

impl State {
    /// Shows the folder downloads are saved in, in the system's file manager; a toast when it
    /// cannot.
    pub(super) fn open_downloads_folder(&mut self) {
        self.command(Command::Files(FilesCommand::OpenDownloadsFolder));
    }
}

/// Download and Open side by side, under a clip that cannot play: the card's button, with Open
/// disabled until there is a file to open, and Show in the file manager once there is.
pub(super) fn fallback_buttons(
    s: &State,
    m: &MessageRow,
    f: &FileRow,
    t: &Theme,
    pane: Pane,
) -> El {
    let channel = s.pane_channel(pane).unwrap_or_default();
    let plan = Plan::new(s, channel, &m.ts, &f.id);
    let said = file_said_name(&m.files, f);
    let second = if plan.phase == Phase::Done {
        reveal_button(f, &said, t, plan.can)
    } else {
        card_button(format!("open-{}", f.id), "Open", t, DISABLED)
            .label(file_button_label(FileButton::Open, &said))
    };
    row()
        .gap(z(6.0))
        .child(file_button(&plan, f, &said, t))
        .child(second)
}

fn reveal_button(f: &FileRow, said: &str, t: &Theme, can: bool) -> El {
    let id = f.id.clone();
    let reveal = can.then_some(move |s: &mut State| {
        s.command(Command::Files(FilesCommand::OpenDownload {
            file_id: id.clone(),
            reveal: true,
        }))
    });
    card_button(format!("reveal-{}", f.id), REVEAL_LABEL, t, reveal)
        .label(file_button_label(FileButton::Reveal(REVEAL_LABEL), said))
}

/// The key of the first of [`fallback_buttons`] and of the card's button.
pub(super) fn fallback_key(file_id: &str) -> String {
    format!("download-{file_id}")
}

/// Download, Retry or Open: one button under one key, so the focus stays on it.
fn file_button(plan: &Plan, f: &FileRow, said: &str, t: &Theme) -> El {
    let words = match plan.phase {
        Phase::Done => "Open",
        Phase::Failed => "Retry",
        Phase::Idle | Phase::Running => "Download",
    };
    let button = card_look(fallback_key(&f.id), words, t).label(plan.label(said));
    match plan.waits() {
        true => dimmed(button),
        false => clickable(button, t.hover_pane, plan.action()),
    }
}

/// The card's buttons: Download, or once downloaded Open and Show in the file manager.
fn download_button(s: &State, m: &MessageRow, f: &FileRow, t: &Theme, pane: Pane) -> El {
    let channel = s.pane_channel(pane).unwrap_or_default();
    let plan = Plan::new(s, channel, &m.ts, &f.id);
    let said = file_said_name(&m.files, f);
    let reveal = (plan.phase == Phase::Done).then(|| reveal_button(f, &said, t, plan.can));
    col()
        .gap(z(4.0))
        .child(file_button(&plan, f, &said, t))
        .children(reveal)
}

#[cfg(target_os = "macos")]
pub(crate) const REVEAL_LABEL: &str = "Show in Finder";
#[cfg(windows)]
pub(crate) const REVEAL_LABEL: &str = "Show in Explorer";
#[cfg(not(any(target_os = "macos", windows)))]
pub(crate) const REVEAL_LABEL: &str = "Show in folder";

pub(crate) fn card_button<M>(
    key: String,
    label: &str,
    t: &Theme,
    action: Option<impl rune::IntoPressHandler<M>>,
) -> El {
    clickable(card_look(key, label, t), t.hover_pane, action)
}

fn card_look(key: String, label: &str, t: &Theme) -> El {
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
        )
}
