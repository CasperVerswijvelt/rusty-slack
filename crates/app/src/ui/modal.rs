//! The delete confirm modal (slack-ui.md "Delete confirm modal"), the sign-out confirm built the
//! same way, and the buttons they share with the inline edit field. A modal fades in over a scrim
//! (its panel also scales up a little) and out again over `Motion::SHORT`.

use super::{
    State, bounds,
    clickable::{clickable, waiting},
    icons,
    motion::Motion,
    switcher::{dialog_panel, dialog_scrim},
    theme::*,
};
use rune::{Color, El, ScrollSpec, TextStyle, Tx, col, row, spacer, text};

/// The room a scrolled body keeps for its fields' focus rings.
const RING: f32 = z(2.0);
/// How far a scrolled body's edges fade where more is scrolled out.
const EDGE_FADE: f32 = 24.0;

/// Key of the Delete button: focused on open, so Enter confirms.
pub(super) const DELETE_KEY: &str = "delete-confirm-delete";

pub(super) const TITLE: &str = "Delete message";
pub(super) const BODY: &str =
    "Are you sure you want to delete this message? This cannot be undone.";

#[derive(Clone, Copy)]
pub(super) enum Kind {
    /// Cancel: outlined.
    Outline,
    /// Save.
    Primary,
    /// Delete.
    Danger,
}

/// Height, minimum width, horizontal padding, label size and radius of a button.
#[derive(Clone, Copy)]
pub(super) struct Size {
    pub h: f32,
    pub min_w: f32,
    pub pad_x: f32,
    pub font: f32,
    pub radius: f32,
}

/// Cancel and Save under the inline edit field (`c-button--small`).
pub(super) const SMALL: Size = Size {
    h: EDIT_BUTTON_H,
    min_w: EDIT_BUTTON_MIN_W,
    pad_x: EDIT_BUTTON_PAD_X,
    font: EDIT_BUTTON_FONT,
    radius: EDIT_BUTTON_RADIUS,
};

/// The modal's footer buttons (`c-button--medium`).
pub(super) const MEDIUM: Size = Size {
    h: MODAL_BUTTON_H,
    min_w: MODAL_BUTTON_MIN_W,
    pad_x: MODAL_BUTTON_PAD_X,
    font: MODAL_BUTTON_FONT,
    radius: MODAL_BUTTON_RADIUS,
};

/// A labelled button that runs `action`.
pub(super) fn button(
    key: &str,
    label: &str,
    kind: Kind,
    size: Size,
    t: &Theme,
    action: impl Fn(&mut State, &mut Tx) + 'static,
) -> El {
    button_opt(key, label, kind, size, t, Some(action))
}

/// As [`button`]; with no action it renders disabled.
pub(super) fn button_opt(
    key: &str,
    label: &str,
    kind: Kind,
    size: Size,
    t: &Theme,
    action: Option<impl Fn(&mut State, &mut Tx) + 'static>,
) -> El {
    let enabled = action.is_some();
    let (fill, color, hover) = match kind {
        // A disabled primary is grey, not faded green.
        Kind::Primary if !enabled => (
            t.primary_disabled_bg,
            t.text_secondary,
            t.primary_disabled_bg,
        ),
        Kind::Outline => (t.pane_bg, t.text_strong, t.hover_pane),
        Kind::Primary => (t.primary_bg, Color::WHITE, t.hover_send),
        Kind::Danger => (t.danger_fill, Color::WHITE, t.hover_send),
    };
    let mut b = row()
        .key(key.to_string())
        .role("button")
        // Named here and its text not read: a row holding the button would take it for its own.
        .label(label.to_string())
        .h(size.h)
        .min_w(size.min_w)
        .px(size.pad_x)
        .radius(size.radius)
        .fill(fill)
        .center()
        .child(
            text(label.to_string())
                .font(TextStyle::new(size.font, 700.0))
                .color(color)
                .a11y_hidden(),
        );
    if matches!(kind, Kind::Outline) {
        b = b.border(z(0.8), t.composer_border);
    }
    if matches!(kind, Kind::Primary | Kind::Danger) {
        b = t.off_fill(b);
    }
    let b = clickable(b, hover, action);
    if enabled { b.press_on_return() } else { b }
}

/// The delete confirm and its scrim, while one is asked.
pub(super) fn delete_confirm(s: &State, t: &Theme) -> Option<El> {
    s.confirm_delete.as_ref()?;
    Some(dialog_cancel_tx(
        Dialog {
            prefix: "delete",
            title: TITLE.to_string(),
            body: body_text(BODY, t),
            ok_key: DELETE_KEY,
            ok_label: "Delete".into(),
            cancel_label: "Cancel".into(),
            ok_kind: Kind::Danger,
        },
        t,
        State::cancel_delete,
        |s: &mut State, _: &mut Tx| s.delete_confirmed(),
    ))
}

/// Key of the Delete button of the section confirm: focused on open, so Enter confirms.
pub(super) const DELETE_SECTION_KEY: &str = "section-delete-confirm-delete";

/// The delete-section confirm and its scrim, while one is asked.
pub(super) fn delete_section_confirm(s: &State, t: &Theme) -> Option<El> {
    s.confirm_section.as_ref()?;
    Some(dialog(
        Dialog {
            prefix: "section-delete",
            title: "Delete this section?".to_string(),
            body: body_text(
                "Channels and conversations in it will move back to Channels or Direct messages.",
                t,
            ),
            ok_key: DELETE_SECTION_KEY,
            ok_label: "Delete".into(),
            cancel_label: "Cancel".into(),
            ok_kind: Kind::Danger,
        },
        t,
        State::cancel_section_delete,
        State::section_delete_confirmed,
    ))
}

/// Key of the Delete button of the scheduled-message confirm: focused on open.
pub(super) const DELETE_SCHEDULED_KEY: &str = "scheduled-delete-confirm-delete";

/// The delete-scheduled-message confirm and its scrim, while one is asked.
pub(super) fn delete_scheduled_confirm(s: &State, t: &Theme) -> Option<El> {
    s.confirm_scheduled.as_ref()?;
    Some(dialog(
        Dialog {
            prefix: "scheduled-delete",
            title: "Delete scheduled message?".to_string(),
            body: body_text("It will not be sent. This cannot be undone.", t),
            ok_key: DELETE_SCHEDULED_KEY,
            ok_label: "Delete".into(),
            cancel_label: "Cancel".into(),
            ok_kind: Kind::Danger,
        },
        t,
        State::cancel_scheduled_delete,
        State::scheduled_delete_confirmed,
    ))
}

/// Key of the Sign Out button: focused on open, so Enter confirms.
pub(super) const SIGN_OUT_KEY: &str = "sign-out-confirm-signout";

/// The sign-out confirm and its scrim, while one is asked.
pub(super) fn sign_out_confirm(s: &State, t: &Theme) -> Option<El> {
    let name = s.sign_out_name()?;
    Some(dialog_with(
        Dialog {
            prefix: "sign-out",
            title: format!("Sign out of {name}?"),
            body: body_text(s.sign_out_note().text(), t),
            ok_key: SIGN_OUT_KEY,
            ok_label: "Sign out".into(),
            cancel_label: "Cancel".into(),
            ok_kind: Kind::Danger,
        },
        t,
        State::cancel_sign_out,
        State::sign_out_confirmed,
    ))
}

/// What a two-button confirm says. Its elements are keyed `<prefix>-confirm`, `<prefix>-scrim` and
/// `<prefix>-confirm-cancel`.
pub(super) struct Dialog {
    pub prefix: &'static str,
    pub title: String,
    pub body: El,
    pub ok_key: &'static str,
    pub ok_label: String,
    pub cancel_label: String,
    pub ok_kind: Kind,
}

/// One wrapping line of a dialog's body.
pub(super) fn body_line(words: impl Into<String>, color: Color) -> El {
    text(words.into())
        .font(TextStyle::new(MODAL_BODY_FONT, 400.0).lh(MODAL_BODY_LINE_H))
        .color(color)
        .wrap()
        .w_full()
        .min_w(0.0)
}

/// The one-paragraph body of a confirm.
pub(super) fn body_text(line: &'static str, t: &Theme) -> El {
    body_line(line, t.text_strong)
}

/// A confirm over a scrim: cancel and one action. Esc and a press outside cancel.
pub(super) fn dialog(
    d: Dialog,
    t: &Theme,
    cancel: impl Fn(&mut State) + Copy + 'static,
    ok: impl Fn(&mut State) + 'static,
) -> El {
    dialog_with(d, t, cancel, move |s: &mut State, _: &mut Tx| ok(s))
}

/// As [`dialog`], for an action that needs the transaction.
pub(super) fn dialog_with(
    d: Dialog,
    t: &Theme,
    cancel: impl Fn(&mut State) + Copy + 'static,
    ok: impl Fn(&mut State, &mut Tx) + 'static,
) -> El {
    dialog_full(d, t, cancel, Some(ok), None)
}

/// As [`dialog_with`]; with no `ok` its button is disabled, and `third` stands before it. With
/// an empty `d.cancel_label`, `third` stands where Cancel does and Esc still calls `cancel`.
pub(super) fn dialog_full(
    d: Dialog,
    t: &Theme,
    cancel: impl Fn(&mut State) + Copy + 'static,
    ok: Option<impl Fn(&mut State, &mut Tx) + 'static>,
    third: Option<El>,
) -> El {
    dialog_over(d, t, move |s, _| cancel(s), ok, third, false)
}

/// As [`dialog_full`], whose button keeps the focus while `waiting` for its answer.
pub(super) fn dialog_waiting(
    waiting: bool,
    d: Dialog,
    t: &Theme,
    cancel: impl Fn(&mut State) + Copy + 'static,
    ok: Option<impl Fn(&mut State, &mut Tx) + 'static>,
    third: Option<El>,
) -> El {
    dialog_over(d, t, move |s, _| cancel(s), ok, third, waiting)
}

/// As [`dialog_with`], for a `cancel` that needs the transaction too.
pub(super) fn dialog_cancel_tx(
    d: Dialog,
    t: &Theme,
    cancel: impl Fn(&mut State, &mut Tx) + Copy + 'static,
    ok: impl Fn(&mut State, &mut Tx) + 'static,
) -> El {
    dialog_over(d, t, cancel, Some(ok), None, false)
}

fn dialog_over(
    d: Dialog,
    t: &Theme,
    cancel: impl Fn(&mut State, &mut Tx) + Copy + 'static,
    ok: Option<impl Fn(&mut State, &mut Tx) + 'static>,
    third: Option<El>,
    pending: bool,
) -> El {
    let title = text(d.title.clone())
        .role("heading")
        .font(TextStyle::new(MODAL_TITLE_FONT, 900.0))
        .color(t.text_strong)
        .wrap_anywhere()
        .w_full()
        .min_w(0.0);
    let footer = row()
        .w_full()
        .gap(MODAL_BUTTON_GAP)
        .child(spacer())
        .children((!d.cancel_label.is_empty()).then(|| {
            let key = format!("{}-confirm-cancel", d.prefix);
            button(&key, &d.cancel_label, Kind::Outline, MEDIUM, t, cancel)
        }))
        .children(third)
        .child({
            let ok = button_opt(d.ok_key, &d.ok_label, d.ok_kind, MEDIUM, t, ok);
            match pending {
                true => waiting(ok.disabled(false)),
                false => ok,
            }
        });
    let about = format!("{}-confirm-body", d.prefix);
    let frame = Frame {
        key: format!("{}-confirm", d.prefix),
        scrim_key: format!("{}-confirm-scrim", d.prefix),
        role: "alertdialog",
        label: d.title.clone(),
        w: MODAL_W,
        gap: z(8.0),
        shadow: false,
    };
    let scrim_key = frame.scrim_key.clone();
    let body = [d.body.key(about.clone()), col().h(z(11.2))];
    let surface =
        framed(frame, t)
            .described_by(about)
            .children(footed(z(8.0), title, body, footer));
    layer_tx(&scrim_key, None, true, t, surface, cancel)
}

/// What a modal surface is called and how it is laid out.
pub(super) struct Frame {
    pub key: String,
    pub scrim_key: String,
    pub role: &'static str,
    pub label: String,
    pub w: f32,
    pub gap: f32,
    /// Dialogs cast a shadow; the confirms do not.
    pub shadow: bool,
}

/// A modal surface over a scrim, shown at once. Esc and a press outside call `close`.
pub(super) fn scrim(
    f: Frame,
    t: &Theme,
    children: impl IntoIterator<Item = El>,
    close: impl Fn(&mut State) + 'static,
) -> El {
    scrim_tx(f, t, children, move |s, _| close(s))
}

/// As [`scrim`], for a `close` that needs the transaction.
pub(super) fn scrim_tx(
    f: Frame,
    t: &Theme,
    children: impl IntoIterator<Item = El>,
    close: impl Fn(&mut State, &mut Tx) + 'static,
) -> El {
    let scrim_key = f.scrim_key.clone();
    let surface = framed(f, t)
        .scroll(ScrollSpec::default())
        .children(children);
    layer_tx(&scrim_key, None, true, t, surface, close)
}

/// As [`scrim`], but the surface does not scroll: one child shrinks and scrolls itself, so what
/// is above and below it stays in view.
pub(super) fn scrim_pinned(
    f: Frame,
    t: &Theme,
    children: impl IntoIterator<Item = El>,
    close: impl Fn(&mut State) + 'static,
) -> El {
    scrim_pinned_tx(f, t, children, move |s, _| close(s))
}

/// As [`scrim_pinned`], for a `close` that needs the transaction.
pub(super) fn scrim_pinned_tx(
    f: Frame,
    t: &Theme,
    children: impl IntoIterator<Item = El>,
    close: impl Fn(&mut State, &mut Tx) + 'static,
) -> El {
    let scrim_key = f.scrim_key.clone();
    let surface = framed(f, t).children(children);
    layer_tx(&scrim_key, None, true, t, surface, close)
}

/// The children of a dialog whose title and buttons stay in a low window: the `body` between
/// them scrolls. `gap` is the frame's.
pub(super) fn footed(
    gap: f32,
    title: El,
    body: impl IntoIterator<Item = El>,
    footer: El,
) -> [El; 3] {
    // Room for the fields' focus rings, taken back outside.
    let body = col().w_full().gap(gap).px(RING).py(RING).children(body);
    let body = bounds::scrolling(body).scroll_edge_fade(z(EDGE_FADE));
    let body = row().shrink().min_h(0.0).mx(-RING).my(-RING).child(body);
    [title, body, footer]
}

/// As [`scrim_pinned`], for a surface whose size eases when its content swaps.
pub(super) fn scrim_gliding(
    f: Frame,
    t: &Theme,
    children: impl IntoIterator<Item = El>,
    close: impl Fn(&mut State) + 'static,
) -> El {
    let scrim_key = f.scrim_key.clone();
    let surface = framed(f, t)
        .frame_motion(Motion::size(Motion::MEDIUM))
        .children(children);
    layer(&scrim_key, None, true, t, surface, close)
}

fn framed(f: Frame, t: &Theme) -> El {
    let mut surface = col()
        .key(f.key)
        .role(f.role)
        .label(f.label)
        .w(f.w)
        .radius(MODAL_RADIUS)
        .fill(t.pane_bg)
        .border(z(0.8), t.popup_ring);
    if f.shadow {
        surface = surface.shadow(18.0, 48.0, t.modal_shadow);
    }
    surface
        .px(MODAL_PAD_X)
        .pt(MODAL_TITLE_TOP)
        .pb(MODAL_FOOTER_PAD_Y)
        .gap(f.gap)
}

/// A modal `surface` over a scrim, shown at once, centred or `top` from the top edge. Esc calls
/// `close`, and so does a press outside when `click_outside`. For a surface the shared frame does not fit (no padding, fixed
/// height).
pub(super) fn layer(
    key: &str,
    top: Option<f32>,
    click_outside: bool,
    t: &Theme,
    surface: El,
    close: impl Fn(&mut State) + 'static,
) -> El {
    layer_tx(key, top, click_outside, t, surface, move |s, _| close(s))
}

fn layer_tx(
    key: &str,
    top: Option<f32>,
    click_outside: bool,
    t: &Theme,
    surface: El,
    close: impl Fn(&mut State, &mut Tx) + 'static,
) -> El {
    let l = col()
        .key(key.to_string())
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .fill(t.scrim);
    let l = match top {
        // Top-anchored: the panel keeps the 8 px popover edge gap at the bottom.
        Some(top) => l.items_center().pt(top.max(t.dialog_top)).pb(8.0).px(8.0),
        None => l.center().px(8.0).pt(t.dialog_top).pb(8.0),
    };
    // A window smaller than the surface shrinks it, 8 px inside the window all round; its own
    // scroll areas or `scrim`'s scroll take the rest.
    let surface = surface.max_w_full().max_h_full().min_w(0.0).min_h(0.0);
    // A press on plain content or a disabled button leaves the focus in its field.
    let surface = surface.preserve_focus_on_press(true);
    dialog_scrim(l.child(dialog_panel(surface.modal_tx(click_outside, close))))
}

/// The frame of a list dialog's find field: the magnifier and `field`.
pub(super) fn search_field(field: El, t: &Theme) -> El {
    row()
        .w_full()
        .h(36.0)
        .px(z(10.0))
        .gap(z(8.0))
        .radius(MODAL_BUTTON_RADIUS)
        .border(z(0.8), t.composer_border)
        .center_y()
        .focus_visible_within_ring(z(0.8), 0.0, t.focus_ring)
        .child(rune::icon(&icons::SEARCH_16, 15.0).color(t.text_tertiary))
        .child(field)
}

/// The square glyph button of a modal's title line. A click on it does not take the focus.
pub(super) fn glyph_button(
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
            .child(rune::icon(glyph, THREAD_CLOSE_GLYPH).color(t.toolbar_glyph)),
        t.hover_pane,
        Some(action),
    )
    .keyboard_focus_only()
}
