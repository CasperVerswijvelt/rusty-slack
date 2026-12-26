//! The "Add emoji" dialog, opened from the emoji picker's footer: a picture or an alias, a name,
//! Cancel and Save. It lies over whatever the picker was opened from, and closing it brings that
//! picker back. What may be saved and why not is `slack_core` (`EmojiAddView`). It shows at once
//! and fades out over `Motion::SHORT`, like every modal; the two choices fade through.

use super::edit_flow::Return;
use super::emoji_picker::{self, Picker, Target};
use super::motion::Motion;
use super::switcher::{fade_through, fade_through_slot};
use super::{State, form_modal, icons, modal, tabs, theme::*};
use rune::{
    El, FileDialogOptions, Key, KeyEvent, LiveRegion, Mods, ScrollSpec, TextEdit, TextStyle, Tx,
    col, edit_access_opt, row, spacer, text, text_input,
};
use slack_core::{
    AddPhase, AddSource, Command, EmojiAddCommand, EmojiRef, PickedFile, ViewState, check_name,
    typed_name,
};

/// Key of the name field: focused on open.
const NAME_KEY: &str = "emoji-add-name";
/// The alias choice's button, which the picker hangs from.
const CHOOSE_KEY: &str = "emoji-add-choose";

/// The preview: the emoji as a message shows it, and larger.
const PREVIEW_EMOJI: f32 = 22.0;
const PREVIEW_LARGE: f32 = 64.0;
const PREVIEW_H: f32 = 96.0;
const PREVIEW_GAP: f32 = 24.0;
const CHOICE_H: f32 = 36.0;

const HELP: &str = "Square images under 128 KB with transparent backgrounds work best.";

/// Where the picker was open when "Add emoji" was pressed.
struct Origin {
    target: Target,
    anchor: String,
    back: Option<Return>,
    conversation: Option<String>,
}

/// The open dialog.
pub(super) struct EmojiAddUi {
    name: TextEdit,
    /// "Add alias" is chosen, else "Upload image".
    alias: bool,
    /// The emoji the alias names.
    target: Option<EmojiRef>,
    /// Nothing changed since the last Save, so its refusal still stands.
    sent: bool,
    from: Origin,
}

impl State {
    /// The picker's "Add emoji": the dialog takes the picker's place.
    pub(super) fn open_emoji_add(&mut self, tx: &mut Tx) {
        let Some(p) = self.picker.take() else { return };
        self.command(Command::EmojiAdd(EmojiAddCommand::Open));
        let from = Origin {
            target: p.target,
            anchor: p.anchor,
            back: p.back,
            conversation: self.view.selected.clone(),
        };
        self.emoji_add = Some(EmojiAddUi {
            name: TextEdit::default(),
            alias: false,
            target: None,
            sent: false,
            from,
        });
        tx.focus(NAME_KEY, true);
    }

    /// Closes the dialog, and the picker comes back where it was, while that still stands.
    pub(super) fn close_emoji_add(&mut self) {
        let Some(ui) = self.emoji_add.take() else {
            return;
        };
        self.command(Command::EmojiAdd(EmojiAddCommand::Close));
        self.picker = None;
        let from = ui.from;
        let here = self.view.selected == from.conversation;
        let stands = match &from.target {
            Target::Message { pane, ts } => here && self.message_in(*pane, ts).is_some(),
            Target::Composer(pane) => here && super::pane_info(&self.view, *pane).is_some(),
            Target::Field(..) => here,
            Target::Status => self.status_modal.is_some(),
            Target::Form => self.form.is_some(),
            Target::QuickSlot(_) => self.prefs.is_some(),
            Target::EmojiAlias => false,
        };
        if stands {
            let mut picker = Picker::new(from.target, from.anchor, &self.view);
            picker.back = from.back;
            picker.focus_on_mount = true;
            self.picker = Some(picker);
        }
    }

    /// Its workspace is left: the dialog goes and nothing comes back.
    pub(super) fn drop_emoji_add(&mut self) {
        if self.emoji_add.take().is_some() {
            self.picker = None;
            self.command(Command::EmojiAdd(EmojiAddCommand::Close));
        }
    }

    /// The picker chose `e` as what the alias names.
    pub(super) fn set_emoji_alias(&mut self, e: EmojiRef) {
        if let Some(ui) = &mut self.emoji_add {
            ui.target = Some(e);
            ui.sent = false;
            // The name is what comes next.
            ui.name.focused = true;
        }
    }

    /// An add is on its way: nothing can be changed, so its refusal stays in sight.
    fn emoji_add_busy(&self) -> bool {
        self.view.emoji_add.phase == AddPhase::Busy
    }

    /// Says to a screen reader that the chosen picture was taken.
    pub(super) fn announce_emoji_picture(&self, before: &ViewState, tx: &mut Tx) {
        let taken = &self.view.emoji_add.picture;
        if self.emoji_add.is_some() && taken.is_some() && *taken != before.emoji_add.picture {
            tx.announce("Picture added".to_string(), LiveRegion::Polite);
        }
    }

    fn choose_emoji_kind(&mut self, alias: bool) {
        if !self.emoji_add_busy()
            && let Some(ui) = &mut self.emoji_add
        {
            ui.alias = alias;
            ui.sent = false;
        }
    }

    fn emoji_name_changed(&mut self) {
        let Some(ui) = &mut self.emoji_add else {
            return;
        };
        ui.sent = false;
        let shown = typed_name(&ui.name.text);
        if shown != ui.name.text {
            let (_, caret) = ui.name.range();
            let caret = typed_name(&ui.name.text[..caret]).len();
            ui.name.replace_text(shown);
            ui.name.set_caret(caret);
        }
    }

    /// The system's file dialog, limited to the pictures an emoji can be.
    fn choose_emoji_file(&mut self, tx: &mut Tx) {
        let options = FileDialogOptions {
            title: "Upload image".into(),
            ..FileDialogOptions::default()
        }
        .filter("Images", &["png", "jpg", "jpeg", "gif"]);
        tx.open_file(options, |s: &mut State, result, tx: &mut Tx| match result {
            Ok(Some(path)) => {
                if !s.emoji_add_busy()
                    && let Some(ui) = &mut s.emoji_add
                {
                    ui.sent = false;
                    let file = PickedFile(path);
                    s.command(Command::EmojiAdd(EmojiAddCommand::Choose(file)));
                    // The name is what comes next.
                    tx.focus(NAME_KEY, true);
                }
            }
            Ok(None) => {}
            Err(_) => s.file_dialog_failed(),
        });
    }

    /// Enter or Save.
    fn save_emoji(&mut self) {
        let Some(ui) = &self.emoji_add else { return };
        let name = ui.name.text.clone();
        let Some(what) = (self.view.emoji_add).to_add(&name, ui.source(), &self.view.custom_emoji)
        else {
            return;
        };
        self.command(Command::EmojiAdd(EmojiAddCommand::Add { name, what }));
        if let Some(ui) = &mut self.emoji_add {
            ui.sent = true;
        }
    }
}

impl EmojiAddUi {
    fn source(&self) -> AddSource<'_> {
        match self.alias {
            true => AddSource::Alias(self.target.as_ref().map(|e| e.name.as_str())),
            false => AddSource::Picture,
        }
    }
}

fn label(words: &str, t: &Theme) -> El {
    text(words.to_string())
        .font(TextStyle::new(MODAL_BODY_FONT, 700.0))
        .color(t.text_strong)
}

/// The two choices.
fn choices(alias: bool, busy: bool, t: &Theme) -> El {
    let choice = |key: &str, name: &'static str, on: bool, to: bool| {
        let ink = if on { t.text_strong } else { t.text_secondary };
        let words = row().grow(1.0).center().child(
            text(name)
                .font(TextStyle::new(MODAL_BODY_FONT, 700.0))
                .color(ink),
        );
        let act = (!busy).then_some(move |s: &mut State| s.choose_emoji_kind(to));
        tabs::tab_opt(key.to_string(), name, on, CHOICE_H, words, act, t).px(z(8.0))
    };
    row()
        .key("emoji-add-choices")
        .role("tablist")
        .w_full()
        .h(CHOICE_H)
        .border_sides([0.0, 0.0, z(0.8), 0.0], t.divider)
        .child(choice("emoji-add-image", "Upload image", !alias, false))
        .child(choice("emoji-add-alias", "Add alias", alias, true))
}

/// The chosen picture on a light and on a dark ground, whatever the app's appearance.
fn previews(s: &State, t: &Theme) -> El {
    let chosen = s.view.emoji_add.picture.as_ref();
    let tile = |key: &str, name: &'static str, dark: bool| {
        let ground = Theme::new(dark);
        let mut tile = row()
            .key(key.to_string())
            .role("group")
            .label(match chosen {
                Some(_) => format!("{name}, picture added"),
                None => name.to_string(),
            })
            .grow(1.0)
            .h(PREVIEW_H)
            .gap(PREVIEW_GAP)
            .radius(MODAL_BUTTON_RADIUS)
            .fill(ground.pane_bg)
            .border(z(0.8), t.composer_border)
            .center();
        if let Some(chosen) = chosen {
            let emoji = EmojiRef {
                name: "preview".into(),
                unicode: None,
                custom: Some(chosen.preview.clone()),
            };
            for (size, scope) in [(PREVIEW_EMOJI, "small"), (PREVIEW_LARGE, "large")] {
                let scope = format!("{key}-{scope}");
                tile = tile.child(emoji_picker::glyph(s, &emoji, size, &scope, &ground));
            }
        }
        tile
    };
    row()
        .w_full()
        .gap(MODAL_BUTTON_GAP)
        .child(tile("emoji-add-light", "Preview on light", false))
        .child(tile("emoji-add-dark", "Preview on dark", true))
}

fn picture_part(s: &State, t: &Theme) -> El {
    let view = &s.view.emoji_add;
    let problem = view.picture_problem.map(|p| {
        let line = form_modal::error_line("emoji-add-picture-problem", p.text(), t);
        (format!("emoji-add-picture-{p:?}"), line)
    });
    let choose = (view.phase != AddPhase::Busy)
        .then_some(|s: &mut State, tx: &mut Tx| s.choose_emoji_file(tx));
    col()
        .w_full()
        .gap(z(8.0))
        .child(previews(s, t))
        .child(
            text(HELP)
                .key("emoji-add-help")
                .font(TextStyle::new(SECONDARY_FONT + z(1.0), 400.0))
                .color(t.text_secondary)
                .wrap()
                .w_full(),
        )
        .child(row().w_full().child(modal::button_opt(
            "emoji-add-file",
            "Choose file",
            modal::Kind::Outline,
            modal::MEDIUM,
            t,
            choose,
        )))
        .child(fade_through_slot(problem).w_full())
}

fn alias_part(s: &State, ui: &EmojiAddUi, t: &Theme) -> El {
    let open = (!s.emoji_add_busy()).then_some(|s: &mut State, tx: &mut Tx| {
        s.open_picker(Target::EmojiAlias, CHOOSE_KEY.into(), tx)
    });
    let choose = modal::button_opt(
        CHOOSE_KEY,
        "Choose emoji",
        modal::Kind::Outline,
        modal::MEDIUM,
        t,
        open,
    );
    let chosen = ui.target.as_ref().map(|e| {
        row()
            .key("emoji-add-chosen")
            .gap(z(8.0))
            .center_y()
            .min_w(0.0)
            .shrink()
            .child(emoji_picker::glyph(s, e, PREVIEW_EMOJI, "alias", t))
            .child(
                text(format!(":{}:", e.name))
                    .font(TextStyle::new(MODAL_BODY_FONT, 400.0))
                    .color(t.text_body)
                    .truncate()
                    .min_w(0.0)
                    .shrink(),
            )
    });
    col().w_full().gap(z(8.0)).child(label("Emoji", t)).child(
        row()
            .w_full()
            .gap(z(12.0))
            .center_y()
            .child(choose)
            .children(chosen),
    )
}

/// "Give it a name": the field between drawn colons, and what is wrong with it.
fn name_part(s: &State, ui: &EmojiAddUi, t: &Theme) -> El {
    let view = &s.view.emoji_add;
    let typed = check_name(&ui.name.text, &s.view.custom_emoji)
        .err()
        .and_then(|p| p.shown());
    let refused = match &view.phase {
        AddPhase::Refused(why) if ui.sent => Some(why.as_str()),
        _ => None,
    };
    // While it is sent the name is this dialog's own, not a taken one.
    let problem = refused.or_else(|| typed.filter(|_| !ui.sent));
    let colon = || {
        text(":")
            .font(TextStyle::new(MODAL_BODY_FONT + z(1.0), 400.0))
            .color(t.text_tertiary)
    };
    let field = text_input(&ui.name, TextStyle::new(MODAL_BODY_FONT + z(1.0), 400.0))
        .key(NAME_KEY)
        .on_mount(|_: &mut State, tx: &mut Tx| tx.focus(NAME_KEY, true))
        .grow(1.0)
        .color(t.text_body)
        .no_focus_ring()
        .label("Give it a name")
        .on_edit_opt(edit_access_opt(|s: &mut State| {
            let busy = s.emoji_add_busy();
            s.emoji_add
                .as_mut()
                .filter(|_| !busy)
                .map(|ui| &mut ui.name)
        }))
        .on_input_change(|s: &mut State, _: &mut Tx| s.emoji_name_changed())
        .on_key_preview(|s: &mut State, ev: &KeyEvent, _: &mut Tx| {
            if ev.key == Key::Escape && ev.mods == Mods::NONE {
                s.close_emoji_add();
                return true;
            }
            false
        })
        .on_submit(|s: &mut State, _: &mut Tx| s.save_emoji());
    let line = problem.map(|words| {
        let line = form_modal::error_line("emoji-add-name-problem", words, t);
        (format!("emoji-add-problem-{words}"), line)
    });
    col()
        .w_full()
        .gap(z(6.0))
        .child(label("Give it a name", t))
        .child(
            form_modal::field_frame(problem.is_some(), t)
                .child(colon())
                .child(field)
                .child(colon()),
        )
        .child(fade_through_slot(line).w_full())
}

/// The dialog and its scrim, while open.
pub(super) fn view(s: &State, t: &Theme) -> Option<El> {
    let ui = s.emoji_add.as_ref()?;
    let title = row()
        .w_full()
        .center_y()
        .child(
            text("Add emoji")
                .role("heading")
                .font(TextStyle::new(MODAL_TITLE_FONT, 900.0))
                .color(t.text_strong),
        )
        .child(spacer())
        .child(modal::glyph_button(
            "emoji-add-close",
            "Cancel",
            &icons::CLOSE_16,
            t,
            |s| s.close_emoji_add(),
        ));
    let part = match ui.alias {
        true => fade_through("emoji-add-alias-part", alias_part(s, ui, t)),
        false => fade_through("emoji-add-image-part", picture_part(s, t)),
    };
    let body = col()
        .w_full()
        .gap(z(12.0))
        .child(choices(ui.alias, s.emoji_add_busy(), t))
        .child(part.w_full())
        .child(name_part(s, ui, t));
    let scroll = col()
        .w_full()
        .child(body)
        .scroll(ScrollSpec::default())
        .shrink()
        .min_h(0.0);
    let save = s
        .view
        .emoji_add
        .to_add(&ui.name.text, ui.source(), &s.view.custom_emoji)
        .map(|_| |s: &mut State, _: &mut Tx| s.save_emoji());
    let footer = row()
        .w_full()
        .gap(MODAL_BUTTON_GAP)
        .frame_motion(Motion::size(Motion::MEDIUM))
        .child(spacer())
        .child(modal::button(
            "emoji-add-cancel",
            "Cancel",
            modal::Kind::Outline,
            modal::MEDIUM,
            t,
            |s: &mut State, _: &mut Tx| s.close_emoji_add(),
        ))
        .child(modal::button_opt(
            "emoji-add-save",
            "Save",
            modal::Kind::Primary,
            modal::MEDIUM,
            t,
            save,
        ));
    Some(modal::scrim_gliding(
        modal::Frame {
            key: "emoji-add".into(),
            scrim_key: "emoji-add-scrim".into(),
            role: "dialog",
            label: "Add emoji".into(),
            w: MODAL_W,
            gap: z(12.0),
            shadow: true,
        },
        t,
        [title, scroll, footer],
        |s| s.close_emoji_add(),
    ))
}
