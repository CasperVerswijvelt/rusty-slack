use super::*;
use crate::settings::tests::scratch;
use crate::theme::palette;
use std::path::Path;

const BLUE: Rgb = Rgb(0x12, 0x64, 0xa3);
const FILE: &str = "settings.json";

fn four(n: u8) -> CustomTheme {
    CustomTheme {
        navigation: Rgb(n, 1, 1),
        selected: Some(Rgb(n, 2, 2)),
        presence: Some(Rgb(n, 3, 3)),
        badge: Some(Rgb(n, 4, 4)),
        sidebar_filled: false,
    }
}

fn chosen(custom: CustomTheme) -> ThemeChoice {
    ThemeChoice {
        theme: ThemeId::Custom,
        custom: Some(custom),
        previous: None,
    }
}

fn load(d: &Path, file: &str) -> Settings {
    std::fs::write(d.join(FILE), file).unwrap();
    Settings::load(d)
}

fn reload(d: &Path, s: &Settings) -> Settings {
    s.save(d).unwrap();
    Settings::load(d)
}

fn saved(d: &Path) -> Value {
    serde_json::from_slice(&std::fs::read(d.join(FILE)).unwrap()).unwrap()
}

/// A whole file as the last version with one custom colour wrote it.
fn old_file(theme: &str, sidebar: &str) -> String {
    format!(
        r#"{{
  "zoom_percent": 110,
  "theme": "{theme}",
  "custom_sidebar": {sidebar},
  "active_team": "T1",
  "tray_icon": true,
  "appearance": "dark",
  "clock": "twenty_four",
  "names": "display",
  "enter": "sends",
  "show_media": true,
  "sidebar_width": 300,
  "thread_width": null
}}"#
    )
}

#[test]
fn old_settings_file_keeps_its_theme() {
    let (_tmp, d) = scratch();
    let blue = CustomTheme::from_sidebar_color(BLUE);
    let color = "[\n    18,\n    100,\n    163\n  ]";
    for (theme, sidebar, id, custom) in [
        ("custom", color, ThemeId::Custom, Some(blue)),
        // The colour picked before the preset stays.
        ("jade", color, ThemeId::Jade, Some(blue)),
        ("mood_indigo", "null", ThemeId::MoodIndigo, None),
        ("custom", "null", ThemeId::Custom, None),
    ] {
        let file = old_file(theme, sidebar);
        let s = load(&d, &file);
        assert_eq!(std::fs::read_to_string(d.join(FILE)).unwrap(), file);
        let again = reload(&d, &s);
        assert_eq!(again, s, "{theme} {sidebar}");
        for s in [s, again] {
            let c = s.theme_for("T1");
            assert_eq!((c.theme, c.custom, c.previous), (id, custom, None));
            assert_eq!(
                palette(c.theme, c.custom.as_ref()),
                palette(id, custom.as_ref())
            );
            assert_eq!((s.zoom_percent, s.sidebar_width), (110, Some(300)));
            assert!(!s.theme_per_workspace);
        }
    }
}

#[test]
fn new_file_still_has_custom_sidebar() {
    let (_tmp, d) = scratch();
    let mut s = Settings::default();
    s.set_theme_for("T1", chosen(four(9)));
    assert_eq!(reload(&d, &s), s);
    let file = saved(&d);
    assert_eq!(file["theme"], "custom");
    assert_eq!(file["custom_sidebar"], serde_json::json!([9, 1, 1]));
    Settings::default().save(&d).unwrap();
    assert_eq!(saved(&d)["custom_sidebar"], Value::Null);
}

#[test]
fn workspace_themes_are_saved_by_team_id() {
    let (_tmp, d) = scratch();
    let mut s = Settings {
        theme_per_workspace: true,
        ..Settings::default()
    };
    let choice = ThemeChoice {
        previous: Some(CustomTheme::from_sidebar_color(BLUE)),
        ..chosen(four(9))
    };
    s.set_theme_for("T1", choice);
    assert_eq!(reload(&d, &s), s);
    let file = saved(&d);
    assert_eq!(file["theme_per_workspace"], true);
    assert_eq!(
        file["workspace_themes"],
        serde_json::json!({"T1": {
            "theme": "custom",
            "custom_theme": {
                "navigation": [9, 1, 1],
                "selected": [9, 2, 2],
                "presence": [9, 3, 3],
                "badge": [9, 4, 4],
                "sidebar_filled": false,
            },
            "previous_theme": {
                "navigation": [18, 100, 163],
                "selected": null,
                "presence": null,
                "badge": null,
                "sidebar_filled": true,
            },
        }})
    );
}

#[test]
fn broken_workspace_theme_is_dropped_alone() {
    let (_tmp, d) = scratch();
    let s = load(
        &d,
        r#"{"theme":"jade","custom_sidebar":[18,100,163],"theme_per_workspace":true,
        "workspace_themes":{
            "T1":{"theme":"banana"},
            "T2":7,
            "T3":{"theme":"neon"},
            "T4":{"custom_theme":null},
            "T5":{"theme":"custom","custom_theme":{"navigation":"red"},
                "previous_theme":{"navigation":[1,2,3],"sidebar_filled":true}},
            "T6":{"theme":"lagoon","previous_theme":[]}}}"#,
    );
    let teams: Vec<&str> = s.workspace_themes.keys().map(String::as_str).collect();
    assert_eq!(teams, ["T1", "T5", "T6"]);
    assert_eq!(s.theme_for("T1").theme, ThemeId::Banana);
    let shared = ThemeChoice {
        theme: ThemeId::Jade,
        ..chosen(CustomTheme::from_sidebar_color(BLUE))
    };
    assert_eq!(*s.theme_for("T2"), shared);
    let broken = s.theme_for("T5");
    assert_eq!((broken.theme, broken.custom), (ThemeId::Custom, None));
    let kept = CustomTheme::from_sidebar_color(Rgb(1, 2, 3));
    assert_eq!(broken.previous, Some(kept));
    assert_eq!(s.theme_for("T6").theme, ThemeId::Lagoon);

    let s = load(
        &d,
        r#"{"theme":"jade","theme_per_workspace":"yes","workspace_themes":[1]}"#,
    );
    assert!(!s.theme_per_workspace && s.workspace_themes.is_empty());
    assert_eq!(s.shared_theme.theme, ThemeId::Jade);
}

#[test]
fn broken_custom_theme_falls_back_to_sidebar_color() {
    let (_tmp, d) = scratch();
    for bad in [
        "7",
        "null",
        "{}",
        r#"{"navigation":[1,2,999],"sidebar_filled":true}"#,
        r#"{"navigation":[1,2,3],"selected":"red","sidebar_filled":true}"#,
    ] {
        let file =
            format!(r#"{{"theme":"custom","custom_sidebar":[18,100,163],"custom_theme":{bad}}}"#);
        let want = chosen(CustomTheme::from_sidebar_color(BLUE));
        assert_eq!(load(&d, &file).shared_theme, want, "{bad}");
    }
}

#[test]
fn workspace_theme_is_separate() {
    let mut s = Settings::default();
    s.set_theme_for("T1", chosen(four(1)));
    assert_eq!(*s.theme_for("T2"), chosen(four(1)), "one for all");

    s.set_theme_per_workspace(true, "T1");
    assert_eq!(*s.theme_for("T1"), chosen(four(1)), "no change yet");
    s.set_theme_for("T1", chosen(four(2)));
    assert_eq!(*s.theme_for("T1"), chosen(four(2)));
    assert_eq!(*s.theme_for("T2"), chosen(four(1)));
    // Signed out: the shared one, read and written.
    assert_eq!(*s.theme_for(""), chosen(four(1)));
    s.set_theme_for("", chosen(four(3)));
    assert_eq!(*s.theme_for("T2"), chosen(four(3)));
    assert_eq!(s.workspace_themes.len(), 1);
}

#[test]
fn switching_mode_loses_no_theme() {
    let (_tmp, d) = scratch();
    let mut s = Settings::default();
    s.set_theme_for("A", chosen(four(1)));
    s.set_theme_per_workspace(true, "A");
    let jade = ThemeChoice {
        theme: ThemeId::Jade,
        ..ThemeChoice::default()
    };
    s.set_theme_for("A", jade);
    s.set_theme_for("B", chosen(four(2)));

    // A has no custom theme: the shared one stays.
    s.set_theme_per_workspace(false, "A");
    let mut s = reload(&d, &s);
    let shared = ThemeChoice {
        theme: ThemeId::Jade,
        ..chosen(four(1))
    };
    assert_eq!(*s.theme_for("A"), shared);
    assert_eq!(*s.theme_for("B"), shared);

    s.set_theme_per_workspace(true, "B");
    assert_eq!(*s.theme_for("A"), jade);
    assert_eq!(*s.theme_for("B"), chosen(four(2)));

    // B's replaces the shared one, which is kept as the previous.
    s.set_theme_per_workspace(false, "B");
    let mut s = reload(&d, &s);
    let shared = ThemeChoice {
        previous: Some(four(1)),
        ..chosen(four(2))
    };
    assert_eq!(s.shared_theme, shared);
    // Off again changes nothing, and a team without its own keeps the shared one.
    s.set_theme_per_workspace(false, "A");
    assert_eq!(s.shared_theme, shared);
    s.set_theme_per_workspace(true, "C");
    s.set_theme_per_workspace(false, "C");
    assert_eq!(s.shared_theme, shared);
    assert_eq!(s.workspace_themes.len(), 2);
}

#[test]
fn turning_off_keeps_the_look_of_a_custom_theme_without_colors() {
    let mut s = Settings::default();
    s.set_theme_for("A", chosen(four(1)));
    s.set_theme_per_workspace(true, "A");
    let none = ThemeChoice {
        theme: ThemeId::Custom,
        ..ThemeChoice::default()
    };
    s.set_theme_for("A", none);
    s.set_theme_per_workspace(false, "A");
    let c = s.shared_theme;
    assert_eq!((c.theme, c.custom), (ThemeId::Aubergine, Some(four(1))));
}

/// Off, on and off without an edit drops nothing: the team's previous stays with the team.
#[test]
fn toggling_again_keeps_the_replaced_shared_theme() {
    let mut s = Settings::default();
    s.set_theme_for("A", chosen(four(1)));
    s.set_theme_per_workspace(true, "A");
    let own = ThemeChoice {
        previous: Some(four(3)),
        ..chosen(four(2))
    };
    s.set_theme_for("A", own);
    let shared = ThemeChoice {
        previous: Some(four(1)),
        ..chosen(four(2))
    };
    for _ in 0..2 {
        s.set_theme_per_workspace(false, "A");
        assert_eq!(s.shared_theme, shared);
        s.set_theme_per_workspace(true, "A");
        assert_eq!(*s.theme_for("A"), own);
    }
}

#[test]
fn applying_keeps_the_replaced_theme() {
    let shared = |n: u8| SharedTheme {
        colors: four(n).colors(),
        old_form: false,
    };
    let mut c = ThemeChoice::default();
    c.apply_shared(&shared(1));
    assert_eq!(c, chosen(four(1)), "nothing replaced");
    c.apply_shared(&shared(2));
    let want = ThemeChoice {
        previous: Some(four(1)),
        ..chosen(four(2))
    };
    assert_eq!(c, want);
    c.apply_shared(&shared(2));
    assert_eq!(c, want, "the same again keeps the previous");

    // A custom theme behind a preset is kept too, but its sidebar is not the one in use.
    let filled = CustomTheme::from_sidebar_color(BLUE);
    let mut c = ThemeChoice {
        theme: ThemeId::Jade,
        ..chosen(filled)
    };
    c.apply_shared(&shared(3));
    assert_eq!(
        c,
        ThemeChoice {
            previous: Some(filled),
            ..chosen(four(3))
        }
    );
    let mut c = chosen(filled);
    c.apply_shared(&shared(3));
    assert!(c.custom.unwrap().sidebar_filled, "stays as in use");
}
