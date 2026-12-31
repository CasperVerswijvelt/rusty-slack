use super::*;
use crate::clip::ClipSpeed;
use crate::theme::CustomTheme;

/// A temp folder of this test's own, removed when the guard drops: keep it bound.
pub(super) fn scratch() -> (tempfile::TempDir, std::path::PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().to_path_buf();
    (tmp, dir)
}

#[test]
fn layout_roundtrips_and_bad_value_is_clean() {
    let (_tmp, d) = scratch();
    assert_eq!(Settings::load(&d).layout, MessageLayout::Clean);
    let s = Settings {
        layout: MessageLayout::Compact,
        ..Settings::default()
    };
    s.save(&d).unwrap();
    assert_eq!(Settings::load(&d).layout, MessageLayout::Compact);
    std::fs::write(d.join(FILE), r#"{"layout":"cosy","zoom_percent":125}"#).unwrap();
    let s = Settings::load(&d);
    assert_eq!((s.layout, s.zoom_percent), (MessageLayout::Clean, 125));
}

#[test]
fn notification_choices_roundtrip_and_bad_values_reset_one_field() {
    use crate::notify_sound::{NotifyChoices, Sound, SoundChoices};
    let (_tmp, d) = scratch();
    assert_eq!(Settings::load(&d).notifications, NotifyChoices::default());
    let s = Settings {
        notifications: NotifyChoices {
            thread_replies: false,
            show_text: false,
            focused_sound: true,
            flash_taskbar: false,
            sounds: SoundChoices {
                direct: Sound::Ping,
                mention: Sound::None,
                other: Sound::Pop,
                vip: Some(Sound::None),
            },
        },
        ..Settings::default()
    };
    s.save(&d).unwrap();
    assert_eq!(Settings::load(&d).notifications, s.notifications);
    let file = r#"{"notifications":{"thread_replies":"no","show_text":false,
        "sounds":{"direct":"gong","mention":"knock","other":3,"vip":"gong"}}}"#;
    std::fs::write(d.join(FILE), file).unwrap();
    let got = Settings::load(&d).notifications;
    assert_eq!((got.thread_replies, got.show_text), (true, false));
    // A file from before these two: no sound on screen, and the taskbar flashes.
    assert_eq!((got.focused_sound, got.flash_taskbar), (false, true));
    assert_eq!(
        (got.sounds.direct, got.sounds.mention, got.sounds.other),
        (Sound::System, Sound::Knock, Sound::System)
    );
    assert_eq!(got.sounds.vip, None);
}

#[test]
fn a_bad_on_view_is_the_newest_message() {
    let (_tmp, d) = scratch();
    assert_eq!(Settings::load(&d).on_view, OnView::Newest);
    let file = r#"{"on_view":"oldest","confirm_mark_all":true}"#;
    std::fs::write(d.join(FILE), file).unwrap();
    let s = Settings::load(&d);
    assert_eq!((s.on_view, s.confirm_mark_all), (OnView::Newest, true));
}

#[test]
fn bad_emoji_choices_are_the_defaults() {
    let (_tmp, d) = scratch();
    let s = Settings::load(&d);
    assert_eq!(
        (s.large_emoji, s.one_click, s.skin_tone),
        (true, OneClick::MostUsed, None)
    );
    let file = r#"{"large_emoji":"no","one_click":{"own":["a"]},"skin_tone":7}"#;
    std::fs::write(d.join(FILE), file).unwrap();
    let s = Settings::load(&d);
    assert_eq!(
        (s.large_emoji, s.one_click, s.skin_tone),
        (true, OneClick::MostUsed, None)
    );
}

#[test]
fn zoom_can_move_only_while_a_step_is_left() {
    let at = |zoom_percent| Settings {
        zoom_percent,
        ..Settings::default()
    };
    let can = |s: Settings| (s.can_zoom_out(), s.can_zoom_in(), s.can_zoom_reset());
    assert_eq!(can(at(50)), (false, true, true));
    assert_eq!(can(at(100)), (true, true, false));
    assert_eq!(can(at(200)), (true, false, true));
}

#[test]
fn settings_roundtrip() {
    let (_tmp, d) = scratch();
    assert_eq!(Settings::load(&d), Settings::default());
    let s = Settings {
        window: Some(crate::SavedWindow {
            x: -200,
            y: 40,
            width: 2400,
            height: 1600,
            scale_percent: 200,
            maximized: true,
            full_screen: false,
        }),
        zoom_percent: 125,
        shared_theme: ThemeChoice {
            theme: ThemeId::MoodIndigo,
            custom: Some(CustomTheme::from_sidebar_color(Rgb(1, 2, 3))),
            previous: Some(CustomTheme::from_sidebar_color(Rgb(4, 5, 6))),
        },
        theme_per_workspace: true,
        workspace_themes: [("T1".to_string(), ThemeChoice::default())].into(),
        active_team: None,
        search_excluded: [("T1".to_string(), vec!["C1".to_string()])].into(),
        tray_icon: false,
        download_dir: None,
        appearance: Appearance::Dark,
        clock: HourClock::Twelve,
        names: NameForm::Full,
        enter: EnterKey::NewLine,
        up_arrow: UpArrow::MessageList,
        reminder_time: RemindTime::new(8, 30).unwrap(),
        font: UiFont::System,
        link_previews: false,
        file_previews: false,
        emoticons: false,
        show_media: false,
        play_animations: Some(false),
        underline_links: true,
        reduce_motion: true,
        announce_messages: false,
        send_sound: true,
        alt_reminder: true,
        layout: MessageLayout::Compact,
        on_view: OnView::NewestUnread,
        confirm_mark_all: true,
        large_emoji: false,
        show_typing: false,
        color_swatches: false,
        emoji_as_text: true,
        one_click: OneClick::Own(["eyes", "fire", "+1"].map(str::to_string)),
        skin_tone: Some(1),
        sidebar_width: Some(300),
        thread_width: Some(512),
        rail_order: vec![
            RailTab::Files,
            RailTab::Home,
            RailTab::Dms,
            RailTab::Activity,
            RailTab::Later,
        ],
        rail_hidden: vec![RailTab::Later],
        workspace_order: vec!["T2".into(), "T1".into()],
        spell_check: false,
        spell_languages: vec!["nl_NL".into()],
        clip_speed: ClipSpeed::Faster,
        rail_icons_only: true,
        hidden_top: vec![TopSlot::Threads],
        notifications: crate::notify_sound::NotifyChoices {
            show_text: false,
            ..Default::default()
        },
    };
    s.save(&d).unwrap();
    assert_eq!(Settings::load(&d), s);
    assert!(!d.join("settings.json.tmp").exists());
}

#[test]
fn active_team_round_trips_in_settings() {
    let (_tmp, d) = scratch();
    let s = Settings {
        active_team: Some("T2".into()),
        ..Settings::default()
    };
    s.save(&d).unwrap();
    assert_eq!(Settings::load(&d), s);
    // A file from before the field, or a bad value, has none.
    std::fs::write(d.join("settings.json"), r#"{"zoom_percent":150}"#).unwrap();
    assert_eq!(Settings::load(&d).active_team, None);
    std::fs::write(d.join("settings.json"), r#"{"active_team":7}"#).unwrap();
    assert_eq!(Settings::load(&d).active_team, None);
}

#[test]
fn tray_icon_is_on_unless_saved_off() {
    let (_tmp, d) = scratch();
    assert!(Settings::load(&d).tray_icon);
    std::fs::write(d.join("settings.json"), r#"{"tray_icon":false}"#).unwrap();
    assert!(!Settings::load(&d).tray_icon);
    std::fs::write(d.join("settings.json"), r#"{"tray_icon":"no"}"#).unwrap();
    assert!(Settings::load(&d).tray_icon);
}

#[test]
fn settings_corrupt_falls_back() {
    let (_tmp, d) = scratch();
    std::fs::write(d.join("settings.json"), "{ not json").unwrap();
    assert_eq!(Settings::load(&d), Settings::default());
}

#[test]
fn settings_bad_field_keeps_others() {
    let (_tmp, d) = scratch();
    std::fs::write(
        d.join("settings.json"),
        r#"{"zoom_percent":"big","theme":"jade","custom_sidebar":[1,2,3]}"#,
    )
    .unwrap();
    let s = Settings::load(&d);
    assert_eq!((s.zoom_percent, s.shared_theme.theme), (100, ThemeId::Jade));
    let custom = CustomTheme::from_sidebar_color(Rgb(1, 2, 3));
    assert_eq!(s.shared_theme.custom, Some(custom));
    std::fs::write(
        d.join("settings.json"),
        r#"{"zoom_percent":150,"theme":"custom","custom_sidebar":[999,0,0]}"#,
    )
    .unwrap();
    let s = Settings::load(&d);
    assert_eq!(
        (s.zoom_percent, s.shared_theme.theme, s.shared_theme.custom),
        (150, ThemeId::Custom, None)
    );
}

#[test]
fn settings_unknown_fields_ignored() {
    let (_tmp, d) = scratch();
    std::fs::write(
        d.join("settings.json"),
        r#"{"zoom_percent":150,"theme":"neon","future":{"a":1}}"#,
    )
    .unwrap();
    let s = Settings::load(&d);
    assert_eq!(s.zoom_percent, 150);
    assert_eq!(s.shared_theme.theme, ThemeId::Aubergine);
    std::fs::write(d.join("settings.json"), r#"{"theme":"jade","other":true}"#).unwrap();
    let s = Settings::load(&d);
    assert_eq!((s.shared_theme.theme, s.zoom_percent), (ThemeId::Jade, 100));
}

#[test]
fn a_file_without_appearance_follows_the_system() {
    let (_tmp, d) = scratch();
    std::fs::write(d.join(FILE), r#"{"zoom_percent":150,"theme":"jade"}"#).unwrap();
    let s = Settings::load(&d);
    assert_eq!(
        (s.appearance, s.zoom_percent, s.shared_theme.theme),
        (Appearance::System, 150, ThemeId::Jade)
    );
}

#[test]
fn a_bad_appearance_keeps_the_other_fields() {
    let (_tmp, d) = scratch();
    for bad in [r#""sepia""#, "7"] {
        let file = format!(r#"{{"appearance":{bad},"zoom_percent":150,"theme":"jade"}}"#);
        std::fs::write(d.join(FILE), file).unwrap();
        let s = Settings::load(&d);
        assert_eq!(
            (s.appearance, s.zoom_percent, s.shared_theme.theme),
            (Appearance::System, 150, ThemeId::Jade)
        );
    }
}

#[test]
fn an_unknown_clock_keeps_the_other_fields() {
    let (_tmp, d) = scratch();
    for bad in [r#""sundial""#, "12"] {
        let file = format!(r#"{{"clock":{bad},"appearance":"dark","zoom_percent":150}}"#);
        std::fs::write(d.join(FILE), file).unwrap();
        let s = Settings::load(&d);
        assert_eq!(
            (s.clock, s.appearance, s.zoom_percent),
            (HourClock::TwentyFour, Appearance::Dark, 150)
        );
    }
    std::fs::write(d.join(FILE), r#"{"clock":"twelve"}"#).unwrap();
    assert_eq!(Settings::load(&d).display().clock, HourClock::Twelve);
}

#[test]
fn an_unknown_name_form_keeps_the_other_fields() {
    let (_tmp, d) = scratch();
    std::fs::write(d.join(FILE), r#"{"names":"nick","clock":"twelve"}"#).unwrap();
    let s = Settings::load(&d);
    assert_eq!((s.names, s.clock), (NameForm::Display, HourClock::Twelve));
    std::fs::write(d.join(FILE), r#"{"names":"full"}"#).unwrap();
    assert_eq!(Settings::load(&d).display().names, NameForm::Full);
}

#[test]
fn an_unknown_enter_key_keeps_the_other_fields() {
    let (_tmp, d) = scratch();
    std::fs::write(d.join(FILE), r#"{"enter":"never","names":"full"}"#).unwrap();
    let s = Settings::load(&d);
    assert_eq!((s.enter, s.names), (EnterKey::Sends, NameForm::Full));
    std::fs::write(d.join(FILE), r#"{"enter":"new_line"}"#).unwrap();
    assert_eq!(Settings::load(&d).enter, EnterKey::NewLine);
}

#[test]
fn a_bad_pane_width_is_none_and_keeps_the_others() {
    let (_tmp, d) = scratch();
    for bad in ["0", "-300", "0.2", r#""wide""#, "null", "1e12"] {
        let file = format!(r#"{{"sidebar_width":{bad},"thread_width":500.4}}"#);
        std::fs::write(d.join(FILE), file).unwrap();
        let s = Settings::load(&d);
        assert_eq!(
            (s.sidebar_width, s.thread_width),
            (None, Some(500)),
            "{bad}"
        );
    }
}

#[test]
fn emoticons_convert_unless_saved_off() {
    let (_tmp, d) = scratch();
    assert!(Settings::load(&d).emoticons);
    std::fs::write(d.join(FILE), r#"{"emoticons":false}"#).unwrap();
    assert!(!Settings::load(&d).emoticons);
    std::fs::write(d.join(FILE), r#"{"emoticons":"no"}"#).unwrap();
    assert!(Settings::load(&d).emoticons);
}

#[test]
fn pictures_show_unless_saved_off() {
    let (_tmp, d) = scratch();
    std::fs::write(d.join(FILE), r#"{"show_media":false}"#).unwrap();
    assert!(!Settings::load(&d).show_media);
    std::fs::write(d.join(FILE), r#"{"show_media":"no","enter":"new_line"}"#).unwrap();
    let s = Settings::load(&d);
    assert_eq!((s.show_media, s.enter), (true, EnterKey::NewLine));
}

#[test]
fn animations_follow_reduce_motion_until_chosen() {
    let (_tmp, d) = scratch();
    let load = |json: &str| {
        std::fs::write(d.join(FILE), json).unwrap();
        Settings::load(&d)
    };
    // An old saved `true` was the default: not chosen.
    for unchosen in ["{}", r#"{"play_animations":true}"#, r#"{"animations":0}"#] {
        let mut s = load(unchosen);
        assert_eq!(s.play_animations, None, "{unchosen}");
        assert!(s.animations_play(false));
        assert!(!s.animations_play(true));
        s.reduce_motion = true;
        assert!(!s.animations_play(false), "our own switch counts too");
    }
    // Our key wins over the old one.
    let both = r#"{"animations":true,"play_animations":false}"#;
    assert_eq!(load(both).play_animations, Some(true));
    assert_eq!(
        load(r#"{"play_animations":false}"#).play_animations,
        Some(false)
    );
    for choice in [true, false] {
        let s = Settings {
            play_animations: Some(choice),
            ..Settings::default()
        };
        s.save(&d).unwrap();
        // An older version reads the old key.
        let written: serde_json::Value =
            serde_json::from_slice(&std::fs::read(d.join(FILE)).unwrap()).unwrap();
        assert_eq!(written["play_animations"], serde_json::json!(choice));
        let s = Settings::load(&d);
        assert_eq!(s.play_animations, Some(choice));
        assert_eq!(s.animations_play(true), choice);
    }
}

#[test]
fn the_choice_wins_over_the_system_and_system_follows_it() {
    for system in [false, true] {
        assert_eq!(Appearance::System.is_dark(system), system);
        assert!(!Appearance::Light.is_dark(system));
        assert!(Appearance::Dark.is_dark(system));
    }
}

#[test]
fn each_appearance_round_trips() {
    let (_tmp, d) = scratch();
    for appearance in [Appearance::System, Appearance::Light, Appearance::Dark] {
        let s = Settings {
            appearance,
            ..Settings::default()
        };
        s.save(&d).unwrap();
        assert_eq!(Settings::load(&d), s);
    }
}

#[test]
fn an_unreadable_file_is_kept_beside_the_next_save() {
    for bad in ["{ not json", "[1,2]", ""] {
        let (_tmp, d) = scratch();
        std::fs::write(d.join(FILE), bad).unwrap();
        Settings::default().save(&d).unwrap();
        assert_eq!(
            std::fs::read_to_string(d.join("settings.json.bad")).unwrap(),
            bad
        );
        assert_eq!(Settings::load(&d), Settings::default());
    }
}

#[test]
fn a_readable_or_missing_file_is_not_copied() {
    let (_tmp, d) = scratch();
    Settings::default().save(&d).unwrap();
    std::fs::write(d.join(FILE), r#"{"zoom_percent":"big"}"#).unwrap();
    Settings::default().save(&d).unwrap();
    assert!(!d.join("settings.json.bad").exists());
}

#[test]
fn a_save_that_cannot_keep_the_unreadable_file_fails() {
    let (_tmp, d) = scratch();
    std::fs::write(d.join(FILE), "{ not json").unwrap();
    // A folder in the way: the copy cannot be written.
    std::fs::create_dir(d.join("settings.json.bad")).unwrap();
    assert!(Settings::default().save(&d).is_err());
    assert_eq!(std::fs::read_to_string(d.join(FILE)).unwrap(), "{ not json");
}

#[test]
fn zoom_steps_clamp() {
    let mut s = Settings::default();
    s.zoom_in();
    assert_eq!(s.zoom_percent, 110);
    s.zoom_out();
    s.zoom_out();
    assert_eq!(s.zoom_percent, 90);
    for _ in 0..20 {
        s.zoom_out();
    }
    assert_eq!(s.zoom_percent, 50);
    for _ in 0..20 {
        s.zoom_in();
    }
    assert_eq!(s.zoom_percent, 200);
    // A value between steps snaps to the nearest first.
    s.zoom_percent = 118;
    s.zoom_in();
    assert_eq!(s.zoom_percent, 150);
    s.zoom_percent = 118;
    s.zoom_out();
    assert_eq!(s.zoom_percent, 110);
    s.zoom_reset();
    assert_eq!(s.zoom_percent, 100);
    // A file value out of range is clamped on load.
    let (_tmp, d) = scratch();
    std::fs::write(d.join("settings.json"), r#"{"zoom_percent":900}"#).unwrap();
    assert_eq!(Settings::load(&d).zoom_percent, 200);
}

#[test]
fn the_download_folder_roundtrips_and_a_relative_path_is_ignored() {
    let (_tmp, d) = scratch();
    assert_eq!(Settings::load(&d).download_dir, None);
    let chosen = d.join("files");
    let s = Settings {
        download_dir: Some(chosen.clone()),
        ..Settings::default()
    };
    s.save(&d).unwrap();
    assert_eq!(Settings::load(&d).download_dir, Some(chosen));
    for bad in [r#""files""#, r#""""#, "7"] {
        let file = format!(r#"{{"download_dir":{bad},"zoom_percent":125}}"#);
        std::fs::write(d.join(FILE), file).unwrap();
        let s = Settings::load(&d);
        assert_eq!((s.download_dir, s.zoom_percent), (None, 125), "{bad}");
    }
}

#[test]
fn the_accessibility_switches_roundtrip_and_start_off() {
    let (_tmp, d) = scratch();
    let mut s = Settings::load(&d);
    assert!(!s.underline_links && !s.reduce_motion);
    (s.underline_links, s.reduce_motion) = (true, true);
    s.save(&d).unwrap();
    assert_eq!(Settings::load(&d), s);
    std::fs::write(
        d.join(FILE),
        r#"{"underline_links":1,"reduce_motion":true}"#,
    )
    .unwrap();
    let s = Settings::load(&d);
    assert_eq!((s.underline_links, s.reduce_motion), (false, true));
}

#[test]
fn messages_are_announced_unless_saved_off() {
    let (_tmp, d) = scratch();
    assert!(Settings::load(&d).announce_messages);
    std::fs::write(d.join(FILE), r#"{"announce_messages":false}"#).unwrap();
    assert!(!Settings::load(&d).announce_messages);
}

#[test]
fn up_reminder_time_and_font_default_roundtrip_and_reset_alone() {
    let (_tmp, d) = scratch();
    let s = Settings::load(&d);
    assert_eq!(s.up_arrow, UpArrow::EditLast);
    assert_eq!(s.reminder_time, RemindTime::new(9, 0).unwrap());
    assert_eq!(s.font, UiFont::App);
    let s = Settings {
        up_arrow: UpArrow::MessageList,
        reminder_time: RemindTime::new(17, 30).unwrap(),
        font: UiFont::System,
        ..Settings::default()
    };
    s.save(&d).unwrap();
    assert_eq!(Settings::load(&d), s);
    let file = std::fs::read_to_string(d.join(FILE)).unwrap();
    assert!(file.contains(r#""reminder_time": "17:30""#), "{file}");
    for bad in [r#""9:15""#, r#""24:00""#, r#""nine""#, "9", r#""+9:00""#] {
        let file =
            format!(r#"{{"reminder_time":{bad},"font":"comic","up_arrow":3,"zoom_percent":125}}"#);
        std::fs::write(d.join(FILE), file).unwrap();
        let s = Settings::load(&d);
        assert_eq!(s.reminder_time, RemindTime::default(), "{bad}");
        assert_eq!(
            (s.font, s.up_arrow, s.zoom_percent),
            (UiFont::App, UpArrow::EditLast, 125)
        );
    }
}

#[test]
fn previews_are_on_when_absent_and_each_saves() {
    let (_tmp, d) = scratch();
    let s = Settings::load(&d);
    assert!(s.link_previews && s.file_previews);
    std::fs::write(
        d.join(FILE),
        r#"{"link_previews":false,"file_previews":"no"}"#,
    )
    .unwrap();
    let s = Settings::load(&d);
    assert!(!s.link_previews && s.file_previews);
}

#[test]
fn hidden_top_items_roundtrip_and_unknown_names_are_ignored() {
    let (_tmp, d) = scratch();
    assert!(Settings::load(&d).hidden_top.is_empty());
    let mut s = Settings::default();
    s.set_top_hidden(TopSlot::Later, true);
    s.set_top_hidden(TopSlot::People, true);
    s.set_top_hidden(TopSlot::People, false);
    s.save(&d).unwrap();
    assert_eq!(Settings::load(&d).hidden_top, [TopSlot::Later]);
    let file = r#"{"hidden_top":["files",3,"threads","threads"]}"#;
    std::fs::write(d.join(FILE), file).unwrap();
    assert_eq!(Settings::load(&d).hidden_top, [TopSlot::Threads]);
}

#[test]
fn spell_check_and_clip_speed_default_and_reset_alone() {
    let (_tmp, d) = scratch();
    let got = |s: Settings| (s.spell_check, s.clip_speed);
    // A file from before the languages loads as Automatic, and a bad entry drops alone.
    std::fs::write(d.join(FILE), r#"{"spell_check":true}"#).unwrap();
    assert!(Settings::load(&d).spell_languages.is_empty());
    std::fs::write(d.join(FILE), r#"{"spell_languages":[3,"fr-FR"]}"#).unwrap();
    assert_eq!(Settings::load(&d).spell_languages, ["fr-FR"]);
    std::fs::remove_file(d.join(FILE)).unwrap();
    assert_eq!(got(Settings::load(&d)), (true, ClipSpeed::Normal));
    let file = r#"{"spell_check":"no","clip_speed":"2"}"#;
    std::fs::write(d.join(FILE), file).unwrap();
    assert_eq!(got(Settings::load(&d)), (true, ClipSpeed::Double));
    let file = r#"{"spell_check":false,"clip_speed":3}"#;
    std::fs::write(d.join(FILE), file).unwrap();
    assert_eq!(got(Settings::load(&d)), (false, ClipSpeed::Normal));
}

#[test]
fn left_out_channels_are_kept_per_workspace_and_old_files_load() {
    let (_tmp, d) = scratch();
    std::fs::write(d.join(FILE), r#"{"tray_icon":false}"#).unwrap();
    let mut s = Settings::load(&d);
    assert!(s.search_excluded.is_empty() && !s.tray_icon);
    s.set_search_excluded("T1", "C1", true);
    s.set_search_excluded("T1", "C2", true);
    s.set_search_excluded("T2", "C9", true);
    s.set_search_excluded("T1", "C1", false);
    s.set_search_excluded("", "C3", true);
    s.save(&d).unwrap();
    let s = Settings::load(&d);
    assert_eq!(s.search_excluded("T1"), ["C2"]);
    assert_eq!(s.search_excluded("T2"), ["C9"]);
    assert_eq!(s.search_excluded.len(), 2);
    // A bad entry drops alone.
    let file = r#"{"search_excluded":{"T1":[3,"C1"],"T2":"C9"}}"#;
    std::fs::write(d.join(FILE), file).unwrap();
    let s = Settings::load(&d);
    assert_eq!(s.search_excluded("T1"), ["C1"]);
    assert!(s.search_excluded("T2").is_empty());
}
