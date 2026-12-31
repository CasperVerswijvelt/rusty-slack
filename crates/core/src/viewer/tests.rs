use super::*;
use slack_store::ThumbRecord;

#[test]
fn fit_shrinks_to_the_limiting_side_and_keeps_aspect() {
    assert_eq!(fit_image((2000, 1000), (1000.0, 800.0)), (1000.0, 500.0));
    assert_eq!(fit_image((1000, 2000), (1000.0, 800.0)), (400.0, 800.0));
}

#[test]
fn fit_never_upscales() {
    assert_eq!(fit_image((300, 200), (1000.0, 800.0)), (300.0, 200.0));
}

#[test]
fn fit_of_nothing_is_nothing() {
    assert_eq!(fit_image((0, 200), (1000.0, 800.0)), (0.0, 0.0));
    assert_eq!(fit_image((300, 200), (0.0, 800.0)), (0.0, 0.0));
}

const NAT: (u32, u32) = (2000, 1000);
const AVAIL: (f32, f32) = (1000.0, 800.0);

fn zoomed(scale: f32, anchor: (f32, f32)) -> Zoom {
    let mut z = Zoom::new(NAT, MAX_SCALE);
    z.zoom_at(scale, anchor, AVAIL);
    z
}

fn viewer_of(natural: (u32, u32)) -> ImageViewer {
    let f = file(Some(FullImage {
        key: MediaKey("k".into()),
        w: natural.0,
        h: natural.1,
        natural,
        original: None,
        copy: None,
    }));
    ImageViewer::open(Some("C1"), "1.1", "Ada", true, &f).unwrap()
}

#[test]
fn zoom_is_clamped_between_fit_and_400_percent() {
    assert_eq!(Zoom::new(NAT, MAX_SCALE).fit(AVAIL), 0.5);
    assert_eq!(zoomed(9.0, (0.0, 0.0)).scale(AVAIL), MAX_SCALE);
    let mut z = zoomed(2.0, (0.0, 0.0));
    z.zoom_at(0.1, (0.0, 0.0), AVAIL);
    assert!(z.is_fit(AVAIL));
    assert_eq!(z.scale(AVAIL), 0.5);
    assert_eq!(z.offset(AVAIL), (0.0, 0.0));
}

#[test]
fn a_small_image_fits_at_its_natural_size_and_zooms_to_400() {
    let small = (300, 200);
    let mut z = Zoom::new(small, MAX_SCALE);
    assert_eq!(z.scale(AVAIL), 1.0);
    z.zoom_at(9.0, (0.0, 0.0), AVAIL);
    assert_eq!(z.scale(AVAIL), 4.0);
    z.zoom_at(0.2, (0.0, 0.0), AVAIL);
    assert!(z.is_fit(AVAIL));
}

#[test]
fn zoom_keeps_the_point_under_the_cursor_put() {
    // The image point under the anchor, in natural px from the image centre.
    let under = |z: &Zoom, a: (f32, f32)| {
        let s = z.scale(AVAIL);
        let o = z.offset(AVAIL);
        ((a.0 - o.0) / s, (a.1 - o.1) / s)
    };
    let anchor = (120.0, -60.0);
    let mut z = Zoom::new(NAT, MAX_SCALE);
    let before = under(&z, anchor);
    z.zoom_at(1.0, anchor, AVAIL);
    let after = under(&z, anchor);
    assert!((before.0 - after.0).abs() < 1e-3 && (before.1 - after.1).abs() < 1e-3);
    z.zoom_by(1.5, anchor, AVAIL);
    let again = under(&z, anchor);
    assert!((before.0 - again.0).abs() < 1e-3 && (before.1 - again.1).abs() < 1e-3);
}

#[test]
fn zoom_near_an_edge_stops_at_the_pan_limit() {
    // At 100% the image is 2000 x 1000 in 1000 x 800: it may move 500 and 100.
    let z = zoomed(1.0, (600.0, 390.0));
    assert_eq!(z.offset(AVAIL), (-500.0, -100.0));
    let z = zoomed(1.0, (-600.0, -390.0));
    assert_eq!(z.offset(AVAIL), (500.0, 100.0));
}

#[test]
fn an_image_smaller_than_the_stage_on_one_axis_stays_centred_there() {
    let tall = (400, 2000);
    let mut z = Zoom::new(tall, MAX_SCALE);
    z.zoom_at(1.0, (50.0, 50.0), AVAIL);
    let (x, y) = z.offset(AVAIL);
    assert_eq!(x, 0.0);
    assert!(y != 0.0);
}

#[test]
fn panning_follows_the_drag_and_stops_at_the_limits() {
    let mut z = zoomed(1.0, (0.0, 0.0));
    z.begin_pan(AVAIL);
    z.pan_to((-200.0, 30.0), AVAIL);
    assert_eq!(z.offset(AVAIL), (-200.0, 30.0));
    z.pan_to((-9000.0, 9000.0), AVAIL);
    assert_eq!(z.offset(AVAIL), (-500.0, 100.0));
    // The next drag starts from there.
    z.begin_pan(AVAIL);
    z.pan_to((100.0, 0.0), AVAIL);
    assert_eq!(z.offset(AVAIL), (-400.0, 100.0));
}

#[test]
fn fit_cannot_be_panned() {
    let mut z = Zoom::new(NAT, MAX_SCALE);
    z.begin_pan(AVAIL);
    z.pan_to((300.0, 300.0), AVAIL);
    assert_eq!(z.offset(AVAIL), (0.0, 0.0));
}

#[test]
fn a_click_toggles_between_fit_and_100_percent_at_the_point() {
    let mut v = viewer_of(NAT);
    // Fit draws 1000 x 500, the click is at its top-left corner: 100% there holds that
    // corner as near the stage as the pan limit allows.
    v.zoom.toggle_at((0.0, 0.0), AVAIL);
    assert_eq!(v.zoom.percent(AVAIL), 100);
    assert_eq!(v.zoom.offset(AVAIL), (500.0, 100.0));
    v.zoom.toggle_at((10.0, 10.0), AVAIL);
    assert_eq!(v.zoom.percent(AVAIL), 50);
    assert!(v.zoom.is_fit(AVAIL));
}

#[test]
fn a_click_goes_to_the_larger_of_100_percent_and_twice_the_fit_within_the_limit() {
    let click = |natural: (u32, u32), max: f32| {
        let mut z = Zoom::new(natural, max);
        z.toggle_at((0.0, 0.0), AVAIL);
        z.scale(AVAIL)
    };
    // A large photo: fit 0.5, 100% is larger than twice that.
    assert_eq!(click((2000, 1000), MAX_SCALE), 1.0);
    // Fits at 80%: twice is 160%.
    assert_eq!(click((1250, 600), MAX_SCALE), 1.6);
    // A small image shows at its size and goes to twice that.
    assert_eq!(click((300, 200), MAX_SCALE), 2.0);
    // Only a smaller image is loaded: the limit wins.
    assert_eq!(click((2000, 1000), 0.75), 0.75);
    assert_eq!(click((300, 200), 1.5), 1.5);
    // A click when zoomed goes back to fit.
    let mut z = Zoom::new((300, 200), MAX_SCALE);
    z.toggle_at((0.0, 0.0), AVAIL);
    z.toggle_at((0.0, 0.0), AVAIL);
    assert!(z.is_fit(AVAIL));
}

#[test]
fn an_enlarged_small_image_zooms_by_the_buttons_and_the_slider() {
    let mut z = Zoom::new((300, 200), MAX_SCALE);
    z.toggle_at((0.0, 0.0), AVAIL);
    z.step(1, AVAIL);
    assert_eq!(z.scale(AVAIL), 2.5);
    z.zoom_to_fraction(1.0, AVAIL);
    assert_eq!(z.scale(AVAIL), 4.0);
    z.zoom_to_fraction(0.0, AVAIL);
    assert!(z.is_fit(AVAIL));
    z.step(-1, AVAIL);
    assert!(z.is_fit(AVAIL));
}

#[test]
fn a_page_key_on_the_slider_steps_further_than_an_arrow() {
    let mut v = viewer_of(NAT);
    v.zoom.step_key(1, AVAIL);
    let arrow = v.zoom.percent(AVAIL);
    v.zoom.step_key(-1, AVAIL);
    v.zoom.step_key(10, AVAIL);
    assert!(v.zoom.percent(AVAIL) > arrow);
    v.zoom.step_key(-10, AVAIL);
    assert_eq!(v.zoom.percent(AVAIL), 50);
}

#[test]
fn the_buttons_step_around_the_centre_and_fit_resets() {
    let mut v = viewer_of(NAT);
    v.zoom.step(1, AVAIL);
    assert_eq!(v.zoom.percent(AVAIL), 63);
    v.zoom.step(-1, AVAIL);
    assert_eq!(v.zoom.percent(AVAIL), 50);
    v.zoom.step(-1, AVAIL);
    assert_eq!(v.zoom.percent(AVAIL), 50);
    for _ in 0..20 {
        v.zoom.step(1, AVAIL);
    }
    assert_eq!(v.zoom.percent(AVAIL), 400);
    assert!(!v.zoom.can_zoom_in(AVAIL));
    v.zoom.reset();
    assert_eq!(v.zoom.percent(AVAIL), 50);
}

#[test]
fn a_window_resize_keeps_fit_and_narrows_the_pan() {
    let mut v = viewer_of(NAT);
    assert_eq!(v.zoom.size((600.0, 800.0)), (600.0, 300.0));
    v.zoom.zoom_by(8.0, (0.0, 0.0), AVAIL);
    v.zoom.begin_pan(AVAIL);
    v.zoom.pan_to((-9000.0, 0.0), AVAIL);
    assert_eq!(v.zoom.offset(AVAIL).0, -3500.0);
    // A window the zoomed image fits in leaves nothing to pan.
    assert_eq!(v.zoom.offset((9000.0, 800.0)).0, 0.0);
}

#[test]
fn scroll_and_pinch_factors_zoom_in_when_positive_and_stay_bounded() {
    assert!(wheel_factor(10.0) > 1.0 && wheel_factor(-10.0) < 1.0);
    assert_eq!(wheel_factor(5000.0), wheel_factor(100.0));
    assert!(pinch_factor(0.1) > 1.0 && pinch_factor(-0.1) < 1.0);
    assert_eq!(pinch_factor(-5.0), 0.5);
}

#[test]
fn a_quarter_turn_swaps_the_fit_and_turns_the_pan() {
    let mut z = Zoom::new(NAT, MAX_SCALE);
    // 2000 x 1000 turned is 1000 x 2000: it fits 1000 x 800 at 0.4.
    z.rotate(AVAIL);
    assert_eq!(z.scale(AVAIL), 0.4);
    assert!(z.is_fit(AVAIL));
    assert_eq!(z.size(AVAIL), (800.0, 400.0));
    assert_eq!(z.radians(), std::f32::consts::FRAC_PI_2);
    // Zoomed in, the pan limits use the turned sides and the pan turns with the image.
    z.zoom_at(1.0, (0.0, 0.0), AVAIL);
    z.begin_pan(AVAIL);
    z.pan_to((0.0, 9000.0), AVAIL);
    assert_eq!(z.offset(AVAIL), (0.0, 600.0));
    z.rotate(AVAIL);
    assert_eq!(z.offset(AVAIL), (-500.0, 0.0));
    // Four turns are a full circle on screen and keep counting up.
    z.rotate(AVAIL);
    z.rotate(AVAIL);
    assert_eq!(z.radians(), 2.0 * std::f32::consts::PI);
}

#[test]
fn a_point_on_a_turned_image_lands_where_the_turn_puts_it() {
    let mut z = Zoom::new(NAT, MAX_SCALE);
    // Fit draws 1000 x 500 (unturned): the top-left is (-500, -250) from the centre.
    assert_eq!(z.turned((0.0, 0.0), AVAIL), (-500.0, -250.0));
    z.rotate(AVAIL);
    // Turned clockwise, the top-left corner goes to the top-right: x = -y, y = x.
    let (w, h) = z.size(AVAIL);
    assert_eq!(z.turned((0.0, 0.0), AVAIL), (h / 2.0, -w / 2.0));
}

#[test]
fn the_slider_runs_from_fit_to_400_percent() {
    let mut v = viewer_of(NAT);
    assert_eq!(v.zoom.fraction(AVAIL), 0.0);
    v.zoom.zoom_to_fraction(1.0, AVAIL);
    assert_eq!(v.zoom.percent(AVAIL), 400);
    assert!((v.zoom.fraction(AVAIL) - 1.0).abs() < 1e-4);
    v.zoom.zoom_to_fraction(0.5, AVAIL);
    // Halfway is the geometric middle of 50% and 400%.
    assert_eq!(v.zoom.percent(AVAIL), 141);
    v.zoom.zoom_to_fraction(0.0, AVAIL);
    assert!(v.zoom.is_fit(AVAIL));
}

#[test]
fn the_age_of_a_message_reads_in_the_largest_whole_unit() {
    let ago = |secs: i64| ago_label("1000000.000100", 1_000_000 + secs);
    assert_eq!(ago(5).as_deref(), Some("just now"));
    assert_eq!(ago(60).as_deref(), Some("1 minute ago"));
    assert_eq!(ago(5 * 3600 + 40).as_deref(), Some("5 hours ago"));
    assert_eq!(ago(86_400 * 2).as_deref(), Some("2 days ago"));
    assert_eq!(ago(86_400 * 40), None);
    assert_eq!(ago_label("junk", 5), None);
    // A clock behind the message reads as now.
    assert_eq!(ago(-30).as_deref(), Some("just now"));
    let mut v = viewer_of(NAT);
    v.ts = "1000000.0001".into();
    v.date = "Nov 14th, 2023".into();
    assert_eq!(
        v.subtitle(1_000_000 + 3 * 3600),
        "3 hours ago \u{2013} cat.png"
    );
    assert_eq!(
        v.subtitle(1_000_000 + 86_400 * 90),
        "Nov 14th, 2023 \u{2013} cat.png"
    );
}

fn file(full: Option<FullImage>) -> FileRow {
    FileRow {
        id: "F1".into(),
        alt: None,
        name: "cat.png".into(),
        size_label: String::new(),
        kind_label: String::new(),
        info: String::new(),
        preview: None,
        full,
        permalink: Some("https://w.slack.com/files/U1/F1/cat.png".into()),
        edit_url: None,
        clip: None,
        text: None,
        pdf: false,
        downloadable: true,
        can_delete: false,
    }
}

fn some_full() -> Option<FullImage> {
    Some(FullImage {
        key: MediaKey("k".into()),
        w: 720,
        h: 480,
        natural: (720, 480),
        original: None,
        copy: None,
    })
}

#[test]
fn open_takes_the_full_image_and_names_the_sender() {
    let f = file(some_full());
    let v = ImageViewer::open(Some("C1"), "1.1", "Ada", true, &f).unwrap();
    assert_eq!(
        (v.channel.as_str(), v.ts.as_str(), v.file_id.as_str()),
        ("C1", "1.1", "F1")
    );
    assert_eq!((v.sender.as_str(), v.name.as_str()), ("Ada", "cat.png"));
    assert_eq!((v.key, v.loaded), (MediaKey("k".into()), (720, 480)));
}

#[test]
fn it_does_not_open_without_an_image_a_channel_or_a_sent_message() {
    let open = |c, sent, f: &FileRow| ImageViewer::open(c, "1.1", "Ada", sent, f);
    assert!(open(Some("C1"), true, &file(None)).is_none());
    assert!(open(None, true, &file(some_full())).is_none());
    assert!(open(Some("C1"), false, &file(some_full())).is_none());
}

fn text_file(open: bool) -> FileRow {
    FileRow {
        text: Some(crate::TextPreview {
            open,
            ..Default::default()
        }),
        ..file(None)
    }
}

#[test]
fn a_text_file_opens_from_a_message_where_the_large_view_takes_it() {
    let open = |sent, f: &FileRow| ImageViewer::for_text(Some("C1"), "1.1", "Ada", sent, f);
    let v = open(true, &text_file(true)).unwrap();
    assert_eq!((v.kind, v.sender.as_str()), (ViewerKind::Text, "Ada"));
    assert_eq!(v.message(), Some(("C1".into(), "1.1".into())));
    assert!(v.downloadable);
    assert!(open(true, &text_file(false)).is_none());
    assert!(open(false, &text_file(true)).is_none());
    assert!(open(true, &file(None)).is_none());
}

fn record() -> FileRecord {
    FileRecord {
        id: "F1".into(),
        name: None,
        title: None,
        mimetype: Some("image/png".into()),
        filetype: Some("png".into()),
        size: Some(100_000),
        url_private: Some("https://files/orig.png".into()),
        url_private_download: None,
        thumbs: Vec::new(),
        original_w: Some(1600),
        original_h: Some(1200),
        permalink: None,
        ..FileRecord::default()
    }
}

fn thumb(size: u32, w: Option<u32>) -> ThumbRecord {
    ThumbRecord {
        size,
        url: format!("https://files/t{size}.png"),
        w,
        h: w.map(|w| w * 3 / 4),
    }
}

#[test]
fn full_is_the_largest_thumbnail_with_its_size() {
    let mut f = record();
    f.thumbs = vec![
        thumb(360, Some(360)),
        thumb(720, Some(720)),
        thumb(480, Some(480)),
    ];
    let got = full(&f).unwrap();
    assert_eq!(got.key, MediaKey("https://files/t720.png".into()));
    assert_eq!((got.w, got.h), (720, 540));
}

#[test]
fn full_skips_a_larger_thumbnail_without_a_size() {
    let mut f = record();
    f.thumbs = vec![thumb(360, Some(360)), thumb(720, None)];
    let got = full(&f).unwrap();
    assert_eq!(got.key, MediaKey("https://files/t360.png".into()));
    assert_eq!((got.w, got.h), (360, 270));
}

#[test]
fn full_falls_back_to_a_small_original() {
    let f = record();
    let got = full(&f).unwrap();
    assert_eq!(got.key, MediaKey("https://files/orig.png".into()));
    assert_eq!((got.w, got.h), (1600, 1200));
    // A thumbnail without a size is as good as none.
    let mut f = record();
    f.thumbs = vec![thumb(720, None)];
    assert_eq!(
        full(&f).unwrap().key,
        MediaKey("https://files/orig.png".into())
    );
}

#[test]
fn full_never_decodes_a_big_or_unsized_original() {
    let mut pixels = record();
    pixels.original_w = Some(8000);
    pixels.original_h = Some(6000);
    assert!(full(&pixels).is_none());
    let mut bytes = record();
    bytes.size = Some(16 * 1024 * 1024);
    assert!(full(&bytes).is_none());
    let mut unknown = record();
    unknown.size = None;
    assert!(full(&unknown).is_none());
    let mut svg = record();
    svg.mimetype = Some("image/svg+xml".into());
    assert!(full(&svg).is_none());
    let mut text = record();
    text.mimetype = Some("text/plain".into());
    assert!(full(&text).is_none());
}

#[test]
fn a_big_original_without_thumbnails_is_a_card_not_an_inline_image() {
    let mut big = record();
    big.original_w = Some(8000);
    big.original_h = Some(6000);
    let row = crate::view::file_row(&big);
    assert!(row.preview.is_none() && row.full.is_none());
    let mut heavy = record();
    heavy.size = Some(16 * 1024 * 1024);
    let row = crate::view::file_row(&heavy);
    assert!(row.preview.is_none() && row.full.is_none());
}

#[test]
fn a_small_original_is_the_preview_and_the_viewer_reuses_its_key() {
    let row = crate::view::file_row(&record());
    let key = row.preview.expect("an inline preview").key;
    assert_eq!(key, MediaKey("https://files/orig.png".into()));
    assert_eq!(row.full.expect("a viewer image").key, key);
}

/// A file whose largest thumbnail is 720 wide and whose original is 2880 x 2160.
fn thumbed(original_bytes: u64) -> ImageViewer {
    let mut f = record();
    f.thumbs = vec![thumb(720, Some(720))];
    f.original_w = Some(2880);
    f.original_h = Some(2160);
    f.size = Some(original_bytes);
    let row = crate::view::file_row(&f);
    ImageViewer::open(Some("C1"), "1.1", "Ada", true, &row).unwrap()
}

#[test]
fn percentages_measure_the_original_and_it_loads_once_zoomed_past_the_thumbnail() {
    let mut v = thumbed(1_000_000);
    let avail = (1000.0, 800.0);
    // Fit: 1000 wide of 2880, the thumbnail (720 wide) is upscaled a little, so the original
    // is wanted at once.
    assert_eq!(v.zoom.percent(avail), 35);
    let orig = MediaKey("https://files/orig.png".into());
    assert_eq!(v.wants_original(avail), Some(&orig));
    // A window the fit is smaller than the thumbnail in: the thumbnail is enough.
    assert_eq!(v.wants_original((600.0, 800.0)), None);
    v.zoom.zoom_at(4.0, (0.0, 0.0), avail);
    assert_eq!(v.zoom.percent(avail), 400);
    assert_eq!(v.wants_original((600.0, 800.0)), Some(&orig));
}

#[test]
fn an_original_over_the_cap_clamps_the_zoom_to_the_thumbnails_size() {
    let v = thumbed(16 * 1024 * 1024);
    let avail = (600.0, 800.0);
    assert_eq!(v.original, None);
    assert_eq!(v.wants_original(avail), None);
    // 720 of 2880 px: 25% of the original shows the thumbnail at 100%.
    let mut z = v.zoom;
    z.zoom_at(4.0, (0.0, 0.0), avail);
    assert_eq!(z.percent(avail), 25);
    assert!(!z.can_zoom_in(avail));
}

#[test]
fn a_pan_that_returns_to_its_start_is_not_a_click() {
    let mut z = zoomed(1.0, (0.0, 0.0));
    z.begin_pan(AVAIL);
    z.pan_to((2.0, 1.0), AVAIL);
    assert!(z.was_click());
    assert_eq!(z.offset(AVAIL), (0.0, 0.0));
    z.pan_to((60.0, 0.0), AVAIL);
    z.pan_to((1.0, 0.0), AVAIL);
    assert!(!z.was_click());
    z.begin_pan(AVAIL);
    assert!(z.was_click());
}

/// The viewer of a video with poster and size `natural`.
fn of_video(natural: Option<(u32, u32)>, sent: bool) -> Option<ImageViewer> {
    let mut f = slack_store::FileRecord {
        id: "F1".into(),
        mimetype: Some("video/mp4".into()),
        ..Default::default()
    };
    (f.original_w, f.original_h) = (natural.map(|n| n.0), natural.map(|n| n.1));
    let row = crate::view::file_row(&f);
    ImageViewer::for_clip(Some("C1"), "1.1", "Ada", sent, &row)
}

#[test]
fn a_clip_opens_fitted_at_its_size_and_never_past_it() {
    let v = of_video(Some((640, 360)), true).unwrap();
    assert!(v.is_video() && v.downloadable);
    assert_eq!(v.zoom.size(AVAIL), (640.0, 360.0));
    let v = of_video(Some((2000, 1000)), true).unwrap();
    assert_eq!(v.zoom.size(AVAIL), (1000.0, 500.0));
    assert!(of_video(Some((640, 360)), false).is_none(), "not sent");
}

/// Without a size from Slack the player's is taken, else the box is 16:9.
#[test]
fn a_clip_without_a_size_takes_the_players() {
    let mut v = of_video(None, true).unwrap();
    assert_eq!(v.zoom.size(AVAIL), (1000.0, 562.5));
    v.fit_player(None);
    v.fit_player(Some((300, 400)));
    assert_eq!(v.zoom.size(AVAIL), (300.0, 400.0));
    let mut sized = of_video(Some((640, 360)), true).unwrap();
    sized.fit_player(Some((300, 400)));
    assert_eq!(sized.zoom.size(AVAIL), (640.0, 360.0));
}

#[test]
fn only_a_video_opens_as_a_clip() {
    let f = slack_store::FileRecord {
        id: "F1".into(),
        mimetype: Some("audio/mpeg".into()),
        ..Default::default()
    };
    let row = crate::view::file_row(&f);
    assert!(ImageViewer::for_clip(Some("C1"), "1.1", "Ada", true, &row).is_none());
}

#[test]
fn arrow_steps_pan_a_zoomed_picture_and_stop_at_its_edges() {
    let mut z = Zoom::new(NAT, MAX_SCALE);
    assert!(!z.pan_step((1.0, 0.0), AVAIL), "nothing to pan at fit");
    // 2000x1000 in 1000x800: 500 to spare each way across, 100 up and down.
    z.zoom_at(1.0, (0.0, 0.0), AVAIL);
    assert!(z.pan_step((1.0, 0.0), AVAIL));
    assert_eq!(z.offset(AVAIL), (-PAN_STEP, 0.0));
    for _ in 0..100 {
        assert!(z.pan_step((1.0, 1.0), AVAIL));
    }
    assert_eq!(z.offset(AVAIL), (-500.0, -100.0));
}

#[test]
fn the_zoom_range_runs_from_fit_to_the_limit() {
    let z = Zoom::new(NAT, MAX_SCALE);
    assert_eq!(z.percent_range(AVAIL), (50, 400));
}
