//! App settings: zoom, themes, light or dark, the clock, names, the Enter key,
//! pictures, pane widths, the active workspace, the download folder and the tray icon, in
//! `<data dir>/settings.json`. No secrets.

use crate::SavedWindow;
use crate::arrange::{Newcomer, remembered};
use crate::clip::ClipSpeed;
use crate::display::{Display, HourClock, NameForm};
use crate::notify_sound::NotifyChoices;
use crate::on_view::{Choices, OnView, Prefs};
use crate::quick_reactions::OneClick;
use crate::{RailTab, RemindTime, TopSlot};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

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

    /// The fixed choice that shows the other way: `/darkmode`.
    pub fn toggled(self, system_dark: bool) -> Appearance {
        match self.is_dark(system_dark) {
            true => Appearance::Light,
            false => Appearance::Dark,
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

/// What Up does in an empty message box.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UpArrow {
    #[default]
    EditLast,
    MessageList,
}

/// The font of the interface.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UiFont {
    /// Lato, shipped with the app.
    #[default]
    App,
    System,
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
    /// The main window as last seen; `None` until a real run has shown one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub window: Option<SavedWindow>,
    /// The theme of every workspace without its own. Read through [`Settings::theme_for`].
    #[serde(flatten)]
    pub shared_theme: ThemeChoice,
    /// Each workspace has its own theme.
    pub theme_per_workspace: bool,
    /// By team id; kept while `theme_per_workspace` is off and after a sign-out.
    pub workspace_themes: BTreeMap<String, ThemeChoice>,
    /// The team id of the workspace shown last.
    pub active_team: Option<String>,
    /// The channels left out of search results, by team id, in the order added.
    pub search_excluded: BTreeMap<String, Vec<String>>,
    /// The tray (menu bar) icon is shown.
    pub tray_icon: bool,
    /// Where downloads are saved, an absolute path; `None` is the system's Downloads folder.
    pub download_dir: Option<PathBuf>,
    pub appearance: Appearance,
    pub clock: HourClock,
    pub names: NameForm,
    pub enter: EnterKey,
    pub up_arrow: UpArrow,
    /// When "Tomorrow" and "Next week" remind.
    pub reminder_time: RemindTime,
    pub font: UiFont,
    /// Typed emoticons such as `:)` become emoji.
    pub emoticons: bool,
    /// Pictures and previews show; off, they start folded.
    pub show_media: bool,
    /// Links unfurl under a message.
    pub link_previews: bool,
    /// Files and pictures show ahead of a press; off, each is a plain card.
    pub file_previews: bool,
    /// Animated pictures and custom emoji move by themselves, `None` until chosen: then they do
    /// unless motion is reduced ([`Settings::animations_play`]). The file key is not the old
    /// `play_animations`, whose `true` was the default and says nothing.
    #[serde(rename = "animations")]
    pub play_animations: Option<bool>,
    /// Links to websites are always underlined.
    pub underline_links: bool,
    /// Reduce motion, on top of the system's setting.
    pub reduce_motion: bool,
    /// A message arriving on screen is said to a screen reader.
    pub announce_messages: bool,
    /// A sound when a message you wrote here goes out.
    pub send_sound: bool,
    pub layout: MessageLayout,
    /// Where a viewed conversation starts, and what viewing it marks read.
    pub on_view: OnView,
    /// Marking everything as read asks first.
    pub confirm_mark_all: bool,
    /// A message of nothing but emoji draws them large.
    pub large_emoji: bool,
    /// Who is typing shows under a message box.
    pub show_typing: bool,
    /// A square of the colour follows a hex value in a message.
    pub color_swatches: bool,
    /// Emoji in messages and reactions are text: a custom one is `:name:`, none is large.
    pub emoji_as_text: bool,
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
    /// Text fields mark misspelled words.
    pub spell_check: bool,
    /// The dictionaries spell check was told to use, as the system names them; empty is
    /// Automatic.
    pub spell_languages: Vec<String>,
    /// The speed audio plays at until a clip's own button changes it.
    pub clip_speed: ClipSpeed,
    /// The rail's items are icons without captions, for all workspaces.
    pub rail_icons_only: bool,
    /// Items hidden from the sidebar's top group, for all workspaces.
    pub hidden_top: Vec<TopSlot>,
    /// Sending a picture without a description asks first.
    pub alt_reminder: bool,
    /// What notifies on this computer, what it shows and how it sounds.
    pub notifications: NotifyChoices,
}

/// The file: the settings, and the two keys older versions read.
#[derive(Serialize)]
struct Saved<'a> {
    #[serde(flatten)]
    settings: &'a Settings,
    custom_sidebar: Option<Rgb>,
    #[serde(skip_serializing_if = "Option::is_none")]
    play_animations: Option<bool>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            zoom_percent: 100,
            window: None,
            shared_theme: ThemeChoice::default(),
            theme_per_workspace: false,
            workspace_themes: BTreeMap::new(),
            active_team: None,
            search_excluded: BTreeMap::new(),
            tray_icon: true,
            download_dir: None,
            appearance: Appearance::default(),
            clock: HourClock::default(),
            names: NameForm::default(),
            enter: EnterKey::default(),
            up_arrow: UpArrow::default(),
            reminder_time: RemindTime::default(),
            font: UiFont::default(),
            emoticons: true,
            show_media: true,
            link_previews: true,
            file_previews: true,
            play_animations: None,
            underline_links: false,
            reduce_motion: false,
            announce_messages: true,
            send_sound: false,
            layout: MessageLayout::default(),
            on_view: OnView::default(),
            confirm_mark_all: false,
            large_emoji: true,
            show_typing: true,
            color_swatches: true,
            emoji_as_text: false,
            one_click: OneClick::default(),
            skin_tone: None,
            sidebar_width: None,
            thread_width: None,
            rail_order: RailTab::ALL.to_vec(),
            rail_hidden: Vec::new(),
            workspace_order: Vec::new(),
            spell_check: true,
            spell_languages: Vec::new(),
            clip_speed: ClipSpeed::default(),
            rail_icons_only: false,
            alt_reminder: false,
            hidden_top: Vec::new(),
            notifications: NotifyChoices::default(),
        }
    }
}

impl Settings {
    /// Whether a message draws its emoji large; `only_emoji` says it holds nothing else.
    pub fn draws_large(&self, only_emoji: bool) -> bool {
        only_emoji && self.large_emoji && !self.emoji_as_text
    }

    /// Whether animated pictures move by themselves. `system_reduced` is the system's Reduce
    /// Motion; ours counts the same.
    pub fn animations_play(&self, system_reduced: bool) -> bool {
        self.play_animations
            .unwrap_or(!(system_reduced || self.reduce_motion))
    }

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
            window: field("window")
                .and_then(|v| serde_json::from_value::<SavedWindow>(v).ok())
                .and_then(SavedWindow::sane),
            zoom_percent: field("zoom_percent")
                .and_then(|v| serde_json::from_value(v).ok())
                .unwrap_or(d.zoom_percent),
            shared_theme: ThemeChoice::read_shared(&file),
            theme_per_workspace: field("theme_per_workspace")
                .and_then(|v| v.as_bool())
                .unwrap_or(d.theme_per_workspace),
            workspace_themes: ThemeChoice::read_teams(&file),
            active_team: field("active_team").and_then(|v| v.as_str().map(str::to_owned)),
            search_excluded: by_team(field("search_excluded")),
            tray_icon: field("tray_icon")
                .and_then(|v| v.as_bool())
                .unwrap_or(d.tray_icon),
            download_dir: field("download_dir")
                .and_then(|v| v.as_str().map(PathBuf::from))
                .filter(|p| p.is_absolute()),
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
            up_arrow: field("up_arrow")
                .and_then(|v| serde_json::from_value(v).ok())
                .unwrap_or(d.up_arrow),
            reminder_time: field("reminder_time")
                .and_then(|v| serde_json::from_value(v).ok())
                .unwrap_or(d.reminder_time),
            font: field("font")
                .and_then(|v| serde_json::from_value(v).ok())
                .unwrap_or(d.font),
            emoticons: field("emoticons")
                .and_then(|v| v.as_bool())
                .unwrap_or(d.emoticons),
            show_media: field("show_media")
                .and_then(|v| v.as_bool())
                .unwrap_or(d.show_media),
            link_previews: field("link_previews")
                .and_then(|v| v.as_bool())
                .unwrap_or(d.link_previews),
            file_previews: field("file_previews")
                .and_then(|v| v.as_bool())
                .unwrap_or(d.file_previews),
            play_animations: field("animations")
                .and_then(|v| v.as_bool())
                .or_else(|| field("play_animations")?.as_bool().filter(|play| !play)),
            underline_links: field("underline_links")
                .and_then(|v| v.as_bool())
                .unwrap_or(d.underline_links),
            reduce_motion: field("reduce_motion")
                .and_then(|v| v.as_bool())
                .unwrap_or(d.reduce_motion),
            announce_messages: field("announce_messages")
                .and_then(|v| v.as_bool())
                .unwrap_or(d.announce_messages),
            send_sound: field("send_sound")
                .and_then(|v| v.as_bool())
                .unwrap_or(d.send_sound),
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
            show_typing: field("show_typing")
                .and_then(|v| v.as_bool())
                .unwrap_or(d.show_typing),
            color_swatches: field("color_swatches")
                .and_then(|v| v.as_bool())
                .unwrap_or(d.color_swatches),
            emoji_as_text: field("emoji_as_text")
                .and_then(|v| v.as_bool())
                .unwrap_or(d.emoji_as_text),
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
            spell_check: field("spell_check")
                .and_then(|v| v.as_bool())
                .unwrap_or(d.spell_check),
            spell_languages: entries(field("spell_languages")),
            clip_speed: field("clip_speed")
                .and_then(|v| serde_json::from_value(v).ok())
                .unwrap_or(d.clip_speed),
            alt_reminder: field("alt_reminder")
                .and_then(|v| v.as_bool())
                .unwrap_or(d.alt_reminder),
            rail_icons_only: field("rail_icons_only")
                .and_then(|v| v.as_bool())
                .unwrap_or(d.rail_icons_only),
            hidden_top: entries(field("hidden_top")),
            notifications: NotifyChoices::read(file.get("notifications")),
        };
        s.rail_hidden = remembered(&[], &s.rail_hidden, Newcomer::Last);
        s.rail_hidden.retain(|t| *t != RailTab::Home);
        s.hidden_top = remembered(&[], &s.hidden_top, Newcomer::Last);
        s.workspace_order.retain(|t| !t.is_empty());
        s.workspace_order = remembered(&[], &s.workspace_order, Newcomer::Last);
        s.zoom_percent = s
            .zoom_percent
            .clamp(ZOOM_STEPS[0], ZOOM_STEPS[ZOOM_STEPS.len() - 1]);
        s
    }

    /// The channels `team` leaves out of search results.
    pub fn search_excluded(&self, team: &str) -> &[String] {
        self.search_excluded.get(team).map_or(&[], Vec::as_slice)
    }

    /// Leaves `channel` out of `team`'s search results, or takes it back.
    pub fn set_search_excluded(&mut self, team: &str, channel: &str, out: bool) {
        if team.is_empty() {
            return;
        }
        let list = self.search_excluded.entry(team.to_owned()).or_default();
        list.retain(|c| c != channel);
        if out {
            list.push(channel.to_owned());
        }
        self.search_excluded.retain(|_, l| !l.is_empty());
    }

    /// Hides `slot` from the sidebar's top group, or puts it back.
    pub fn set_top_hidden(&mut self, slot: TopSlot, hidden: bool) {
        self.hidden_top.retain(|s| *s != slot);
        if hidden {
            self.hidden_top.push(slot);
        }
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
            notifications: self.notifications.clone(),
            hidden_top: self.hidden_top.clone(),
            hide_typing: !self.show_typing,
        }
    }

    /// What a workspace starts with.
    pub fn prefs(&self) -> Prefs {
        Prefs {
            display: self.display(),
            choices: self.choices(),
            no_window: false,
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
            play_animations: self.play_animations,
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

/// The lists by team id, without the entries that do not read.
fn by_team(v: Option<serde_json::Value>) -> BTreeMap<String, Vec<String>> {
    let teams = match v {
        Some(serde_json::Value::Object(teams)) => teams,
        _ => Default::default(),
    };
    teams
        .into_iter()
        .map(|(team, list)| (team, entries(Some(list))))
        .filter(|(_, list): &(String, Vec<String>)| !list.is_empty())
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
mod tests;
