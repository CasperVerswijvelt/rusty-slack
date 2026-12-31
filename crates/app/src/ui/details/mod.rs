//! The conversation details modal (slack-ui.md "Conversation details modal (channel)"): Cmd+Shift+I
//! or the header name opens it on About; Settings holds rename, the notification level, leave,
//! archive or unarchive, and the posting permissions. Core owns what is open (`ViewState.details`), what each control is allowed
//! (`can_*`) and every refusal; this draws it and sends the commands. It shows at once and fades out over
//! `Motion::SHORT`, like every modal; tab bodies swap through `switcher::fade_through`.

mod about;
mod confirm;
mod integrations;
mod members;
mod posting;
mod settings;

pub(super) use confirm::{Alone, Confirm, LEAVE_BODY, confirm};
pub(super) use members::person as person_row;

use super::{State, avatar, clickable::clickable, empty, icons, modal, switcher, theme::*};
use rune::{Color, El, FocusGroupAxis, ScrollSpec, TextStyle, col, el, icon, row, spacer, text};
use slack_core::{BellChoice, Command, DetailsTab, DetailsView, initial};

/// Pixels at 100% (slack-ui.md "Conversation details modal"): measured in real points, so not
/// scaled by `z`.
const W: f32 = 580.0;
const RADIUS: f32 = 8.0;
const INSET: f32 = 28.0;
const HEADER_H: f32 = 130.0;
const DM_HEADER_H: f32 = 188.0;
const MAX_H: f32 = 765.0;
const WINDOW_GAP: f32 = 136.0;
const TITLE_FONT: f32 = 22.0;
const TITLE_LINE: f32 = 30.0;
const CLOSE: f32 = 36.0;
const BUTTON_H: f32 = 28.0;
const STAR_W: f32 = 56.0;
const TITLE_TOP: f32 = 20.0;
const BUTTONS_Y: f32 = 62.0;
const TAB_FONT: f32 = 15.0;
const TAB_H: f32 = 32.0;
const DM_AVATAR: f32 = 72.0;
const DM_AVATAR_RADIUS: f32 = 12.0;
const DM_NAME_GAP: f32 = 16.0;
pub(super) const TEXT_FONT: f32 = 15.0;
pub(super) const TEXT_LINE: f32 = 22.0;
pub(super) const SMALL_FONT: f32 = 13.0;
pub(super) const SMALL_LINE: f32 = 18.0;
pub(super) const CARD_RADIUS: f32 = 12.0;

impl State {
    /// Cmd+Shift+I and the header name: opens the open conversation's details on `tab`.
    /// Nothing opens over another modal.
    pub(super) fn open_details(&mut self, tab: DetailsTab) {
        if let Some(conversation) = self.view.selected.clone() {
            self.open_details_for(conversation, tab);
        }
    }

    /// Opens the details of `conversation`, which need not be the open one. False when another
    /// modal is open.
    pub(super) fn open_details_for(&mut self, conversation: String, tab: DetailsTab) -> bool {
        if !self.in_main() {
            self.hand_to_main(move |s, _| {
                s.open_details_for(conversation, tab);
            });
            return false;
        }
        let back = self.begin_modal();
        let opened = back.is_some();
        if let Some(back) = back {
            self.details_back = back;
            self.command(Command::OpenDetails { conversation, tab });
        }
        opened
    }

    /// Leave the private channel `conversation` from outside the modal (the header menu, the row
    /// menu): open its details, which ask the same confirm as their own Leave.
    pub(crate) fn ask_leave_private(&mut self, conversation: &str) {
        if !self.in_main() {
            let conversation = conversation.to_string();
            return self.hand_to_main(move |s, _| s.ask_leave_private(&conversation));
        }
        let opened = self.open_details_for(conversation.to_string(), DetailsTab::About);
        self.leave_pending = opened.then(|| conversation.to_string());
    }

    pub(super) fn close_details(&mut self) {
        if self.view.details.is_none() {
            return;
        }
        self.details_confirm = None;
        self.leave_pending = None;
        self.slash_edit = None;
        // The focus goes back once core has closed them (`track_details`): the modal holds it
        // until then.
        self.details_closing = true;
        self.command(Command::CloseDetails);
    }

    /// Follows core's details: a confirm or a rename wait ends with the modal, a rename wait
    /// ends with the new name (closing the form) or shows core's refusal under the field.
    pub(super) fn track_details(&mut self) {
        // A command's question whose confirm something else took away.
        if self.details_confirm.is_none() {
            self.answer_slash(false);
        }
        let selected = self.view.selected.as_deref();
        if (self.slash_edit.as_ref()).is_some_and(|(.., was)| selected != was.as_deref()) {
            self.slash_edit = None;
        }
        let Some(d) = self.view.details.clone() else {
            match self.details_confirm_alone {
                Some(_) => self.track_alone(),
                None => self.details_confirm = None,
            }
            // One attempt: gone with its channel, it must not show later unasked.
            let view = self.view.clone();
            let (selected, rows) = (view.selected.as_deref(), &view.sections);
            self.leave_pending.take_if(|c| {
                selected != Some(c.as_str())
                    && !rows.iter().flat_map(|s| &s.rows).any(|r| r.id == *c)
            });
            self.close_add_people();
            self.reset_member_search();
            if self.rename_wait.take().is_some() {
                self.close_form();
            }
            if std::mem::take(&mut self.details_closing) {
                self.restore_focus(self.details_back);
            }
            return;
        };
        // The details moved to another conversation: a confirm or a Leave asked for the old one
        // must not act on this one.
        if self.details_confirm_for.as_deref() != Some(d.conversation.as_str()) {
            self.details_confirm = None;
        }
        if self
            .leave_pending
            .as_deref()
            .is_some_and(|c| c != d.conversation)
        {
            self.leave_pending = None;
        }
        if self.leave_pending.take().is_some() {
            self.details_confirm = Some(Confirm::Leave);
            self.details_confirm_for = Some(d.conversation.clone());
            self.details_confirm_alone = None;
        }
        if self.form.is_none() {
            self.rename_wait = None;
        }
        let Some(title) = self.rename_wait.clone() else {
            return;
        };
        if d.title != title {
            self.rename_wait = None;
            self.close_form();
        } else if d.error.is_some() {
            self.set_form_error(d.error);
        }
    }
}

/// The modal and its scrim, while core has details open.
pub(super) fn view(s: &State, t: &Theme, window_h: f32) -> Option<El> {
    let d = s.view.details.as_ref()?;
    let header = if d.is_dm {
        dm_header(s, d, t)
    } else {
        header(s, d, t)
    };
    let tabs = tabs(d, t);
    let content = match d.tab {
        DetailsTab::About => about::body(s, d, t),
        DetailsTab::Settings => settings::body(s, d, t),
        DetailsTab::Members => members::body(s, d, t),
        DetailsTab::Integrations => integrations::body(s, d, t),
    };
    let content = match (&d.error, d.loaded) {
        (Some(e), false) => col()
            .w_full()
            .gap(12.0)
            .child(load_error(d, e, t))
            .child(content),
        _ => content,
    };
    let key = format!("details-body-{}", tab_key(d.tab));
    let body = col()
        .key("details-body")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .child(
            switcher::fade_through(key, content)
                .w_full()
                .px(INSET)
                .pt(if d.tab == DetailsTab::Members {
                    0.0
                } else {
                    16.0
                })
                .pb(INSET),
        );
    let surface = col()
        .key("details-modal")
        .role("dialog")
        .label(d.title.clone())
        .w(W)
        .h((window_h - WINDOW_GAP).min(MAX_H))
        .radius(RADIUS)
        .fill(t.pane_bg)
        .border(z(0.8), t.popup_ring)
        .shadow(18.0, 48.0, t.modal_shadow)
        .child(header)
        .child(tabs)
        .child(el().w_full().h(1.0).fill(t.divider))
        .child(members::sticky(s, d, t))
        .child(body);
    Some(modal::layer("details-scrim", None, true, t, surface, |s| {
        s.close_details()
    }))
}

fn tab_key(tab: DetailsTab) -> &'static str {
    match tab {
        DetailsTab::About => "about",
        DetailsTab::Members => "members",
        DetailsTab::Integrations => "integrations",
        DetailsTab::Settings => "settings",
    }
}

fn close_button(t: &Theme) -> El {
    clickable(
        row()
            .key("details-close")
            .role("button")
            .label("Close")
            .help("Close")
            .size(CLOSE, CLOSE)
            .radius(MODAL_BUTTON_RADIUS)
            .center()
            .child(icon(&icons::CLOSE_16, THREAD_CLOSE_GLYPH).color(t.toolbar_glyph)),
        t.hover_pane,
        Some(|s: &mut State| s.close_details()),
    )
}

/// A channel's header: `#name` or a lock and the name, the close button, and the buttons row.
fn header(s: &State, d: &DetailsView, t: &Theme) -> El {
    let title = text(d.heading().to_string())
        .key("details-title")
        .role("heading")
        .font(TextStyle::new(TITLE_FONT, 900.0).lh(TITLE_LINE))
        .color(t.text_strong)
        .truncate();
    let name = row()
        .w_full()
        // Stops short of the close button pinned at the top right.
        .pr(CLOSE + 12.0 - INSET + 8.0)
        .h(TITLE_LINE)
        .center_y()
        .gap(6.0)
        .children(
            d.is_private
                .then(|| icon(&icons::LOCK_20, 20.0).color(t.text_strong)),
        )
        .child(title);
    col()
        .w_full()
        .h(HEADER_H - TAB_H - 8.0)
        .px(INSET)
        .pt(TITLE_TOP)
        .gap(BUTTONS_Y - TITLE_TOP - TITLE_LINE)
        .child(name)
        .child(pills(s, d, t))
        .child(close_button(t).pin(None, Some(12.0), Some(20.0), None))
}

/// The Star and bell pills of a header; the bell opens the bell menu.
fn pills(s: &State, d: &DetailsView, t: &Theme) -> El {
    let conversation = d.conversation.clone();
    let star = s
        .view
        .sections
        .iter()
        .flat_map(|x| &x.rows)
        .find(|r| r.id == d.conversation)
        .map(|r| {
            let starred = r.starred;
            let action = s.view.sections_editable.then_some({
                move |s: &mut State| {
                    s.command(Command::SetStarred {
                        channels: vec![conversation.clone()],
                        starred: !starred,
                    })
                }
            });
            pill(
                "details-star",
                if starred { "Starred" } else { "Star" },
                Some(if starred {
                    (&icons::STAR_FILLED_14, t.star_on)
                } else {
                    (&icons::STAR_14, t.text_strong)
                }),
                action,
                Some(STAR_W),
                t,
            )
        });
    let (conversation, notify) = (d.conversation.clone(), d.notify.clone());
    let bell = match d.notify.choice() {
        BellChoice::AllNewPosts => &icons::BELL_14,
        BellChoice::JustMentions => &icons::BELL_AT_14,
        BellChoice::MuteAndHide => &icons::BELL_OFF_14,
    };
    let bell = pill(
        super::notify_menu::DETAILS_BELL,
        d.notify.choice().label(),
        Some((bell, t.text_strong)),
        Some(move |s: &mut State| {
            s.open_bell_menu(
                conversation.clone(),
                notify.clone(),
                super::notify_menu::DETAILS_BELL,
                rune_kit::Placement::BottomStart,
            )
        }),
        None,
        t,
    )
    .label(slack_core::bell_name(d.notify.choice()))
    .has_popup(rune::HasPopup::Menu);
    row().w_full().gap(8.0).children(star).child(bell)
}

/// A direct message's header: the person's picture and name.
fn dm_header(s: &State, d: &DetailsView, t: &Theme) -> El {
    let key = d.peer.as_ref().and_then(|p| p.avatar.clone());
    let tile = avatar::tile(
        s,
        key.as_ref(),
        initial(&d.title),
        DM_AVATAR,
        DM_AVATAR_RADIUS,
        28.0,
        (t.badge_text, t.badge_bg),
    );
    let presence = d.peer.as_ref().and_then(|p| p.presence);
    let dot = avatar::Dot {
        place: avatar::Place::Pane,
        size: 14.0,
        ring: 2.0,
        ring_color: t.pane_bg,
        away_ink: t.text_secondary,
    };
    let tile = avatar::with_presence("details", tile, DM_AVATAR, presence, dot, t);
    let top = row()
        .w_full()
        .gap(DM_NAME_GAP)
        .child(tile)
        .child(
            text(d.title.clone())
                .key("details-title")
                .role("heading")
                .font(TextStyle::new(TITLE_FONT, 900.0).lh(TITLE_LINE))
                .color(t.text_strong)
                .truncate()
                .mt(DM_AVATAR / 2.0 - TITLE_LINE / 2.0),
        )
        .child(spacer())
        .child(close_button(t).mt(-INSET + 20.0));
    col()
        .w_full()
        .h(DM_HEADER_H - TAB_H - 8.0)
        .px(INSET)
        .pt(INSET)
        .gap(12.0)
        .child(top)
        .child(pills(s, d, t))
}

/// A small outlined button (13 bold, 28 tall); with no action it renders disabled. With an
/// `icon_only` width it shows the glyph alone, centred, and keeps the label for access.
fn pill<M>(
    key: &str,
    label: &str,
    glyph: Option<(&'static rune::Icon, Color)>,
    action: Option<impl rune::IntoPressHandler<M>>,
    icon_only: Option<f32>,
    t: &Theme,
) -> El {
    let button = row()
        .key(key.to_string())
        .role("button")
        .label(label.to_string())
        .h(BUTTON_H)
        .gap(6.0)
        .radius(4.0)
        .border(z(0.8), t.composer_border)
        .center_y()
        .children(glyph.map(|(g, ink)| icon(g, 14.0).color(ink)));
    let button = match icon_only {
        Some(w) => button.w(w).center().help(label.to_string()),
        None => button.px(10.0).child(
            text(label.to_string())
                .font(TextStyle::new(SMALL_FONT, 700.0))
                .color(t.text_strong),
        ),
    };
    clickable(button, t.hover_pane, action)
}

/// The tab row; a DM has no Settings.
fn tabs(d: &DetailsView, t: &Theme) -> El {
    let mut all = vec![
        (DetailsTab::About, "About".to_string()),
        (
            DetailsTab::Members,
            if d.is_dm {
                "Members".to_string()
            } else {
                format!("Members {}", d.member_count)
            },
        ),
        (DetailsTab::Integrations, "Integrations".to_string()),
    ];
    if !d.is_dm {
        all.push((DetailsTab::Settings, "Settings".to_string()));
    }
    // One Tab stop: Left and Right move between the tabs.
    let checked = format!("details-tab-{}", tab_key(d.tab));
    row()
        .role("tablist")
        .label("Details")
        .focus_group()
        .focus_group_axis(FocusGroupAxis::Horizontal)
        .no_focus_follows()
        .focus_group_active(checked)
        .w_full()
        .h(TAB_H + 8.0)
        .px(INSET)
        .gap(24.0)
        .children(all.into_iter().map(|(tab, label)| {
            let active = tab == d.tab;
            let underline = el().w_full().h(3.0).radius(1.5).fill(if active {
                t.accent_blue
            } else {
                Color::TRANSPARENT
            });
            clickable(
                col()
                    .key(format!("details-tab-{}", tab_key(tab)))
                    .role("tab")
                    .label(label.clone())
                    .checked(active)
                    .h(TAB_H + 8.0)
                    .justify_end()
                    .child(
                        text(label)
                            .font(TextStyle::new(TAB_FONT, if active { 700.0 } else { 400.0 }))
                            .color(if active {
                                t.text_strong
                            } else {
                                t.text_secondary
                            })
                            .pb(8.0),
                    )
                    .child(underline),
                Color::TRANSPARENT,
                Some(move |s: &mut State| s.command(Command::SetDetailsTab(tab))),
            )
        }))
}

/// A load that failed: core's line and a way to ask again.
fn load_error(d: &DetailsView, error: &str, t: &Theme) -> El {
    let (conversation, tab) = (d.conversation.clone(), d.tab);
    let again = move |s: &mut State| {
        s.command(Command::OpenDetails {
            conversation: conversation.clone(),
            tab,
        })
    };
    empty::failed(
        "details-error",
        "details-retry",
        error,
        false,
        Some(again),
        t,
    )
}

/// A blue 13 bold word (Edit).
pub(super) fn link(label: &str, t: &Theme) -> El {
    text(label.to_string())
        .font(TextStyle::new(SMALL_FONT, 700.0).lh(SMALL_LINE))
        .color(t.link)
}
