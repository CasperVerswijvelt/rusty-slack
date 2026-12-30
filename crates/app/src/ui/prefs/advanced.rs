//! Preferences > Advanced: what Enter does while writing, the tray (menu bar) icon, starting at
//! login and where downloads go.

use super::{
    FONT, Prefs, Section,
    notifications::{note, section},
    page,
    rows::{radio_group, radio_row, switch_row},
};
use crate::ui::{State, modal, theme::*};
use rune::{El, FileDialogOptions, TextStyle, Tx, row, text};
use slack_core::shortcuts::{self, Action, BoxAction, Platform};
use slack_core::{EnterKey, Settings, folder_name_ok, tray_setting_label};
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

/// The pane came on screen: looks at the chosen folder, off the UI thread.
pub(super) fn shown(s: &mut State) {
    if let Some(p) = &mut s.prefs {
        p.download_refused = false;
    }
    s.downloads.check(s.wake());
    s.show_login();
}

impl State {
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
    page(22.0).child(keys).child(other).child(location)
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
