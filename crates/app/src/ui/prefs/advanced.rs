//! Preferences > Advanced: what Enter does while writing, the channels left out of search
//! results, the tray (menu bar) icon, starting at login and where downloads go.

use super::{
    FONT, Prefs, Section,
    notifications::{body_text, note, section},
    page,
    picked::{self, Adder},
    rows::{radio_group, radio_row, switch_row},
};
use crate::ui::{State, modal, theme::*};
use rune::{El, FileDialogOptions, TextStyle, Tx, row, text};
use slack_core::shortcuts::{self, Action, BoxAction, Platform};
use slack_core::{
    Command, EnterKey, LeftOutChannel, LeftOutCommand, Settings, folder_name_ok, left_out_channels,
    left_out_matches, left_out_said, tray_setting_label,
};
use std::path::PathBuf;
use std::sync::LazyLock;

/// The newline choice, naming the send chord as this platform does.
static NEW_LINE_LABEL: LazyLock<String> = LazyLock::new(|| {
    let send = shortcuts::label(Platform::here(), Action::Box(BoxAction::Send));
    format!("Start a new line (use {send} to send)")
});

pub(super) const SECTION: Section = Section {
    label: "Advanced",
    nav: "prefs-nav-advanced",
    body: "prefs-advanced",
    pane,
};

/// The channels left out of search results, for the workspace in view.
pub(super) const LEFT_OUT: Adder = Adder {
    name: "left-out",
    label: "Leave a channel out of search results",
    placeholder: "Search for a channel",
    matches_label: "Channels",
    get: |p| &p.left_out,
    get_mut: |p| &mut p.left_out,
    offered: |s| s.left_out_offered().into_iter().map(|c| c.id).collect(),
    answered: |_| true,
    add: |s, channel, tx| s.set_left_out(channel, true, tx),
    typed: |_| {},
};

/// The pane came on screen: looks at the chosen folder, off the UI thread.
pub(super) fn shown(s: &mut State) {
    if let Some(p) = &mut s.prefs {
        p.download_refused = false;
    }
    s.downloads.check(s.wake());
    s.show_login();
}

impl State {
    fn left_out_ids(&self) -> &[String] {
        self.settings.search_excluded(&self.view.team_id)
    }

    fn left_out_offered(&self) -> Vec<LeftOutChannel> {
        let channels = &self.view.open.autocomplete.channels;
        let typed = self.prefs.as_ref().map_or("", |p| p.left_out.text());
        left_out_matches(channels, self.left_out_ids(), typed)
    }

    /// Saves, tells the core of the workspace in view, and says it.
    fn set_left_out(&mut self, channel: String, out: bool, tx: &mut Tx) {
        let team = self.view.team_id.clone();
        let ids = std::slice::from_ref(&channel);
        let named = left_out_channels(&self.view.open.autocomplete.channels, ids);
        self.change_settings(|s| s.set_search_excluded(&team, &channel, out));
        let left = self.settings.search_excluded(&team).to_vec();
        self.command(Command::LeftOut(LeftOutCommand::Channels(left)));
        if let Some(c) = named.first() {
            self.say_words(left_out_said(&c.label, out), tx);
        }
    }

    fn remove_left_out(&mut self, channel: String, tx: &mut Tx) {
        let ids = self.left_out_ids().iter().map(String::as_str);
        picked::focus_after_remove(&LEFT_OUT, ids, &channel, tx);
        self.set_left_out(channel, false, tx);
    }

    /// "Change…": the folder dialog. Cancelling changes nothing.
    fn choose_download_folder(&mut self, tx: &mut Tx) {
        let options = FileDialogOptions {
            title: "Choose where downloads are saved".into(),
            ..FileDialogOptions::default()
        };
        tx.open_folder(options, |s: &mut State, res, _: &mut Tx| match res {
            Ok(Some(path)) => s.picked_download_folder(path),
            Ok(None) => {}
            Err(_) => s.file_dialog_failed(),
        });
    }

    fn picked_download_folder(&mut self, path: PathBuf) {
        let ok = folder_name_ok(&path);
        if let Some(p) = &mut self.prefs {
            p.download_refused = !ok;
        }
        if ok {
            self.set_download_folder(Some(path));
        }
    }

    /// Saves the choice (`None`: the default), applies it to every workspace and checks it.
    fn set_download_folder(&mut self, chosen: Option<PathBuf>) {
        self.change_settings(|s: &mut Settings| s.download_dir = chosen.clone());
        self.downloads.set_chosen(chosen);
        for w in &self.workspaces {
            w.core.downloads_folder_changed();
        }
        self.downloads.check(self.wake());
    }
}

fn pane(s: &State, p: &Prefs, t: &Theme, _: bool) -> El {
    let on = s.settings.tray_icon;
    let enter = |key, label, mode: EnterKey| {
        let pick = move |s: &mut State| s.change_settings(|set| set.enter = mode);
        radio_row(key, label, s.settings.enter == mode, pick, t)
    };
    let keys = section("When writing a message, press Enter to…", t).child(radio_group(
        "When writing a message, press Enter to",
        [
            enter("prefs-enter-send", "Send the message", EnterKey::Sends),
            enter(
                "prefs-enter-newline",
                NEW_LINE_LABEL.as_str(),
                EnterKey::NewLine,
            ),
        ],
    ));
    let other = section("Other options", t)
        .child(switch_row(
            "prefs-tray-icon",
            tray_setting_label(cfg!(target_os = "macos")),
            on,
            Some(move |s: &mut State| s.set_tray_icon(!on)),
            None,
            t,
        ))
        .children(login(s, t));
    let location = section("Download location", t).children(downloads(s, p, t));
    let search = search_options(s, p, t);
    page(22.0)
        .child(keys)
        .child(search)
        .child(other)
        .child(location)
}

fn search_options(s: &State, p: &Prefs, t: &Theme) -> El {
    let words = |words: &str| body_text(words, t).wrap().min_w(0.0);
    let workspace = (s.workspace_count() > 1)
        .then(|| note(&format!("For {}.", s.view.workspace_name), t).key("left-out-workspace"));
    let found = s.left_out_offered().into_iter().map(|c| {
        let content = vec![picked::name(&c.label, t)];
        (c.id, c.label, content)
    });
    let no_match = |typed: &str| format!("No channel to leave out matches \"{typed}\".");
    let left = left_out_channels(&s.view.open.autocomplete.channels, s.left_out_ids());
    let rows = left.into_iter().map(|c| {
        let id = c.id.clone();
        let remove = move |s: &mut State, tx: &mut Tx| s.remove_left_out(id.clone(), tx);
        let remove = picked::remove_button(&LEFT_OUT, &c.id, &c.label, remove, t);
        picked::line(
            &LEFT_OUT,
            &c.id,
            vec![picked::name(&c.label, t)],
            Some(remove),
        )
    });
    section("Search options", t)
        .child(words("Leave these channels out of search results"))
        .children(workspace)
        .child(picked::field(&LEFT_OUT, p, t))
        .child(picked::matches(
            &LEFT_OUT,
            s,
            p,
            found.collect(),
            no_match,
            t,
        ))
        .children(picked::list(
            LEFT_OUT.name,
            rows.collect(),
            "No channels left out",
            t,
        ))
}

/// The "Start at login" switch, and the way to allow it where the system asks.
fn login(s: &State, t: &Theme) -> Vec<El> {
    let login = s.login_row();
    let on = login.on;
    let switch = switch_row(
        "prefs-login",
        "Start at login",
        on,
        login
            .enabled
            .then_some(move |s: &mut State| s.set_start_at_login(!on)),
        login.note.as_deref(),
        t,
    );
    let allow = login.open_settings.then(|| {
        row().w_full().px(8.0).child(modal::button(
            "prefs-login-settings",
            "Open Login Items",
            modal::Kind::Outline,
            modal::SMALL,
            t,
            |s: &mut State, _: &mut Tx| s.open_login_settings(),
        ))
    });
    std::iter::once(switch).chain(allow).collect()
}

/// The folder and its buttons, then what is wrong with it.
fn downloads(s: &State, p: &Prefs, t: &Theme) -> Vec<El> {
    let folder = s.downloads.row(p.download_refused);
    let path = text(folder.path)
        .key("prefs-download-folder")
        .font(TextStyle::new(FONT, 400.0))
        .color(t.text_strong)
        .truncate();
    let button = |key, label, action: fn(&mut State, &mut Tx)| {
        modal::button(key, label, modal::Kind::Outline, modal::SMALL, t, action)
    };
    let line = row()
        .w_full()
        .gap(8.0)
        .center_y()
        .child(row().grow(1.0).min_w(0.0).child(path))
        .child(button("prefs-download-change", "Change…", |s, tx| {
            s.choose_download_folder(tx)
        }))
        .children(folder.can_reset.then(|| {
            button("prefs-download-reset", "Use Downloads", |s, _| {
                s.set_download_folder(None)
            })
        }));
    let said = folder
        .note
        .map(|words| note(&words, t).key("prefs-download-note").min_w(0.0));
    std::iter::once(line).chain(said).collect()
}
