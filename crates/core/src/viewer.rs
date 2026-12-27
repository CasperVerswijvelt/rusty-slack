//! The full-window large view: which file is open and what it shows; for a picture the size it
//! is drawn at, and its zoom and pan. The UI only draws the numbers this module gives.

use crate::view::INLINE;
use crate::{ClipKind, CopyImage, FileRow, MediaKey, Picture};
use slack_store::FileRecord;

/// The most an original may weigh to be decoded for the viewer when Slack gave no thumbnail.
const MAX_ORIGINAL_BYTES: u64 = 8 * 1024 * 1024;
/// The most pixels such an original may have (width x height).
const MAX_ORIGINAL_PIXELS: u64 = 24_000_000;

/// The full-size image of a file: what to load and its size in px.
#[derive(Debug, Clone, PartialEq)]
pub struct FullImage {
    pub key: MediaKey,
    pub w: u32,
    pub h: u32,
    /// The original's size, which the zoom percentages measure: that of `w` x `h` when Slack
    /// gave no other.
    pub natural: (u32, u32),
    /// The original, when `key` is a smaller image and the original is small enough to decode
    /// ([`small_original`]): the viewer swaps it in when zoomed past `w` x `h`.
    pub original: Option<MediaKey>,
    /// What "Copy image" puts on the clipboard.
    pub copy: Option<CopyImage>,
}

/// The original of an inline mimetype, with its size in px, while it is small: a known size under
/// [`MAX_ORIGINAL_BYTES`] and [`MAX_ORIGINAL_PIXELS`]. The one rule for the inline preview and
/// the viewer: nothing bigger is ever decoded, and a file over it shows as a card.
pub(crate) fn small_original(f: &FileRecord) -> Option<(String, (u32, u32))> {
    let mime = f.mimetype.as_deref()?;
    let (w, h) = f.original_w.zip(f.original_h)?;
    let small = f.size.is_some_and(|b| b <= MAX_ORIGINAL_BYTES)
        && u64::from(w) * u64::from(h) <= MAX_ORIGINAL_PIXELS;
    (INLINE.contains(&mime) && small).then_some((f.url_private.clone()?, (w, h)))
}

/// The viewer's image: the largest thumbnail with its size, else the small original. When the
/// inline preview is that original, the viewer reuses its key, so nothing decodes twice.
pub(crate) fn full(f: &FileRecord) -> Option<FullImage> {
    if !f.mimetype.as_deref()?.starts_with("image/") {
        return None;
    }
    let (url, (w, h)) = f
        .thumbs
        .iter()
        .filter_map(|t| Some((t.size, t.url.clone(), t.w.zip(t.h)?)))
        .max_by_key(|(size, ..)| *size)
        .map(|(_, url, dims)| (url, dims))
        .or_else(|| small_original(f))?;
    let natural = f
        .original_w
        .zip(f.original_h)
        .filter(|(w, h)| *w > 0 && *h > 0)
        .unwrap_or((w, h));
    let original = small_original(f)
        .map(|(u, _)| MediaKey(u))
        .filter(|k| k.0 != url);
    (w > 0 && h > 0).then_some(FullImage {
        key: MediaKey(url),
        w,
        h,
        natural,
        original,
        copy: CopyImage::for_file(f),
    })
}

/// Only the loaded image to show: no zooming it past its own size (100% of it).
fn max_scale(full: &FullImage) -> f32 {
    if full.original.is_some() || full.w >= full.natural.0 {
        MAX_SCALE
    } else {
        (full.w as f32 / full.natural.0 as f32).min(MAX_SCALE)
    }
}

/// What the large view shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewerKind {
    /// Zooms, pans and turns.
    Picture,
    /// A video clip: `key` is its still frame, and it does not zoom or pan.
    Video,
    /// A text file or snippet. Its rows are in [`crate::ViewState::text_view`], asked for by
    /// [`crate::TextFilesCommand::Open`]; the image fields are unused.
    Text,
    /// A PDF. Its page is in [`crate::ViewState::pdf_view`], asked for by
    /// [`crate::PdfCommand::Open`]; it zooms and pans as a picture and does not turn.
    Pdf,
}

/// The file open in the large view, with what its top bar shows.
#[derive(Debug, Clone, PartialEq)]
pub struct ImageViewer {
    /// [`crate::FilesCommand::Download`] names the file by these three.
    pub channel: String,
    pub ts: String,
    pub file_id: String,
    pub sender: String,
    pub name: String,
    /// A picture's alt text, where Slack gave one.
    alt: Option<String>,
    /// The full-size image, through the one media cache.
    pub key: MediaKey,
    /// The size in px of `key`'s image.
    pub loaded: (u32, u32),
    /// The original to swap in when zoomed past `loaded`: see [`FullImage::original`].
    pub original: Option<MediaKey>,
    /// The inline preview, drawn while the full image loads.
    pub placeholder: Option<MediaKey>,
    /// How far it is zoomed in and where.
    pub zoom: Zoom,
    /// The sender's profile image.
    pub avatar: Option<MediaKey>,
    /// A bot's emoji avatar: see [`crate::MessageRow::avatar_emoji`].
    pub avatar_emoji: Option<crate::EmojiRef>,
    /// The thread the message is in (its root ts), for View thread.
    pub thread_ts: Option<String>,
    /// The file's page, for Copy link to file.
    pub permalink: Option<String>,
    /// The message's date, for a subtitle past [`ago_label`]'s reach.
    pub date: String,
    /// A Slack file can be downloaded; a picture from a link or a block cannot.
    pub downloadable: bool,
    /// What "Copy image" puts on the clipboard; only pictures have it.
    pub copy: Option<CopyImage>,
    pub kind: ViewerKind,
    /// Its size in px is Slack's, not a stand-in for the player's to replace.
    sized: bool,
}

/// The box of a video nothing told the size of.
const VIDEO_BOX: (u32, u32) = (1280, 720);

impl ImageViewer {
    /// The viewer for file `f` of the message `ts` by `sender` in `channel`. `None` when it
    /// cannot open: no channel, the message is not sent yet, or `f` has no image to show.
    pub fn open(
        channel: Option<&str>,
        ts: &str,
        sender: &str,
        sent: bool,
        f: &FileRow,
    ) -> Option<Self> {
        let full = f.full.as_ref().filter(|_| sent)?;
        let max = max_scale(full);
        Some(ImageViewer {
            channel: channel?.to_string(),
            ts: ts.to_string(),
            file_id: f.id.clone(),
            sender: sender.to_string(),
            name: f.name.clone(),
            alt: f.alt.clone(),
            key: full.key.clone(),
            loaded: (full.w, full.h),
            original: full.original.clone(),
            placeholder: f.preview.as_ref().map(|p| p.key.clone()),
            zoom: Zoom::new(full.natural, max),
            avatar: None,
            avatar_emoji: None,
            thread_ts: None,
            permalink: f.permalink.clone(),
            date: String::new(),
            downloadable: true,
            copy: full.copy.clone(),
            kind: ViewerKind::Picture,
            sized: true,
        })
    }

    /// The viewer for a picture opened from a file list: it has no message, so `channel` and
    /// `ts` are empty and Download goes by file id
    /// ([`crate::FilesCommand::DownloadViewFile`]).
    pub fn for_item(item: &crate::FileItem) -> Option<Self> {
        let (full, placeholder) = match item.large.as_ref()? {
            crate::LargeView::Picture { full, placeholder } => (full, placeholder),
            kind @ (crate::LargeView::Text | crate::LargeView::Pdf) => {
                let kind = match kind {
                    crate::LargeView::Pdf => ViewerKind::Pdf,
                    _ => ViewerKind::Text,
                };
                return Some(ImageViewer {
                    kind,
                    sender: item.sharer.clone(),
                    permalink: item.permalink.clone(),
                    date: item.date_label.clone(),
                    downloadable: !item.external,
                    ..ImageViewer::text(String::new(), "", &item.id, &item.name)
                });
            }
        };
        Some(ImageViewer {
            channel: String::new(),
            ts: String::new(),
            file_id: item.id.clone(),
            sender: item.sharer.clone(),
            name: item.name.clone(),
            alt: item.alt.clone(),
            key: full.key.clone(),
            loaded: (full.w, full.h),
            original: full.original.clone(),
            placeholder: placeholder.clone(),
            zoom: Zoom::new(full.natural, max_scale(full)),
            avatar: None,
            avatar_emoji: None,
            thread_ts: None,
            permalink: item.permalink.clone(),
            date: item.date_label.clone(),
            downloadable: !item.external,
            copy: full.copy.clone().filter(|_| !item.external),
            kind: ViewerKind::Picture,
            sized: true,
        })
    }

    /// The large view for the text file `f` of the message `ts`, as [`ImageViewer::open`] is
    /// for a picture. `None` also when `f` is not text the large view shows.
    pub fn for_text(
        channel: Option<&str>,
        ts: &str,
        sender: &str,
        sent: bool,
        f: &FileRow,
    ) -> Option<Self> {
        f.text.as_ref().filter(|t| sent && t.open)?;
        Some(ImageViewer {
            sender: sender.to_string(),
            permalink: f.permalink.clone(),
            ..ImageViewer::text(channel?.to_string(), ts, &f.id, &f.name)
        })
    }

    /// The large view for the PDF `f` of the message `ts`, as [`ImageViewer::for_text`].
    /// Offered only where [`crate::ViewState::can_view_pdf`].
    pub fn for_pdf(
        channel: Option<&str>,
        ts: &str,
        sender: &str,
        sent: bool,
        f: &FileRow,
    ) -> Option<Self> {
        (f.pdf && sent).then_some(())?;
        Some(ImageViewer {
            kind: ViewerKind::Pdf,
            sender: sender.to_string(),
            permalink: f.permalink.clone(),
            ..ImageViewer::text(channel?.to_string(), ts, &f.id, &f.name)
        })
    }

    /// Whether this system can show it: all but a PDF where none is drawn.
    pub fn shows(&self, can_view_pdf: bool) -> bool {
        self.kind != ViewerKind::Pdf || can_view_pdf
    }

    /// A newly drawn page of `size` px: fitted, and zoomed up to its own pixels.
    pub fn show_page(&mut self, size: (u32, u32)) {
        self.loaded = size;
        self.zoom = Zoom::new(size, 1.0);
    }

    fn text(channel: String, ts: &str, file_id: &str, name: &str) -> Self {
        ImageViewer {
            channel,
            ts: ts.to_string(),
            file_id: file_id.to_string(),
            sender: String::new(),
            name: name.to_string(),
            alt: None,
            key: MediaKey(String::new()),
            loaded: (0, 0),
            original: None,
            placeholder: None,
            zoom: Zoom::new((0, 0), 1.0),
            avatar: None,
            avatar_emoji: None,
            thread_ts: None,
            permalink: None,
            date: String::new(),
            downloadable: true,
            copy: None,
            kind: ViewerKind::Text,
            sized: true,
        }
    }

    pub fn is_video(&self) -> bool {
        self.kind == ViewerKind::Video
    }

    /// The (channel, ts) it was opened from; `None` from a list of files.
    pub fn message(&self) -> Option<(String, String)> {
        (!self.channel.is_empty()).then(|| (self.channel.clone(), self.ts.clone()))
    }

    /// The viewer for video clip `f`, as [`ImageViewer::open`] is for a picture: fitted, never
    /// past its size.
    pub fn for_clip(
        channel: Option<&str>,
        ts: &str,
        sender: &str,
        sent: bool,
        f: &FileRow,
    ) -> Option<Self> {
        let clip = f
            .clip
            .as_ref()
            .filter(|c| sent && c.kind == ClipKind::Video)?;
        let natural = clip.natural.unwrap_or(VIDEO_BOX);
        Some(ImageViewer {
            channel: channel?.to_string(),
            ts: ts.to_string(),
            file_id: f.id.clone(),
            sender: sender.to_string(),
            name: f.name.clone(),
            alt: None,
            key: clip
                .poster
                .as_ref()
                .map_or_else(|| MediaKey(String::new()), |p| p.key.clone()),
            loaded: natural,
            original: None,
            placeholder: None,
            zoom: Zoom::new(natural, 1.0),
            avatar: None,
            avatar_emoji: None,
            thread_ts: None,
            permalink: f.permalink.clone(),
            date: String::new(),
            downloadable: true,
            copy: None,
            kind: ViewerKind::Video,
            sized: clip.natural.is_some(),
        })
    }

    /// The player told its video's size: taken when Slack gave none.
    pub fn fit_player(&mut self, natural: Option<(u32, u32)>) {
        if let Some(n) = natural.filter(|(w, h)| !self.sized && *w > 0 && *h > 0) {
            self.zoom = Zoom::new(n, 1.0);
            self.loaded = n;
            self.sized = true;
        }
    }

    /// The viewer for a picture of the message `ts` (an image from an attachment or a block,
    /// named `id` in the message). `None` when it cannot open: no channel, the message is not
    /// sent yet, or Slack reported no size to measure the zoom by.
    pub fn for_picture(
        channel: Option<&str>,
        ts: &str,
        sender: &str,
        sent: bool,
        id: &str,
        p: &Picture,
    ) -> Option<Self> {
        let natural = p.natural.filter(|_| sent)?;
        Some(ImageViewer {
            channel: channel?.to_string(),
            ts: ts.to_string(),
            file_id: id.to_string(),
            sender: sender.to_string(),
            name: p.title_text().unwrap_or_else(|| "Image".into()),
            alt: p.alt.clone(),
            key: p.preview.key.clone(),
            loaded: natural,
            original: None,
            placeholder: None,
            zoom: Zoom::new(natural, MAX_SCALE),
            avatar: None,
            avatar_emoji: None,
            thread_ts: None,
            permalink: None,
            date: String::new(),
            downloadable: false,
            // A link's or a block's picture is drawn from the image itself.
            copy: Some(CopyImage::new(p.preview.key.clone(), Some(natural), None)),
            kind: ViewerKind::Picture,
            sized: true,
        })
    }

    /// What a screen reader calls it in the large view.
    pub fn spoken_name(&self) -> String {
        crate::a11y::picture_name(self.alt.as_deref(), Some(&self.name))
    }

    /// Adds what the message gives: the sender's picture, its thread and its date.
    pub fn from_message(mut self, m: &crate::MessageRow) -> Self {
        self.avatar = m.avatar.clone();
        self.avatar_emoji = m.avatar_emoji.clone();
        self.thread_ts = m.thread_ts.clone();
        self.date = m.date_label.clone();
        self
    }

    /// The original to load and swap in, once the zoom draws the image past the size of what is
    /// loaded. `None` before that, and when there is no original small enough to decode.
    pub fn wants_original(&self, avail: (f32, f32)) -> Option<&MediaKey> {
        let original = self.original.as_ref()?;
        (self.zoom.size(avail).0 > self.loaded.0 as f32 + 0.5).then_some(original)
    }

    /// "5 hours ago - cat.png": how long ago it was sent (its date past a month) and the name.
    pub fn subtitle(&self, now: i64) -> String {
        let when = ago_label(&self.ts, now).unwrap_or_else(|| self.date.clone());
        format!("{when} \u{2013} {}", self.name)
    }
}

/// The most the viewer zooms in: 400% of the original.
pub const MAX_SCALE: f32 = 4.0;
/// A press that travels no further than this (px) is a click, not a pan.
pub const CLICK_SLOP: f32 = 4.0;
/// How far one arrow key pans, in px.
const PAN_STEP: f32 = 80.0;
/// One press of a zoom button.
const STEP: f32 = 1.25;
/// The zoom steps of one Page Up or Page Down on the slider.
const PAGE_STEPS: i32 = 3;
/// Closer to fit than this is fit.
const EPS: f32 = 1e-3;

/// The zoom and pan of the viewer. Zoom is the scale of the original's size (as in Slack's
/// percentages), between the fit and the most the loaded image allows; pan is where the image's
/// centre sits from the centre of the stage, and is always held inside what keeps the image over
/// the stage.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Zoom {
    /// The original's size in px: what 100% is.
    natural: (u32, u32),
    /// The most it zooms in: [`MAX_SCALE`], less when only a smaller image can be shown.
    max: f32,
    /// `None` is fit, so a resized window keeps fitting.
    scale: Option<f32>,
    pan: (f32, f32),
    /// The pan when the current drag began.
    grab: (f32, f32),
    /// The furthest the pointer has been from where the drag began, in px.
    reach: f32,
    /// Quarter turns clockwise, counted past a full turn so a turn animates the short way.
    turns: i32,
}

impl Zoom {
    /// At fit, for an original of `natural` px that can be shown up to `max` times its size.
    pub fn new(natural: (u32, u32), max: f32) -> Self {
        Zoom {
            natural,
            max,
            scale: None,
            pan: (0.0, 0.0),
            grab: (0.0, 0.0),
            reach: 0.0,
            turns: 0,
        }
    }

    /// The natural size as it shows: the sides swap on a quarter turn.
    fn shown(&self) -> (u32, u32) {
        if self.turns.rem_euclid(2) == 1 {
            (self.natural.1, self.natural.0)
        } else {
            self.natural
        }
    }

    fn fit(&self, avail: (f32, f32)) -> f32 {
        let (w, _) = fit_image(self.shown(), avail);
        match self.shown().0 {
            0 => 0.0,
            n => w / n as f32,
        }
    }

    /// The most it zooms in: never below fit.
    fn limit(&self, avail: (f32, f32)) -> f32 {
        self.max.max(self.fit(avail))
    }

    fn clamp_pan(&self, pan: (f32, f32), scale: f32, avail: (f32, f32)) -> (f32, f32) {
        let (w, h) = self.shown();
        let over = |n: u32, a: f32| ((n as f32 * scale - a) / 2.0).max(0.0);
        let (lx, ly) = (over(w, avail.0), over(h, avail.1));
        (pan.0.clamp(-lx, lx), pan.1.clamp(-ly, ly))
    }

    /// The scale now, from fit to the limit.
    pub fn scale(&self, avail: (f32, f32)) -> f32 {
        let fit = self.fit(avail);
        self.scale.unwrap_or(fit).clamp(fit, self.limit(avail))
    }

    /// The zoom as a percentage of the original.
    pub fn percent(&self, avail: (f32, f32)) -> u32 {
        (self.scale(avail) * 100.0).round() as u32
    }

    pub fn is_fit(&self, avail: (f32, f32)) -> bool {
        self.scale(avail) <= self.fit(avail) + EPS
    }

    /// Back to fit, centred; the turn stays.
    pub fn reset(&mut self) {
        self.scale = None;
        self.pan = (0.0, 0.0);
    }

    /// Turn a quarter clockwise. The pan turns with the image; fit stays fit.
    pub fn rotate(&mut self, avail: (f32, f32)) {
        let was_fit = self.is_fit(avail);
        let pan = self.offset(avail);
        self.turns += 1;
        if was_fit {
            self.reset();
        } else {
            self.pan = self.clamp_pan((-pan.1, pan.0), self.scale(avail), avail);
        }
    }

    /// The turn in radians, clockwise.
    pub fn radians(&self) -> f32 {
        self.turns as f32 * std::f32::consts::FRAC_PI_2
    }

    /// Where the point `local` (px from the top-left of the unturned drawn image) is from the
    /// image's centre on screen, turned with the image.
    fn turned(&self, local: (f32, f32), avail: (f32, f32)) -> (f32, f32) {
        let (w, h) = self.size(avail);
        let (x, y) = (local.0 - w / 2.0, local.1 - h / 2.0);
        match self.turns.rem_euclid(4) {
            0 => (x, y),
            1 => (-y, x),
            2 => (-x, -y),
            _ => (y, -x),
        }
    }

    /// Where the zoom sits between fit (0) and the limit (1), evenly in how much it magnifies:
    /// the slider's knob.
    pub fn fraction(&self, avail: (f32, f32)) -> f32 {
        let fit = self.fit(avail);
        let span = (self.limit(avail) / fit).ln();
        if fit <= 0.0 || span <= 0.0 {
            return 0.0;
        }
        ((self.scale(avail) / fit).ln() / span).clamp(0.0, 1.0)
    }

    /// Zoom to the slider position `t` (0 to 1) around the centre.
    pub fn zoom_to_fraction(&mut self, t: f32, avail: (f32, f32)) {
        let fit = self.fit(avail);
        if fit <= 0.0 {
            return;
        }
        let target = fit * (self.limit(avail) / fit).powf(t.clamp(0.0, 1.0));
        self.zoom_at(target, (0.0, 0.0), avail);
    }

    pub fn can_zoom_in(&self, avail: (f32, f32)) -> bool {
        self.scale(avail) < self.limit(avail) - EPS
    }

    /// Zoom in (`1`) or out (`-1`) one step around the centre.
    pub fn step(&mut self, dir: i32, avail: (f32, f32)) {
        self.zoom_by(STEP.powi(dir), (0.0, 0.0), avail);
    }

    /// A key on the slider: `delta` is the system's, one step for an arrow and more than one
    /// for Page Up and Page Down, which zoom three steps.
    pub fn step_key(&mut self, delta: i32, avail: (f32, f32)) {
        let steps = if delta.abs() > 1 { PAGE_STEPS } else { 1 };
        self.step(delta.signum() * steps, avail);
    }

    /// Fit and the limit as percentages: the ends of the zoom slider.
    pub fn percent_range(&self, avail: (f32, f32)) -> (u32, u32) {
        let as_percent = |s: f32| (s * 100.0).round() as u32;
        (as_percent(self.fit(avail)), as_percent(self.limit(avail)))
    }

    /// The zoom as the slider's value: "150%".
    pub fn percent_text(&self, avail: (f32, f32)) -> String {
        format!("{}%", self.percent(avail))
    }

    /// One arrow key while zoomed: looks one step further towards `toward` (x right, y down),
    /// up to the image's edge. False at fit, where there is nothing to pan.
    pub fn pan_step(&mut self, toward: (f32, f32), avail: (f32, f32)) -> bool {
        if self.is_fit(avail) {
            return false;
        }
        let at = self.offset(avail);
        let pan = (at.0 - toward.0 * PAN_STEP, at.1 - toward.1 * PAN_STEP);
        self.pan = self.clamp_pan(pan, self.scale(avail), avail);
        true
    }

    /// The drawn size in px.
    pub fn size(&self, avail: (f32, f32)) -> (f32, f32) {
        let s = self.scale(avail);
        (self.natural.0 as f32 * s, self.natural.1 as f32 * s)
    }

    /// The pan held inside its limits at the current scale (a resize can narrow them).
    pub fn offset(&self, avail: (f32, f32)) -> (f32, f32) {
        self.clamp_pan(self.pan, self.scale(avail), avail)
    }

    /// Zoom to `target` (clamped) keeping the image point under `anchor` (px from the centre of
    /// `avail`) where it is.
    pub fn zoom_at(&mut self, target: f32, anchor: (f32, f32), avail: (f32, f32)) {
        let fit = self.fit(avail);
        let old = self.scale(avail);
        if old <= 0.0 {
            return;
        }
        let o = self.offset(avail);
        let point = ((anchor.0 - o.0) / old, (anchor.1 - o.1) / old);
        let new = target.clamp(fit, self.limit(avail));
        if new <= fit + EPS {
            self.reset();
            return;
        }
        let pan = (anchor.0 - point.0 * new, anchor.1 - point.1 * new);
        self.scale = Some(new);
        self.pan = self.clamp_pan(pan, new, avail);
    }

    /// Scale by `factor` keeping the image point under `anchor` put.
    pub fn zoom_by(&mut self, factor: f32, anchor: (f32, f32), avail: (f32, f32)) {
        let s = self.scale(avail);
        self.zoom_at(s * factor, anchor, avail);
    }

    /// A click at `local` (px from the drawn image's top-left): fit goes there to the larger of
    /// 100% and twice the fit (so an image near its full size still zooms), within the limit;
    /// any zoom goes back to fit.
    pub fn toggle_at(&mut self, local: (f32, f32), avail: (f32, f32)) {
        if self.is_fit(avail) {
            let (tx, ty) = self.turned(local, avail);
            let (ox, oy) = self.offset(avail);
            let target = (2.0 * self.fit(avail)).max(1.0);
            self.zoom_at(target, (ox + tx, oy + ty), avail);
        } else {
            self.reset();
        }
    }

    /// A pan starts from where the image is now.
    pub fn begin_pan(&mut self, avail: (f32, f32)) {
        self.grab = self.offset(avail);
        self.reach = 0.0;
    }

    /// Whether the drag that began at [`Zoom::begin_pan`] was a click: the pointer never went
    /// further than [`CLICK_SLOP`] from where it began, even if it came back.
    pub fn was_click(&self) -> bool {
        self.reach <= CLICK_SLOP
    }

    /// Pan to where the drag that began at [`Zoom::begin_pan`] has travelled `total` px. It
    /// moves the image once the drag is no longer a click.
    pub fn pan_to(&mut self, total: (f32, f32), avail: (f32, f32)) {
        self.reach = self.reach.max(total.0.hypot(total.1));
        if self.was_click() {
            return;
        }
        let s = self.scale(avail);
        let pan = (self.grab.0 + total.0, self.grab.1 + total.1);
        self.pan = self.clamp_pan(pan, s, avail);
    }
}

/// "just now", "5 minutes ago", "2 hours ago" or "3 days ago" for the message `ts` (Slack's
/// `seconds.micros`) at `now` (unix seconds); older than a month, or a ts that does not parse,
/// gives `None` and the caller shows the date.
pub fn ago_label(ts: &str, now: i64) -> Option<String> {
    let then: i64 = ts.split('.').next()?.parse().ok()?;
    let secs = (now - then).max(0);
    let (n, unit) = match secs {
        0..=59 => return Some("just now".into()),
        60..=3599 => (secs / 60, "minute"),
        3600..=86_399 => (secs / 3600, "hour"),
        86_400..=2_591_999 => (secs / 86_400, "day"),
        _ => return None,
    };
    Some(format!("{n} {unit}{} ago", if n == 1 { "" } else { "s" }))
}

/// The scale factor of one scroll event of `dy` px: scrolling up (positive) zooms in.
pub fn wheel_factor(dy: f32) -> f32 {
    (dy.clamp(-100.0, 100.0) / 200.0).exp()
}

/// The scale factor of one pinch event (`1 + delta`), never collapsing to nothing.
pub fn pinch_factor(delta: f32) -> f32 {
    (1.0 + delta).clamp(0.5, 2.0)
}

/// The size an image of `natural` px is drawn at inside `avail`: fitted, aspect kept, never
/// larger than natural. A size with a zero side gives zero.
fn fit_image(natural: (u32, u32), avail: (f32, f32)) -> (f32, f32) {
    let (w, h) = (natural.0 as f32, natural.1 as f32);
    if w <= 0.0 || h <= 0.0 || avail.0 <= 0.0 || avail.1 <= 0.0 {
        return (0.0, 0.0);
    }
    let scale = (avail.0 / w).min(avail.1 / h).min(1.0);
    (w * scale, h * scale)
}

#[cfg(test)]
mod tests;
