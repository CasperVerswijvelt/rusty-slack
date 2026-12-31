//! The sidebar's organising actions: the row menu (D19), the section header menu, the section
//! forms and the delete confirm. Core decides what is allowed (`SidebarSection.can_*`,
//! `ViewState.sections_editable`); this builds the menus and sends the commands.

use super::{
    Slot, State,
    announce::say,
    emoji_picker, form_modal,
    menu::{Anchor, Item, Menu},
    modal,
    notify_menu::bell_items,
    prefs,
    sidebar::{MANAGE_KEY, MANAGE_MENU, top_look},
    theme::*,
};
use rune::{El, Tx, icon, row};
use rune_kit::Placement;
use slack_core::{
    BellChoice, ChannelKind, ChannelRow, Command, DetailsTab, FormKey, FormText, SectionDrop,
    SectionKind, Show, SidebarSection, Sort, TopSlot, ViewKind, ViewState, VipCommand, channel_url,
    drop_on, moved_to_more_said, muted_said, show_said, sort_said,
};
use std::sync::Arc;

/// "Leave channel" (danger), shared by the row menu and the header menu. `None` for a DM, which
/// is closed, not left. Disabled where Slack refuses it (`#general`). A private channel asks
/// first, in the details modal's confirm; a public one leaves at once.
pub(super) fn leave_item(
    key: &str,
    channel: &str,
    is_channel: bool,
    private: bool,
    can_leave: bool,
) -> Option<Item> {
    if !is_channel {
        return None;
    }
    let item = Item::new(key, "Leave channel").danger();
    let channel = channel.to_string();
    Some(if !can_leave {
        item
    } else if private {
        item.on(move |s, _| s.ask_leave_private(&channel))
    } else {
        item.on(move |s, _| {
            s.command(Command::Leave {
                channel: channel.clone(),
            })
        })
    })
}

/// "Open in new window", shared by the row menu and the header menu: the conversation in a window
/// of its own, or that window forward.
pub(super) fn window_item(key: &str, channel: &str) -> Item {
    let channel = channel.to_string();
    Item::new(key, "Open in new window").on(move |s, tx| s.open_in_window(&channel, tx))
}

/// What the sidebar row's menu and the header's More both offer for a conversation.
pub(super) struct Shared {
    /// "Star" or "Unstar", disabled without Slack's section list.
    pub(super) star: Item,
    /// "Mute" or "Unmute", then "Notifications"; none without the conversation's bell.
    pub(super) mute: Option<(Item, Item)>,
    /// Its name and its link.
    pub(super) copy: Item,
}

fn noun(kind: ChannelKind) -> &'static str {
    match kind {
        ChannelKind::Im | ChannelKind::Mpim => "conversation",
        ChannelKind::Channel | ChannelKind::PrivateChannel => "channel",
    }
}

/// "View channel details", "View details" or, on a direct message, "View profile".
fn view_item(row: &ChannelRow) -> Item {
    let id = row.id.clone();
    let details = move |s: &mut State, _: &mut Tx| {
        s.open_details_for(id.clone(), DetailsTab::About);
    };
    match row.kind {
        ChannelKind::Im => {
            let item = Item::new("row-menu-view", "View profile");
            let peer = row.peer.clone();
            match peer {
                Some(peer) => item.on(move |s, tx| s.open_full_profile(&peer, tx)),
                None => item,
            }
        }
        ChannelKind::Mpim => Item::new("row-menu-view", "View details").on(details),
        _ => Item::new("row-menu-view", "View channel details").on(details),
    }
}

/// The row of conversation `id` and the section it is in.
pub(super) fn find_row<'a>(
    view: &'a ViewState,
    id: &str,
) -> Option<(&'a SidebarSection, &'a ChannelRow)> {
    (view.sections.iter()).find_map(|sec| Some((sec, sec.rows.iter().find(|r| r.id == id)?)))
}

/// The filters in menu order, with what a label alone does not say.
const FILTERS: [(Show, &str, &str, Option<&str>); 4] = [
    (Show::All, "all", "All conversations", None),
    (Show::Unreads, "unreads", "Unreads only", None),
    (Show::Mentions, "mentions", "Mentions only", None),
    (Show::Active, "active", "Active only", Some("Last 30 days")),
];

/// The two sorts, keyed `<key>-<sort>`, `current` checked.
fn sort_items(key: &str, current: Option<Sort>, cmd: impl Fn(Sort) -> Command) -> Vec<Item> {
    [
        (Sort::Alphabetical, "alpha", "Alphabetical"),
        (Sort::Recent, "recent", "Recent activity"),
    ]
    .into_iter()
    .map(|(sort, slug, label)| {
        let cmd = cmd(sort);
        Item::new(format!("{key}-{slug}"), label)
            .checked(current == Some(sort))
            .on(move |s, tx| {
                s.command(cmd.clone());
                say(sort_said(sort), tx);
            })
    })
    .collect()
}

/// One item per filter, keyed `<key>-<filter>`, `current` checked.
fn filter_items(key: &str, current: Option<Show>, cmd: impl Fn(Show) -> Command) -> Vec<Item> {
    FILTERS
        .iter()
        .map(|&(show, slug, label, hint)| {
            let cmd = cmd(show);
            let mut item = Item::new(format!("{key}-{slug}"), label).checked(current == Some(show));
            if let Some(hint) = hint {
                item = item.hint(hint);
            }
            item.on(move |s, tx| {
                s.command(cmd.clone());
                say(show_said(show), tx);
            })
        })
        .collect()
}

/// A section header's icon: its emoji at the icon's size, else `glyph` (also for an unknown
/// name).
pub(super) fn section_icon(
    s: &State,
    sec: &SidebarSection,
    glyph: &'static rune::Icon,
    t: &Theme,
) -> El {
    let emoji = sec
        .emoji
        .as_deref()
        .and_then(|n| s.section_emoji(n, SIDEBAR_ICON_SIZE, &sec.id, t));
    match emoji {
        Some(e) => row()
            .key(format!("section-emoji-{}", sec.id))
            .size(SIDEBAR_ICON_SIZE, SIDEBAR_ICON_SIZE)
            .center()
            .child(e),
        None => icon(glyph, SIDEBAR_ICON_SIZE).color(t.sidebar_text),
    }
}

impl State {
    /// Emoji `name` drawn at `size`; `None` for an unknown one or an image that failed.
    pub(super) fn section_emoji(
        &self,
        name: &str,
        size: f32,
        scope: &str,
        t: &Theme,
    ) -> Option<El> {
        let e = self.view.custom_emoji.named(name)?;
        if e.custom.is_some() {
            super::reactions::custom_pixels(self, &e, size)?;
        }
        Some(emoji_picker::glyph(self, &e, size, scope, t))
    }

    /// "Manage my sidebar": the whole sidebar's filter, sort and hide muted.
    pub(super) fn open_manage_menu(&mut self) {
        let (show, hide) = (self.view.show, self.view.hide_muted);
        let filters = filter_items("manage-filter", Some(show), |show| {
            Command::SetSidebarShow { show }
        });
        let label = if hide {
            "Show muted conversations"
        } else {
            "Hide muted conversations"
        };
        let sorts = sort_items("manage-sort", Some(self.view.sort), Command::SetSort);
        let mut bulk = Item::new("manage-bulk", "Bulk manage conversations");
        if self.view.sections_editable {
            bulk = bulk.on(|s, tx| s.open_bulk_manage(tx));
        }
        let items = vec![
            Item::new("manage-filter", "Filter").submenu(filters),
            Item::new("manage-sort", "Sort").submenu(sorts),
            Item::new("manage-muted", label).on(move |s, tx| {
                s.command(Command::SetHideMuted { hide: !hide });
                say(muted_said(!hide), tx);
            }),
            bulk,
            Item::new("manage-cleanup", "Clean up channels").on(|s, tx| s.open_cleanup(tx)),
        ];
        let anchor = Anchor::Element {
            key: MANAGE_KEY.into(),
            placement: Placement::BottomStart,
            gap: 4.0,
        };
        self.open_menu(Menu::new(MANAGE_MENU, anchor, items).of_sidebar());
    }

    /// A click on a section header: collapses it, or expands it when it is collapsed.
    pub(super) fn toggle_section(&mut self, id: &str, collapsed: bool) {
        self.command(Command::SetCollapsed {
            section: id.to_string(),
            collapsed: !collapsed,
        });
    }

    /// Option-click on a header: every section follows `collapse`.
    pub(super) fn set_all_collapsed(&mut self, collapse: bool) {
        self.command(Command::SetAllCollapsed(collapse));
    }

    /// Right-click on a conversation row: Open in new window; Mark as read (when unread); Star,
    /// Move to; Mute, Notifications, Copy; Leave, or Close conversation for a DM. A row the
    /// sections lack, such as a closed DM of the DMs list, has only the first.
    pub(super) fn open_row_menu(&mut self, id: &str, at: (f32, f32), by_key: bool) {
        let menu = |items| {
            let menu = Menu::new("row-menu", Anchor::Point(at.0, at.1), items)
                .target(id)
                .of_sidebar();
            if by_key { menu.keyed() } else { menu }
        };
        let view = self.view.clone();
        let Some((current, row)) = find_row(&view, id) else {
            return self.open_menu(menu(vec![window_item("row-menu-window", id)]));
        };
        let editable = view.sections_editable;
        let channel = row.id.clone();
        let shared = self.shared_items("row-menu", row, &view);
        let mut items = vec![
            window_item("row-menu-window", id),
            view_item(row),
            Item::separator(),
        ];
        if row.unread || row.mentions > 0 {
            let channel = channel.clone();
            items.push(Item::new("row-menu-read", "Mark as read").on(move |s, _| {
                s.command(Command::MarkRead {
                    channel: channel.clone(),
                })
            }));
            items.push(Item::separator());
        }
        let mut mv = Item::new("row-menu-move", "Move to");
        // Without Slack's section list (fallback) these have no action: they render disabled.
        if editable {
            let mut sub: Vec<Item> = view
                .sections
                .iter()
                .filter_map(|sec| {
                    // Star has its own item.
                    let to = drop_on(row, current, sec).filter(|d| *d != SectionDrop::Star)?;
                    let cmd = to.command(vec![channel.clone()]);
                    let key = format!("row-menu-section-{}", sec.id);
                    Some(Item::new(key, sec.title.clone()).on(move |s, _| s.command(cmd.clone())))
                })
                .collect();
            if !sub.is_empty() {
                sub.push(Item::separator());
            }
            let c = channel.clone();
            sub.push(
                Item::new("row-menu-new-section", "Create section")
                    .on(move |s, tx| s.ask_new_section(vec![c.clone()], tx)),
            );
            mv = mv.submenu(sub);
        }
        items.push(shared.star);
        items.push(mv);
        // Starred has Unstar for this.
        if editable && row.real_section(current).1 == SectionKind::Custom {
            let cmd = SectionDrop::Home.command(vec![channel.clone()]);
            items.push(
                Item::new("row-menu-home", "Remove from section")
                    .on(move |s, _| s.command(cmd.clone())),
            );
        }
        items.push(Item::separator());
        if row.vip_can_change {
            let (channel, vip) = (row.id.clone(), !row.vip);
            let label = if vip {
                "Add to VIPs"
            } else {
                "Remove from VIPs"
            };
            items.push(Item::new("row-menu-vip", label).on(move |s, _| {
                s.command(Command::Vip(VipCommand::SetDm {
                    channel: channel.clone(),
                    vip,
                }))
            }));
        }
        items.extend(
            shared
                .mute
                .into_iter()
                .flat_map(|(mute, levels)| [mute, levels]),
        );
        items.push(shared.copy);
        items.push(Item::separator());
        match leave_item(
            "row-menu-leave",
            &row.id,
            row.kind.is_channel(),
            row.kind == ChannelKind::PrivateChannel,
            row.can_leave(),
        ) {
            Some(leave) => items.push(leave),
            None => items.push(Item::new("row-menu-close", "Close conversation").on(
                move |s, _| {
                    s.command(Command::CloseConversation {
                        channel: channel.clone(),
                    })
                },
            )),
        }
        self.open_menu(menu(items));
    }

    /// The items of `row` that both menus have, keyed under `menu`.
    pub(super) fn shared_items(&self, menu: &str, row: &ChannelRow, view: &ViewState) -> Shared {
        let key = |item: &str| format!("{menu}-{item}");
        let noun = noun(row.kind);
        let channel = row.id.clone();
        let starred = row.starred;
        let label = if starred { "Unstar" } else { "Star" };
        let star = Item::new(key("star"), format!("{label} {noun}")).on_if(
            view.sections_editable,
            move |s, _| {
                s.command(Command::SetStarred {
                    channels: vec![channel.clone()],
                    starred: !starred,
                })
            },
        );
        let (name, link) = (row.copy_name(), channel_url(&view.workspace_url, &row.id));
        let copy = Item::new(key("copy"), "Copy").submenu(vec![
            Item::new(key("copy-name"), "Copy name")
                .on(move |s, tx| s.copy_confirmed(name.clone(), "Name copied", tx)),
            Item::new(key("copy-link"), "Copy link")
                .on(move |s, tx| s.copy_confirmed(link.clone(), "Link copied", tx)),
        ]);
        let mute = self.ws().and_then(|w| w.core.bell(&row.id)).map(|bell| {
            // Muted for good or for a while: Unmute ends both.
            let muted = bell.choice() == BellChoice::MuteAndHide;
            let label = if muted { "Unmute" } else { "Mute" };
            let c = row.id.clone();
            let mute =
                Item::new(key("mute"), format!("{label} {noun}")).on(move |s: &mut State, _| {
                    let channel = c.clone();
                    s.command(if muted {
                        Command::Unmute { channel }
                    } else {
                        Command::SetMuted {
                            channel,
                            muted: true,
                        }
                    })
                });
            let (mut sub, more) = bell_items(&row.id, &bell);
            sub.push(Item::separator());
            sub.extend(more);
            (
                mute,
                Item::new(key("notifications"), "Notifications").submenu(sub),
            )
        });
        Shared { star, mute, copy }
    }

    /// The menu of a top item: hide it, or choose all of them in Preferences.
    pub(super) fn open_top_menu(&mut self, kind: ViewKind, at: (f32, f32), by_key: bool) {
        let Some(slot) = TopSlot::of(kind) else {
            return;
        };
        let hide = move |s: &mut State, tx: &mut Tx| {
            if tx.focus_visible() {
                s.leave_top_item(kind, tx);
            }
            s.set_choices(|set| set.set_top_hidden(slot, true));
            say(moved_to_more_said(slot.label()), tx);
        };
        let items = vec![
            Item::new("top-menu-hide", format!("Hide {}", slot.label())).on(hide),
            Item::separator(),
            Item::new("top-menu-prefs", "Sidebar preferences").on(|s, tx| {
                s.open_prefs_at(prefs::SIDEBAR);
                s.blur_if_search_closed(tx);
            }),
        ];
        let menu = Menu::new("top-menu", Anchor::Point(at.0, at.1), items);
        let menu = menu.target(top_look(kind).0).of_sidebar();
        self.open_menu(if by_key { menu.keyed() } else { menu });
    }

    /// Right-click on a section header: Rename and Delete (custom sections), Create new
    /// section, Filter, Sort, Move up and down, Collapse all.
    pub(super) fn open_header_menu(&mut self, id: &str, at: (f32, f32), by_key: bool) {
        let view = self.view.clone();
        let Some(sec) = view.sections.iter().find(|s| s.id == id) else {
            return;
        };
        // "VIP unreads" is not arranged.
        if sec.kind == SectionKind::Vip {
            return;
        }
        let mut items = Vec::new();
        if sec.can_rename {
            let (id, name) = (sec.id.clone(), sec.title.clone());
            let emoji = sec.emoji.clone().unwrap_or_default();
            items.push(
                Item::new("section-menu-rename", "Rename section")
                    .on(move |s, tx| s.ask_rename_section(&id, &name, &emoji, tx)),
            );
        }
        if sec.can_delete {
            let id = sec.id.clone();
            items.push(
                Item::new("section-menu-delete", "Delete section")
                    .danger()
                    .on(move |s, tx| s.ask_delete_section(&id, tx)),
            );
        }
        if !items.is_empty() {
            items.push(Item::separator());
        }
        let find = sec.id.clone();
        items.push(
            Item::new("section-menu-find", "Find in section")
                .on(move |s, tx| s.open_section_find(&find, tx)),
        );
        let mut new = Item::new("section-menu-new", "Create section");
        if view.sections_editable {
            new = new.on(|s, tx| s.ask_new_section(Vec::new(), tx));
        }
        items.push(new);
        let section = sec.id.clone();
        let own = move |show| Command::SetSectionShow {
            section: section.clone(),
            show,
        };
        let same = own(None);
        let shared = view.show;
        let mut filters = vec![
            Item::new("section-menu-filter-same", "Same as sidebar")
                .checked(sec.show.is_none())
                .on(move |s, tx| {
                    s.command(same.clone());
                    say(show_said(shared), tx);
                }),
        ];
        filters.extend(filter_items("section-menu-filter", sec.show, |show| {
            own(Some(show))
        }));
        items.push(Item::new("section-menu-filter", "Filter").submenu(filters));
        let section = sec.id.clone();
        let own = move |sort| Command::SetSectionSort {
            section: section.clone(),
            sort,
        };
        let mut sorts = Vec::new();
        let mut ticked = sec.sort;
        if sec.kind == SectionKind::DirectMessages {
            // They do not follow the sidebar's sort: the start is Recent activity.
            ticked = Some(sec.effective_sort);
        } else {
            let same = own(None);
            let shared = view.sort;
            sorts.push(
                Item::new("section-menu-sort-same", "Same as sidebar")
                    .checked(sec.sort.is_none())
                    .on(move |s, tx| {
                        s.command(same.clone());
                        say(sort_said(shared), tx);
                    }),
            );
        }
        sorts.extend(sort_items("section-menu-sort", ticked, |sort| {
            own(Some(sort))
        }));
        items.push(Item::new("section-menu-sort", "Sort").submenu(sorts));
        for (key, label, up) in [
            ("section-menu-up", "Move section up", true),
            ("section-menu-down", "Move section down", false),
        ] {
            let mut item = Item::new(key, label);
            if let Some(cmd) = view.section_step(&sec.id, up) {
                item = item.on(move |s, _| s.command(cmd.clone()));
            }
            items.push(item);
        }
        let all = view.all_collapsed();
        let label = if all {
            "Expand all sections"
        } else {
            "Collapse all sections"
        };
        items.push(
            Item::new("section-menu-collapse", label).on(move |s, _| s.set_all_collapsed(!all)),
        );
        let menu = Menu::new("section-menu", Anchor::Point(at.0, at.1), items)
            .target(id)
            .of_sidebar();
        self.open_menu(if by_key { menu.keyed() } else { menu });
    }

    /// The "Create a section" form; `channels` move into the new section.
    pub(super) fn ask_new_section(&mut self, channels: Vec<String>, tx: &mut Tx) {
        let (initial, emoji) = self.section_form(FormKey::NewSection, "", "");
        let spec = form_modal::Spec {
            title: "Create a section".into(),
            label: "Section name".into(),
            placeholder: "e.g. Projects".into(),
            primary: "Create".into(),
            emoji: Some(emoji),
            initial,
            ..form_modal::Spec::default()
        };
        let submit: form_modal::Submit = Arc::new(move |s, _, name, _| {
            let emoji = s.form_emoji();
            s.command(Command::CreateSection {
                name,
                emoji,
                channels: channels.clone(),
            });
            s.close_form();
        });
        self.open_form(spec, submit, tx);
    }

    /// The "Rename section" form, with the current name and emoji.
    fn ask_rename_section(&mut self, id: &str, name: &str, emoji: &str, tx: &mut Tx) {
        let key = FormKey::Section(id.to_string());
        let (initial, emoji) = self.section_form(key, name, emoji);
        let spec = form_modal::Spec {
            title: "Rename section".into(),
            label: "Section name".into(),
            placeholder: "Section name".into(),
            primary: "Save".into(),
            emoji: Some(emoji),
            initial,
            ..form_modal::Spec::default()
        };
        let id = id.to_string();
        let submit: form_modal::Submit = Arc::new(move |s, _, name, _| {
            s.command(Command::RenameSection {
                id: id.clone(),
                name,
                emoji: s.form_emoji(),
            });
            s.close_form();
        });
        self.open_form(spec, submit, tx);
    }

    /// What a section form starts with: the refused name and emoji, else these.
    fn section_form(&mut self, key: FormKey, name: &str, emoji: &str) -> (String, String) {
        match self.take_refused(key) {
            Some(FormText::Section { name, emoji }) => (name, emoji),
            _ => (name.to_string(), emoji.to_string()),
        }
    }

    /// Opens the delete confirm, with Delete focused so Enter confirms.
    fn ask_delete_section(&mut self, id: &str, tx: &mut Tx) {
        self.menu = None;
        self.open.msg_focus = None;
        self.confirm_section = Some(id.to_string());
        tx.focus(modal::DELETE_SECTION_KEY, true);
    }

    pub(super) fn section_delete_confirmed(&mut self) {
        if let Some(id) = self.confirm_section.take() {
            self.command(Command::DeleteSection { id });
            self.focus_composer(self.pane(Slot::Channel));
        }
    }

    pub(super) fn cancel_section_delete(&mut self) {
        if self.confirm_section.take().is_some() {
            self.focus_composer(self.pane(Slot::Channel));
        }
    }
}
