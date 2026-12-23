//! The dialog's surface: a header that stays, a body that scrolls and a footer that stays.

use super::fields::{error_line, row_view};
use super::{State, can_submit, content_id};
use crate::ui::{
    avatar, bounds, clickable::clickable, empty, icons, keys::primary, modal, motion::Motion,
    switcher::fade_through, theme::*,
};
use rune::{El, Key, KeyEvent, TextStyle, Tx, col, icon, row, spacer, text};
use slack_core::dialogs::view_data::{DialogView, Phase};
use slack_core::initial;

/// The dialog and its scrim, while one is open. A press beside it does nothing, so what was
/// typed is not lost.
pub(in crate::ui) fn view(s: &State, t: &Theme) -> Option<El> {
    let d = s.view.dialog.as_deref()?;
    let key = d.key;
    let surface = col()
        .key("app-dialog")
        .role("dialog")
        .label(d.title.clone())
        .w(MODAL_W)
        .radius(MODAL_RADIUS)
        .fill(t.pane_bg)
        // Its height eases; what is on its way out stays inside.
        .frame_motion(Motion::size(Motion::MEDIUM))
        .clip_rounded(MODAL_RADIUS)
        .border(z(0.8), t.popup_ring)
        .shadow(18.0, 48.0, t.modal_shadow)
        // Cmd+Return submits from any field, before the field sees the Return.
        .on_key_preview(|s: &mut State, ev: &KeyEvent, _: &mut Tx| {
            let submits = ev.key == Key::Enter && primary(ev.mods) && !ev.mods.shift;
            if submits {
                s.dialog_submit();
            }
            submits
        })
        // What is there when it opens comes in with the panel.
        .child(
            col()
                .key("app-dialog-parts")
                .w_full()
                .shrink()
                .min_h(0.0)
                .mount_whole()
                .child(part(head_id(d), header(s, d, t)))
                .child(body(s, d, t).shrink().min_h(0.0))
                .children(failure(d, t))
                .child(part(foot_id(d), footer(d, t))),
        );
    Some(modal::layer(
        "app-dialog-scrim",
        None,
        false,
        t,
        surface,
        move |s: &mut State| s.dialog_close(key, false),
    ))
}

/// The header or the footer: it swaps when what it says changes, and follows the panel's height.
fn part(id: String, content: El) -> El {
    fade_through(id, content)
        .w_full()
        .frame_motion(Motion::size(Motion::MEDIUM))
}

fn head_id(d: &DialogView) -> String {
    format!("app-dialog-head-{}-{}", d.key, d.title)
}

fn foot_id(d: &DialogView) -> String {
    let submit = d.submit.as_deref().unwrap_or_default();
    format!("app-dialog-foot-{}-{submit}-{}", d.key, d.close)
}

/// A square glyph button of the header. The fields keep the focus a modal gives.
fn glyph_button(
    key: &str,
    label: &'static str,
    glyph: &'static rune::Icon,
    t: &Theme,
    action: impl Fn(&mut State) + 'static,
) -> El {
    clickable(
        row()
            .key(key.to_string())
            .role("button")
            .label(label)
            .help(label)
            .size(THREAD_CLOSE_BUTTON, THREAD_CLOSE_BUTTON)
            .radius(TOOLBAR_BUTTON_RADIUS)
            .center()
            .child(icon(glyph, THREAD_CLOSE_GLYPH).color(t.toolbar_glyph)),
        t.hover_pane,
        Some(action),
    )
    .focusable(false)
}

fn header(s: &State, d: &DialogView, t: &Theme) -> El {
    let key = d.key;
    let mut head = row()
        .w_full()
        .center_y()
        .gap(MODAL_BUTTON_GAP)
        .px(MODAL_PAD_X)
        .pt(MODAL_TITLE_TOP)
        .pb(z(12.0));
    if d.depth > 1 {
        head = head.child(glyph_button(
            "app-dialog-back",
            "Back",
            &icons::ARROW_LEFT,
            t,
            move |s| s.dialog_close(key, false),
        ));
    }
    if let Some(app) = &d.app {
        head = head.child(avatar::tile(
            s,
            app.icon.as_ref(),
            initial(&app.name),
            MODAL_BUTTON_H,
            MODAL_RADIUS,
            MODAL_BODY_FONT,
            (t.badge_text, t.badge_bg),
        ));
    }
    head.child(
        text(d.title.clone())
            .font(TextStyle::new(MODAL_TITLE_FONT, 900.0))
            .color(t.text_strong)
            .truncate()
            .min_w(0.0)
            .shrink(),
    )
    .child(spacer())
    .child(glyph_button(
        "app-dialog-x",
        "Close",
        &icons::CLOSE,
        t,
        move |s| s.dialog_close(key, true),
    ))
}

fn body(s: &State, d: &DialogView, t: &Theme) -> El {
    let mut list = col()
        .w_full()
        .gap(z(12.0))
        .px(MODAL_PAD_X)
        // Room for the focus ring of the first and last field.
        .py(z(2.0))
        // A swap fades what holds it, not each thing in it.
        .mount_whole();
    if let Some(e) = &d.error {
        let error = error_line("app-dialog-error", e, t);
        list = list.child(fade_through("app-dialog-error", error).w_full());
    }
    if d.phase == Phase::Loading && d.rows.is_empty() {
        list = list.child(col().w_full().py(z(48.0)).items_center().child(empty::line(
            "Loading\u{2026}",
            TextStyle::new(BODY_FONT, 400.0),
            t.text_tertiary,
        )));
    }
    let rows = d.rows.iter().enumerate();
    list = list.children(rows.map(|(i, r)| row_view(s, d, r, i, t)));
    // Met mid submit, the body takes the modal's opening focus, not a waiting box.
    if d.phase == Phase::Submitting {
        list = list.focusable(true).autofocus().no_focus_ring();
    }
    // One scroll position per dialog of a stack, kept across its updates.
    let scroll = col()
        .key(format!("app-dialog-body-{}", d.key))
        .w_full()
        .mount_whole()
        .child(fade_through(content_id(d), col().w_full().child(list)).w_full());
    fade_through(
        format!("app-dialog-scroll-{}", d.key),
        col()
            .w_full()
            .shrink()
            .min_h(0.0)
            .child(bounds::scrolling(scroll)),
    )
    .w_full()
}

/// Why the last submit or load failed, above the buttons so it is seen wherever the body is.
fn failure(d: &DialogView, t: &Theme) -> Option<El> {
    let Phase::Failed(why) = &d.phase else {
        return None;
    };
    let line = error_line("app-dialog-failed", why, t);
    let line = col().w_full().px(MODAL_PAD_X).pt(z(9.6)).child(line);
    Some(part("app-dialog-failed-line".into(), line))
}

fn footer(d: &DialogView, t: &Theme) -> El {
    let key = d.key;
    let cancel = modal::button(
        "app-dialog-cancel",
        &d.close,
        modal::Kind::Outline,
        modal::MEDIUM,
        t,
        move |s: &mut State, _: &mut Tx| s.dialog_close(key, false),
    );
    let submit = d.submit.as_ref().map(|label| {
        let action = can_submit(d).then_some(|s: &mut State, _: &mut Tx| s.dialog_submit());
        modal::button_opt(
            "app-dialog-submit",
            label,
            modal::Kind::Primary,
            modal::MEDIUM,
            t,
            action,
        )
    });
    row()
        .w_full()
        .gap(MODAL_BUTTON_GAP)
        .px(MODAL_PAD_X)
        .pt(z(12.0))
        .pb(MODAL_FOOTER_PAD_Y)
        .child(spacer())
        .child(cancel)
        .children(submit)
}
