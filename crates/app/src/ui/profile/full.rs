//! The full profile: a person's photo and head, contact information and "About me", in the
//! right pane, and the dialog that edits your own. Core owns what is open
//! (`ViewState.full_profile`); this draws it.

use super::{edit, facts, photo, vip_control};
use crate::ui::attachments::words;
use crate::ui::{
    State, avatar,
    clickable::{clickable, roomy, tall_below},
    details::person_row,
    empty, icons,
    menu::{Anchor, Item, Menu},
    modal, side_pane,
    switcher::{fade_through, fade_through_pane},
    theme::*,
};
use rune::{Color, El, ScrollSpec, TextStyle, Tx, col, icon, row, spacer, text};
use rune_kit::Placement;
use slack_core::{AboutGroup, Command, FieldView, FullProfileView, Loadable, initial};

const PHOTO: f32 = 192.0;
const PHOTO_RADIUS: f32 = 8.0;
const PHOTO_FONT: f32 = 64.0;
const NAME_FONT: f32 = 22.0;
const HEADING_FONT: f32 = 15.0;
const TEXT_FONT: f32 = 15.0;
const LABEL_FONT: f32 = 13.0;
const BUTTON_H: f32 = 36.0;
const GLYPH: f32 = 16.0;
const MORE_KEY: &str = "full-profile-more";

impl State {
    /// Opens the full profile of `user_id` in the right pane, in place of the card, the details
    /// or the thread.
    pub(crate) fn open_full_profile(&mut self, user_id: &str, tx: &mut Tx) {
        if !self.in_main() {
            let user = user_id.to_string();
            return self.hand_to_main(move |s, tx| s.open_full_profile(&user, tx));
        }
        // The details close for it: the focus goes where theirs would have.
        self.details_closing |= self.view.details.is_some();
        if self.view.full_profile.is_none() {
            self.list_opened = tx.clock();
        }
        self.open.pins_open = None;
        self.command(Command::OpenFullProfile {
            user_id: user_id.to_string(),
        });
    }

    /// A press outside the edit dialog: a changed form stays.
    fn dismiss_profile_edit(&mut self) {
        if !self.profile_edit_changed() {
            self.leave_profile_edit();
        }
    }

    /// What the pane's body shows: a change fades through.
    pub(crate) fn full_profile_body_id(&self) -> Option<&'static str> {
        self.view.full_profile.as_ref().map(body_id)
    }
}

fn body_id(p: &FullProfileView) -> &'static str {
    match p.load {
        Loadable::Loading => "full-profile-loading",
        Loadable::Failed(_) => "full-profile-failed",
        Loadable::Ready(()) => "full-profile-ready",
    }
}

/// The profile as the right pane draws it: the header, then everything else, scrolling.
pub(crate) fn pane(s: &State, p: &FullProfileView, t: &Theme) -> El {
    let content = col()
        .w_full()
        .gap(z(16.0))
        .px(MODAL_PAD_X)
        .py(MODAL_PAD_X)
        .child(head(s, p, t))
        .child(fade_through(body_id(p), body(s, p, t)).w_full());
    let scroll = col()
        .w_full()
        .h_full()
        .scroll(ScrollSpec::default())
        .scroll_edge_fade(z(edit::EDGE_FADE))
        .child(content);
    let [bar, rule] = side_pane::header(
        "profile",
        "Profile",
        None,
        [
            None,
            Some(crate::ui::side_pane::header_button(
                "full-profile-close",
                "Close profile",
                &crate::ui::icons::CLOSE_16,
                |s: &mut State| {
                    s.close_full_profile();
                },
                t,
            )),
        ],
        s.pane_full()
            .then(|| crate::ui::list_over::button(s, t))
            .flatten(),
        t,
    );
    col()
        .key("profile-pane")
        .label(p.name.clone())
        .w_full()
        .h_full()
        .fill(t.pane_bg)
        .child(bar)
        .child(rule)
        .child(
            // Another person fades through, scrolled to the top.
            fade_through_pane(format!("full-profile-person-{}", p.user_id), scroll)
                .w_full()
                .grow(1.0)
                .min_h(0.0),
        )
}

/// The edit form's dialog, over the pane with your profile.
pub(crate) fn edit_dialog(s: &State, t: &Theme) -> Option<El> {
    let e = s.profile_edit_shown()?;
    let p = s.view.full_profile.as_ref()?;
    let title = row()
        .w_full()
        .center_y()
        .child(
            text("Edit profile")
                .role("heading")
                .font(TextStyle::new(MODAL_TITLE_FONT, 900.0))
                .color(t.text_strong),
        )
        .child(spacer())
        .child(modal::glyph_button(
            "full-profile-edit-close",
            "Close",
            &icons::CLOSE,
            t,
            State::leave_profile_edit,
        ));
    Some(modal::scrim_gliding(
        modal::Frame {
            key: "full-profile-dialog".into(),
            scrim_key: "full-profile-scrim".into(),
            role: "dialog",
            label: p.name.clone(),
            w: MODAL_W,
            gap: z(8.0),
            shadow: true,
        },
        t,
        [title, edit::body(s, e, t).w_full().shrink().min_h(0.0)],
        State::dismiss_profile_edit,
    ))
}

/// Photo, name and the rest of what the user record tells, then the buttons.
fn head(s: &State, p: &FullProfileView, t: &Theme) -> El {
    let mut names = col().w_full().gap(2.0).child(
        text(p.name.clone())
            .key("full-profile-name")
            .font(TextStyle::new(NAME_FONT, 900.0))
            .color(t.text_strong)
            .wrap_anywhere()
            .w_full(),
    );
    if !p.pronouns.is_empty() {
        names = names.child(line("full-profile-pronouns", &p.pronouns, t.text_secondary));
    }
    if let Some(title) = &p.title {
        names = names.child(line("full-profile-title", title, t.text_strong));
    }
    if p.deleted {
        names = names.child(line(
            "full-profile-deleted",
            "Deactivated account",
            t.text_secondary,
        ));
    }
    if p.is_bot {
        names = names.child(row().child(avatar::app_badge(t)));
    }
    col()
        .w_full()
        .gap(z(10.0))
        .child(photo(
            s,
            p.avatar.as_ref(),
            initial(&p.name),
            PHOTO,
            PHOTO_RADIUS,
            PHOTO_FONT,
            t,
        ))
        .child(names)
        .children(facts(
            s,
            "full-profile",
            &p.user_id,
            p.status
                .as_ref()
                .map(|(e, text, until)| (e, text.as_str(), until.as_str())),
            &p.status_label,
            &p.local_time_label,
            p.presence,
            t.pane_bg,
            t,
        ))
        .child(buttons(s, p, t))
}

fn line(key: &str, words: &str, color: Color) -> El {
    text(words.to_string())
        .key(key.to_string())
        .font(TextStyle::new(TEXT_FONT, 400.0))
        .color(color)
        .wrap_anywhere()
        .w_full()
}

/// Message, or on yourself Update your status, and the copies behind "…".
fn buttons(s: &State, p: &FullProfileView, t: &Theme) -> El {
    let main = if p.is_self {
        modal::button(
            "full-profile-set-status",
            "Update your status",
            modal::Kind::Outline,
            modal::MEDIUM,
            t,
            State::open_status_modal,
        )
    } else {
        let user = p.user_id.clone();
        modal::button_opt(
            "full-profile-message",
            "Message",
            modal::Kind::Outline,
            modal::MEDIUM,
            t,
            p.dm_available.then_some(move |s: &mut State, _: &mut Tx| {
                s.command(Command::OpenDm {
                    users: vec![user.clone()],
                })
            }),
        )
    };
    row()
        .w_full()
        .gap(8.0)
        .child(main.grow(1.0))
        .children(vip_control(
            "full-profile-vip",
            &p.user_id,
            p.vip,
            p.vip_can_change,
            t,
        ))
        .children(self_actions(s, p, t))
        .child(more_button(p, t))
}

/// What you can do to your own profile besides your status: Edit comes here.
fn self_actions(s: &State, p: &FullProfileView, t: &Theme) -> Option<El> {
    p.is_self.then(|| edit::edit_button(s, t))
}

fn more_button(p: &FullProfileView, t: &Theme) -> El {
    let (name, user) = (p.name.clone(), p.user_id.clone());
    clickable(
        row()
            .key(MORE_KEY)
            .role("button")
            .label("More actions")
            .help("More actions")
            .size(MODAL_BUTTON_H, MODAL_BUTTON_H)
            .radius(MODAL_BUTTON_RADIUS)
            .border(z(0.8), t.composer_border)
            .center()
            .child(icon(&icons::MORE, GLYPH).color(t.toolbar_glyph)),
        t.hover_pane,
        Some(move |s: &mut State| {
            let copy = |key: &'static str, label: &'static str, what: &str, toast: &'static str| {
                let what = what.to_string();
                Item::new(key, label)
                    .on(move |s: &mut State, tx: &mut Tx| s.copy_confirmed(what.clone(), toast, tx))
            };
            let link = slack_core::profile_url(&s.view.workspace_url, &user);
            let (known, link) = (link.is_some(), link.unwrap_or_default());
            let items = vec![
                copy("full-profile-copy-name", "Copy name", &name, "Name copied"),
                copy(
                    "full-profile-copy-id",
                    "Copy member ID",
                    &user,
                    "Member ID copied",
                ),
                Item::new("full-profile-copy-link", "Copy link to profile").on_if(
                    known,
                    move |s: &mut State, tx: &mut Tx| {
                        s.copy_confirmed(link.clone(), "Link copied", tx)
                    },
                ),
            ];
            let anchor = Anchor::Element {
                key: MORE_KEY.into(),
                placement: Placement::BottomEnd,
                gap: MENU_GAP,
            };
            s.open_menu(Menu::new("full-profile-menu", anchor, items));
        }),
    )
}

/// The load line, then what is known.
fn body(s: &State, p: &FullProfileView, t: &Theme) -> El {
    let mut out = col().w_full().gap(z(16.0));
    match &p.load {
        Loadable::Loading => {
            out = out.child(line(
                "full-profile-loading-line",
                "Loading profile\u{2026}",
                t.text_secondary,
            ));
        }
        Loadable::Failed(e) => out = out.child(failed(p, e, t)),
        Loadable::Ready(()) => {}
    }
    let contact: Vec<El> = [
        p.contact.email.as_ref().map(|v| {
            contact_row(
                "email",
                "Email",
                "Copy email address",
                v,
                "Email address copied",
                t,
            )
        }),
        p.contact.phone.as_ref().map(|v| {
            contact_row(
                "phone",
                "Phone",
                "Copy phone number",
                v,
                "Phone number copied",
                t,
            )
        }),
    ]
    .into_iter()
    .flatten()
    .collect();
    if !contact.is_empty() {
        out = out.child(section("Contact information", contact, t));
    }
    for group in p.about() {
        out = out.child(section(group.heading, about_rows(s, &group, t), t));
    }
    out
}

fn failed(p: &FullProfileView, error: &str, t: &Theme) -> El {
    let user = p.user_id.clone();
    let again = move |s: &mut State, tx: &mut Tx| s.open_full_profile(&user, tx);
    let (key, retry) = ("full-profile-error", "full-profile-retry");
    empty::failed(key, retry, error, false, Some(again), t)
}

fn section(heading: &str, rows: Vec<El>, t: &Theme) -> El {
    col()
        .w_full()
        .gap(z(8.0))
        .child(top_line(t))
        .child(
            text(heading.to_string())
                .font(TextStyle::new(HEADING_FONT, 900.0))
                .color(t.text_strong)
                .wrap_anywhere()
                .w_full(),
        )
        .children(rows)
}

fn top_line(t: &Theme) -> El {
    rune::el().w_full().h(1.0).fill(t.divider)
}

fn label(words: &str, t: &Theme) -> El {
    text(words.to_string())
        .font(TextStyle::new(LABEL_FONT, 700.0))
        .color(t.text_secondary)
        .wrap_anywhere()
        .w_full()
}

fn pair(name: &str, value: El, t: &Theme) -> El {
    col().w_full().gap(2.0).child(label(name, t)).child(value)
}

/// A value with a button that copies it.
fn contact_row(
    key: &str,
    name: &str,
    action: &'static str,
    value: &str,
    toast: &'static str,
    t: &Theme,
) -> El {
    let what = value.to_string();
    let copy = clickable(
        row()
            .key(format!("full-profile-copy-{key}"))
            .role("button")
            .label(action)
            .help(action)
            .size(BUTTON_H, BUTTON_H)
            .radius(MODAL_BUTTON_RADIUS)
            .center()
            .child(icon(&icons::COPY_16, GLYPH).color(t.toolbar_glyph)),
        t.hover_pane,
        Some(move |s: &mut State, tx: &mut Tx| s.copy_confirmed(what.clone(), toast, tx)),
    );
    let value = text(value.to_string())
        .key(format!("full-profile-{key}"))
        .font(TextStyle::new(TEXT_FONT, 400.0))
        .color(t.text_body)
        .wrap_anywhere()
        .w_full();
    row()
        .w_full()
        .gap(8.0)
        .center_y()
        .child(pair(name, value, t).w(0.0).grow(1.0).min_w(0.0))
        .child(copy)
}

fn about_rows(s: &State, group: &AboutGroup<'_>, t: &Theme) -> Vec<El> {
    let mut rows = Vec::new();
    if !group.start_date.is_empty() {
        let value = line("full-profile-start-date", group.start_date, t.text_body);
        rows.push(pair("Start date", value, t));
    }
    rows.extend(group.fields.iter().map(|f| field(s, f, t)));
    rows
}

fn field(s: &State, f: &FieldView, t: &Theme) -> El {
    let key = format!("full-profile-field-{}", f.id);
    if !f.people.is_empty() {
        let people = col().w_full().children(
            f.people
                .iter()
                .map(|m| person_row(s, m, t, State::open_full_profile)),
        );
        return pair(&f.label, people, t).key(key);
    }
    let value = match &f.link {
        Some(url) => {
            let url = url.clone();
            roomy(
                row()
                    .key(format!("full-profile-link-{}", f.id))
                    .role("link")
                    .label(f.text.clone())
                    .max_w_full(),
                row().max_w_full().min_w(0.0).child(
                    words(&f.text, s.underline_links.get().then_some(t.link))
                        .font(TextStyle::new(TEXT_FONT, 400.0))
                        .color(t.link)
                        .wrap_anywhere()
                        .min_w(0.0),
                ),
                tall_below(),
                Color::TRANSPARENT,
                Some(move |_: &mut State, tx: &mut Tx| {
                    let _ = tx.open_url(&url);
                }),
            )
        }
        None => text(f.text.clone())
            .font(TextStyle::new(TEXT_FONT, 400.0))
            .color(t.text_body)
            .wrap_anywhere()
            .w_full(),
    };
    let value = row().w_full().child(value);
    pair(&f.label, value, t).key(key)
}
