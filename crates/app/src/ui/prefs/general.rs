//! Preferences > General: the tray (menu bar) icon and where downloads go.

use super::{FONT, Prefs, Section, heading, notifications::note, page, rows::switch_row};
use crate::ui::{State, modal, theme::*};
use rune::{El, FileDialogOptions, TextStyle, Tx, el, row, text};
use slack_core::{Settings, folder_name_ok, tray_setting_label};
use std::path::PathBuf;

pub(super) const SECTION: Section = Section {
    label: "General",
    nav: "prefs-nav-general",
    body: "prefs-general",
    pane,
};

/// The pane came on screen: looks at the chosen folder, off the UI thread.
pub(super) fn shown(s: &mut State) {
    if let Some(p) = &mut s.prefs {
        p.download_refused = false;
    }
    s.downloads.check(s.wake());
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
        self.downloads.check(self.wake());
    }
}

fn pane(s: &State, p: &Prefs, t: &Theme, _: bool) -> El {
    let on = s.settings.tray_icon;
    page(12.0)
        .child(heading(t, "General"))
        .child(switch_row(
            "prefs-tray-icon",
            tray_setting_label(cfg!(target_os = "macos")),
            on,
            move |s: &mut State| s.set_tray_icon(!on),
            t,
        ))
        .child(el().h(8.0))
        .child(heading(t, "Downloads"))
        .children(downloads(s, p, t))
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
