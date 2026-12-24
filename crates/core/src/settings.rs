//! App settings: zoom, themes, light or dark, the clock, names, the Enter key,
//! pictures, pane widths, the active workspace and the tray icon, in
//! `<data dir>/settings.json`. No secrets.

use crate::RailTab;
use crate::arrange::{Newcomer, remembered};
use crate::display::{Display, HourClock, NameForm};
use crate::on_view::{Choices, OnView, Prefs};
use crate::quick_reactions::OneClick;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io;
use std::path::Path;

mod theme_choice;
pub use theme_choice::ThemeChoice;

/// Zoom percentages the keys step through.
pub const ZOOM_STEPS: [u16; 11] = [50, 67, 75, 80, 90, 100, 110, 125, 150, 175, 200];
const FILE: &str = "settings.json";

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeId {
    #[default]
    Aubergine,
    Clementine,
    Banana,
    Jade,
    Lagoon,
    Barbra,
    Gray,
    MoodIndigo,
    Custom,
}

impl ThemeId {
    /// The theme named `id` in the file; an unknown one is Aubergine.
    fn from_id(id: &str) -> Self {
        serde_json::from_value(id.into()).unwrap_or_default()
    }
}

/// Light or dark: what the system says, or a fixed choice.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Appearance {
    #[default]
    System,
    Light,
    Dark,
}

impl Appearance {
    /// Whether to draw dark, given what the system says.
    pub fn is_dark(self, system_dark: bool) -> bool {
        match self {
            Appearance::System => system_dark,
            Appearance::Light => false,
            Appearance::Dark => true,
        }
    }
}

/// What plain Enter does in a message box.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EnterKey {
    #[default]
    Sends,
    NewLine,
}

/// How a message row is laid out.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MessageLayout {
    /// Photos beside the messages.
    #[default]
    Clean,
    /// Time, name and text on one line, no photos, less white space.
    Compact,
}

/// A colour as red, green, blue.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rgb(pub u8, pub u8, pub u8);

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Settings {
    pub zoom_percent: u16,
    /// The theme of every workspace without its own. Read through [`Settings::theme_for`].
    #[serde(flatten)]
    pub shared_theme: ThemeChoice,
    /// Each workspace has its own theme.
    pub theme_per_workspace: bool,
    /// By team id; kept while `theme_per_workspace` is off and after a sign-out.
    pub workspace_themes: BTreeMap<String, ThemeChoice>,
    /// The team id of the workspace shown last.
    pub active_team: Option<String>,
    /// The tray (menu bar) icon is shown.
    pub tray_icon: bool,
    pub appearance: Appearance,
    pub clock: HourClock,
    pub names: NameForm,
    pub enter: EnterKey,
    /// Typed emoticons such as `:)` become emoji.
    pub emoticons: bool,
    /// Pictures and previews show; off, they start folded.
    pub show_media: bool,
    /// Animated pictures and custom emoji move by themselves.
    pub play_animations: bool,
    pub layout: MessageLayout,
    /// Where a viewed conversation starts, and what viewing it marks read.
    pub on_view: OnView,
    /// Marking everything as read asks first.
    pub confirm_mark_all: bool,
    /// A message of nothing but emoji draws them large.
    pub large_emoji: bool,
    /// The one-click reactions on a message.
    pub one_click: OneClick,
    /// The default skin tone (1 is none, 2 to 6 the tones); `None` is the account's.
    pub skin_tone: Option<u8>,
    /// Widths the sidebar and the thread pane were dragged to, in view points; `None` is the
    /// default width.
    pub sidebar_width: Option<u32>,
    pub thread_width: Option<u32>,
    /// Every rail tab, in the rail's order, for all workspaces.
    pub rail_order: Vec<RailTab>,
    /// Tabs listed under More instead of the rail; never Home.
    pub rail_hidden: Vec<RailTab>,
    /// Team ids in the rail's order; empty until the first move. A signed out team keeps its place.
    pub workspace_order: Vec<String>,
}

/// The file: the settings, and the one custom colour older versions read.
#[derive(Serialize)]
struct Saved<'a> {
    #[serde(flatten)]
    settings: &'a Settings,
    custom_sidebar: Option<Rgb>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            zoom_percent: 100,
            shared_theme: ThemeChoice::default(),
            theme_per_workspace: false,
            workspace_themes: BTreeMap::new(),
            active_team: None,
            tray_icon: true,
            appearance: Appearance::default(),
            clock: HourClock::default(),
            names: NameForm::default(),
            enter: EnterKey::default(),
            emoticons: true,
            show_media: true,
            play_animations: true,
            layout: MessageLayout::default(),
            on_view: OnView::default(),
            confirm_mark_all: false,
            large_emoji: true,
            one_click: OneClick::default(),
            skin_tone: None,
            sidebar_width: None,
            thread_width: None,
            rail_order: RailTab::ALL.to_vec(),
            rail_hidden: Vec::new(),
            workspace_order: Vec::new(),
        }
    }
}

impl Settings {
    /// The saved settings; defaults when the file is missing or unreadable.
    pub fn load(dir: &Path) -> Settings {
        let file: serde_json::Value = std::fs::read(dir.join(FILE))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        // Each field on its own: a bad value resets that field only.
        let field = |k: &str| file.get(k).cloned();
        let d = Settings::default();
        let width = |k: &str| {
            let w = field(k)?.as_f64()?.round();
            (w >= 1.0 && w <= f64::from(u32::MAX)).then_some(w as u32)
        };
        let mut s = Settings {
            zoom_percent: field("zoom_percent")
                .and_then(|v| serde_json::from_value(v).ok())
                .unwrap_or(d.zoom_percent),
            shared_theme: ThemeChoice::read_shared(&file),
            theme_per_workspace: field("theme_per_workspace")
                .and_then(|v| v.as_bool())
                .unwrap_or(d.theme_per_workspace),
            workspace_themes: ThemeChoice::read_teams(&file),
            active_team: field("active_team").and_then(|v| v.as_str().map(str::to_owned)),
            tray_icon: field("tray_icon")
                .and_then(|v| v.as_bool())
                .unwrap_or(d.tray_icon),
            appearance: field("appearance")
                .and_then(|v| serde_json::from_value(v).ok())
                .unwrap_or(d.appearance),
            clock: field("clock")
                .and_then(|v| serde_json::from_value(v).ok())
                .unwrap_or(d.clock),
            names: field("names")
                .and_then(|v| serde_json::from_value(v).ok())
                .unwrap_or(d.names),
            enter: field("enter")
                .and_then(|v| serde_json::from_value(v).ok())
                .unwrap_or(d.enter),
            emoticons: field("emoticons")
                .and_then(|v| v.as_bool())
                .unwrap_or(d.emoticons),
            show_media: field("show_media")
                .and_then(|v| v.as_bool())
                .unwrap_or(d.show_media),
            play_animations: field("play_animations")
                .and_then(|v| v.as_bool())
                .unwrap_or(d.play_animations),
            layout: field("layout")
                .and_then(|v| serde_json::from_value(v).ok())
                .unwrap_or(d.layout),
            on_view: field("on_view")
                .and_then(|v| serde_json::from_value(v).ok())
                .unwrap_or(d.on_view),
            confirm_mark_all: field("confirm_mark_all")
                .and_then(|v| v.as_bool())
                .unwrap_or(d.confirm_mark_all),
            large_emoji: field("large_emoji")
                .and_then(|v| v.as_bool())
                .unwrap_or(d.large_emoji),
            one_click: field("one_click")
                .and_then(|v| serde_json::from_value(v).ok())
                .unwrap_or(d.one_click),
            skin_tone: field("skin_tone")
                .and_then(|v| v.as_u64())
                .filter(|t| (1..=6).contains(t))
                .map(|t| t as u8),
            sidebar_width: width("sidebar_width"),
            thread_width: width("thread_width"),
            rail_order: remembered(
                &RailTab::ALL,
                &entries(field("rail_order")),
                Newcomer::AfterNeighbour,
            ),
            rail_hidden: entries(field("rail_hidden")),
            workspace_order: entries(field("workspace_order")),
        };
        s.rail_hidden = remembered(&[], &s.rail_hidden, Newcomer::Last);
        s.rail_hidden.retain(|t| *t != RailTab::Home);
        s.workspace_order.retain(|t| !t.is_empty());
        s.workspace_order = remembered(&[], &s.workspace_order, Newcomer::Last);
        s.zoom_percent = s
            .zoom_percent
            .clamp(ZOOM_STEPS[0], ZOOM_STEPS[ZOOM_STEPS.len() - 1]);
        s
    }

    /// What every workspace's labels follow.
    pub fn display(&self) -> Display {
        Display {
            clock: self.clock,
            names: self.names,
        }
    }

    /// What every workspace's sync follows.
    pub fn choices(&self) -> Choices {
        Choices {
            on_view: self.on_view,
            one_click: self.one_click.clone(),
            skin_tone: self.skin_tone,
        }
    }

    /// What a workspace starts with.
    pub fn prefs(&self) -> Prefs {
        Prefs {
            display: self.display(),
            choices: self.choices(),
        }
    }

    /// Writes the file whole or not at all (temp file, then rename). A file there that does not
    /// read as settings is first copied to `settings.json.bad`; if that fails, nothing is written.
    pub fn save(&self, dir: &Path) -> io::Result<()> {
        std::fs::create_dir_all(dir)?;
        keep_unreadable(dir)?;
        let tmp = dir.join(format!("{FILE}.tmp"));
        let file = Saved {
            settings: self,
            custom_sidebar: self.shared_theme.custom.map(|c| c.navigation),
        };
        std::fs::write(
            &tmp,
            serde_json::to_vec_pretty(&file).map_err(io::Error::other)?,
        )?;
        std::fs::rename(&tmp, dir.join(FILE))
    }

    /// The step nearest to the current zoom (the zoom itself when it is a step).
    fn step(&self) -> usize {
        (0..ZOOM_STEPS.len())
            .min_by_key(|&i| ZOOM_STEPS[i].abs_diff(self.zoom_percent))
            .unwrap_or(0)
    }

    /// Whether [`Settings::zoom_in`] has a step left.
    pub fn can_zoom_in(&self) -> bool {
        self.zoom_percent < ZOOM_STEPS[ZOOM_STEPS.len() - 1]
    }

    /// Whether [`Settings::zoom_out`] has a step left.
    pub fn can_zoom_out(&self) -> bool {
        self.zoom_percent > ZOOM_STEPS[0]
    }

    /// Whether [`Settings::zoom_reset`] would change the zoom.
    pub fn can_zoom_reset(&self) -> bool {
        self.zoom_percent != Settings::default().zoom_percent
    }

    pub fn zoom_in(&mut self) {
        let i = (self.step() + 1).min(ZOOM_STEPS.len() - 1);
        self.zoom_percent = ZOOM_STEPS[i];
    }

    pub fn zoom_out(&mut self) {
        self.zoom_percent = ZOOM_STEPS[self.step().saturating_sub(1)];
    }

    pub fn zoom_reset(&mut self) {
        self.zoom_percent = Settings::default().zoom_percent;
    }
}

/// The entries of a list that read; the others are skipped.
fn entries<T: serde::de::DeserializeOwned>(v: Option<serde_json::Value>) -> Vec<T> {
    let list = match v {
        Some(serde_json::Value::Array(list)) => list,
        _ => Vec::new(),
    };
    list.into_iter()
        .filter_map(|v| serde_json::from_value(v).ok())
        .collect()
}

fn keep_unreadable(dir: &Path) -> io::Result<()> {
    let path = dir.join(FILE);
    let bytes = match std::fs::read(&path) {
        Ok(b) => b,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    if !serde_json::from_slice::<serde_json::Value>(&bytes).is_ok_and(|v| v.is_object()) {
        std::fs::copy(&path, dir.join(format!("{FILE}.bad")))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::CustomTheme;

    pub(super) fn dir(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("rs-settings-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn layout_roundtrips_and_bad_value_is_clean() {
        let d = dir("layout");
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
    fn a_bad_on_view_is_the_newest_message() {
        let d = dir("on-view");
        assert_eq!(Settings::load(&d).on_view, OnView::Newest);
        let file = r#"{"on_view":"oldest","confirm_mark_all":true}"#;
        std::fs::write(d.join(FILE), file).unwrap();
        let s = Settings::load(&d);
        assert_eq!((s.on_view, s.confirm_mark_all), (OnView::Newest, true));
    }

    #[test]
    fn bad_emoji_choices_are_the_defaults() {
        let d = dir("emoji");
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
        let d = dir("roundtrip");
        assert_eq!(Settings::load(&d), Settings::default());
        let s = Settings {
            zoom_percent: 125,
            shared_theme: ThemeChoice {
                theme: ThemeId::MoodIndigo,
                custom: Some(CustomTheme::from_sidebar_color(Rgb(1, 2, 3))),
                previous: Some(CustomTheme::from_sidebar_color(Rgb(4, 5, 6))),
            },
            theme_per_workspace: true,
            workspace_themes: [("T1".to_string(), ThemeChoice::default())].into(),
            active_team: None,
            tray_icon: false,
            appearance: Appearance::Dark,
            clock: HourClock::Twelve,
            names: NameForm::Full,
            enter: EnterKey::NewLine,
            emoticons: false,
            show_media: false,
            play_animations: false,
            layout: MessageLayout::Compact,
            on_view: OnView::NewestUnread,
            confirm_mark_all: true,
            large_emoji: false,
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
        };
        s.save(&d).unwrap();
        assert_eq!(Settings::load(&d), s);
        assert!(!d.join("settings.json.tmp").exists());
    }

    #[test]
    fn active_team_round_trips_in_settings() {
        let d = dir("active-team");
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
        let d = dir("tray");
        assert!(Settings::load(&d).tray_icon);
        std::fs::write(d.join("settings.json"), r#"{"tray_icon":false}"#).unwrap();
        assert!(!Settings::load(&d).tray_icon);
        std::fs::write(d.join("settings.json"), r#"{"tray_icon":"no"}"#).unwrap();
        assert!(Settings::load(&d).tray_icon);
    }

    #[test]
    fn settings_corrupt_falls_back() {
        let d = dir("corrupt");
        std::fs::write(d.join("settings.json"), "{ not json").unwrap();
        assert_eq!(Settings::load(&d), Settings::default());
    }

    #[test]
    fn settings_bad_field_keeps_others() {
        let d = dir("badfield");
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
        let d = dir("unknown");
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
        let d = dir("old-file");
        std::fs::write(d.join(FILE), r#"{"zoom_percent":150,"theme":"jade"}"#).unwrap();
        let s = Settings::load(&d);
        assert_eq!(
            (s.appearance, s.zoom_percent, s.shared_theme.theme),
            (Appearance::System, 150, ThemeId::Jade)
        );
    }

    #[test]
    fn a_bad_appearance_keeps_the_other_fields() {
        let d = dir("bad-appearance");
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
        let d = dir("bad-clock");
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
        let d = dir("bad-names");
        std::fs::write(d.join(FILE), r#"{"names":"nick","clock":"twelve"}"#).unwrap();
        let s = Settings::load(&d);
        assert_eq!((s.names, s.clock), (NameForm::Display, HourClock::Twelve));
        std::fs::write(d.join(FILE), r#"{"names":"full"}"#).unwrap();
        assert_eq!(Settings::load(&d).display().names, NameForm::Full);
    }

    #[test]
    fn an_unknown_enter_key_keeps_the_other_fields() {
        let d = dir("bad-enter");
        std::fs::write(d.join(FILE), r#"{"enter":"never","names":"full"}"#).unwrap();
        let s = Settings::load(&d);
        assert_eq!((s.enter, s.names), (EnterKey::Sends, NameForm::Full));
        std::fs::write(d.join(FILE), r#"{"enter":"new_line"}"#).unwrap();
        assert_eq!(Settings::load(&d).enter, EnterKey::NewLine);
    }

    #[test]
    fn a_bad_pane_width_is_none_and_keeps_the_others() {
        let d = dir("bad-width");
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
        let d = dir("emoticons");
        assert!(Settings::load(&d).emoticons);
        std::fs::write(d.join(FILE), r#"{"emoticons":false}"#).unwrap();
        assert!(!Settings::load(&d).emoticons);
        std::fs::write(d.join(FILE), r#"{"emoticons":"no"}"#).unwrap();
        assert!(Settings::load(&d).emoticons);
    }

    #[test]
    fn pictures_show_unless_saved_off() {
        let d = dir("media");
        std::fs::write(d.join(FILE), r#"{"show_media":false}"#).unwrap();
        assert!(!Settings::load(&d).show_media);
        std::fs::write(d.join(FILE), r#"{"show_media":"no","enter":"new_line"}"#).unwrap();
        let s = Settings::load(&d);
        assert_eq!((s.show_media, s.enter), (true, EnterKey::NewLine));
    }

    #[test]
    fn animations_play_unless_saved_off() {
        let d = dir("animations");
        assert!(Settings::load(&d).play_animations);
        std::fs::write(d.join(FILE), r#"{"play_animations":false}"#).unwrap();
        assert!(!Settings::load(&d).play_animations);
        std::fs::write(d.join(FILE), r#"{"play_animations":0}"#).unwrap();
        assert!(Settings::load(&d).play_animations);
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
        let d = dir("appearance");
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
        for (i, bad) in ["{ not json", "[1,2]", ""].into_iter().enumerate() {
            let d = dir(&format!("kept-{i}"));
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
        let d = dir("not-copied");
        Settings::default().save(&d).unwrap();
        std::fs::write(d.join(FILE), r#"{"zoom_percent":"big"}"#).unwrap();
        Settings::default().save(&d).unwrap();
        assert!(!d.join("settings.json.bad").exists());
    }

    #[test]
    fn a_save_that_cannot_keep_the_unreadable_file_fails() {
        let d = dir("no-copy");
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
        let d = dir("clamp");
        std::fs::write(d.join("settings.json"), r#"{"zoom_percent":900}"#).unwrap();
        assert_eq!(Settings::load(&d).zoom_percent, 200);
    }
}
