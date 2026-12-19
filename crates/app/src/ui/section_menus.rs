//! The sidebar's organising actions: the row menu (D19), the section header menu, the section
//! forms and the delete confirm. Core decides what is allowed (`SidebarSection.can_*`,
//! `ViewState.sections_editable`); this builds the menus and sends the commands.

use super::{
    State, form_modal,
    menu::{Anchor, Item, Menu},
    modal,
    theme::z,
};
use rune::Tx;
use rune_kit::Placement;
use slack_core::{ChannelKind, ChannelRow, Command, SectionKind, Sort};
use std::sync::Arc;

/// "Leave channel" for a channel row (danger). `#general` shows it disabled: Slack refuses it.
/// `None` for a DM, which is closed, not left.
pub(super) fn leave_item(key: &str, row: &ChannelRow) -> Option<Item> {
    if !matches!(row.kind, ChannelKind::Channel | ChannelKind::PrivateChannel) {
        return None;
    }
    let item = Item::new(key, "Leave channel").danger();
    Some(if row.can_leave() {
        let channel = row.id.clone();
        item.on(move |s, _| {
            s.command(Command::Leave {
                channel: channel.clone(),
            })
        })
    } else {
        item
    })
}

impl State {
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

    /// Right-click on a conversation row: Mark as read (when unread), Star, Move to.
    pub(super) fn open_row_menu(&mut self, id: &str, at: (f32, f32)) {
        let view = self.view.clone();
        let Some((current, row)) = view.sections.iter().find_map(|sec| {
            sec.rows
                .iter()
                .find(|r| r.id == id)
                .map(|r| (sec.id.as_str(), r))
        }) else {
            return;
        };
        let editable = view.sections_editable;
        let channel = row.id.clone();
        let mut items = Vec::new();
        if row.unread || row.mentions > 0 {
            let channel = channel.clone();
            items.push(Item::new("row-menu-read", "Mark as read").on(move |s, _| {
                s.command(Command::MarkRead {
                    channel: channel.clone(),
                })
            }));
        }
        let noun = match row.kind {
            ChannelKind::Im | ChannelKind::Mpim => "conversation",
            ChannelKind::Channel | ChannelKind::PrivateChannel => "channel",
        };
        let starred = row.starred;
        let label = if starred { "Unstar" } else { "Star" };
        let mut star = Item::new("row-menu-star", format!("{label} {noun}"));
        let mut mv = Item::new("row-menu-move", "Move to");
        // Without Slack's section list (fallback) these have no action: they render disabled.
        if editable {
            let c = channel.clone();
            star = star.on(move |s, _| {
                s.command(Command::SetStarred {
                    channel: c.clone(),
                    starred: !starred,
                })
            });
            let mut sub: Vec<Item> = view
                .sections
                .iter()
                .filter(|sec| {
                    (sec.kind == SectionKind::Custom || sec.kind == row.default_section())
                        && sec.id != current
                })
                .map(|sec| {
                    let (c, section) = (channel.clone(), sec.id.clone());
                    Item::new(format!("row-menu-section-{}", sec.id), sec.title.clone()).on(
                        move |s, _| {
                            s.command(Command::MoveToSection {
                                channel: c.clone(),
                                section: section.clone(),
                            })
                        },
                    )
                })
                .collect();
            if !sub.is_empty() {
                sub.push(Item::separator());
            }
            let c = channel.clone();
            sub.push(
                Item::new("row-menu-new-section", "New section\u{2026}")
                    .on(move |s, tx| s.ask_new_section(Some(c.clone()), tx)),
            );
            mv = mv.submenu(sub);
        }
        items.push(star);
        items.push(mv);
        if let Some(leave) = leave_item("row-menu-leave", row) {
            items.push(Item::separator());
            items.push(leave);
        }
        self.open_menu(Menu::new("row-menu", Anchor::Point(at.0, at.1), items).target(id));
    }

    /// The channel name in the header: a menu with Leave channel.
    pub(super) fn open_channel_menu(&mut self, id: &str) {
        let view = self.view.clone();
        let row = view
            .sections
            .iter()
            .flat_map(|s| &s.rows)
            .find(|r| r.id == id);
        let Some(leave) = row.and_then(|r| leave_item("header-menu-leave", r)) else {
            return;
        };
        let anchor = Anchor::Element {
            key: "header-name".into(),
            placement: Placement::BottomStart,
            gap: z(4.0),
        };
        self.open_menu(Menu::new("header-menu", anchor, vec![leave]));
    }

    /// Right-click on a section header: Rename and Delete (custom sections), Create new
    /// section, Sort, Collapse all.
    pub(super) fn open_header_menu(&mut self, id: &str, at: (f32, f32)) {
        let view = self.view.clone();
        let Some(sec) = view.sections.iter().find(|s| s.id == id) else {
            return;
        };
        let mut items = Vec::new();
        if sec.can_rename {
            let (id, name) = (sec.id.clone(), sec.title.clone());
            items.push(
                Item::new("section-menu-rename", "Rename section")
                    .on(move |s, tx| s.ask_rename_section(&id, &name, tx)),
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
        let mut new = Item::new("section-menu-new", "Create new section");
        if view.sections_editable {
            new = new.on(|s, tx| s.ask_new_section(None, tx));
        }
        items.push(new);
        let sort_item = |key: &str, label: &str, sort: Sort| {
            Item::new(key, label)
                .checked(view.sort == sort)
                .on(move |s, _| s.command(Command::SetSort(sort)))
        };
        items.push(Item::new("section-menu-sort", "Sort").submenu(vec![
            sort_item(
                "section-menu-sort-alpha",
                "Alphabetical",
                Sort::Alphabetical,
            ),
            sort_item("section-menu-sort-recent", "Recent activity", Sort::Recent),
        ]));
        let all = view.sections.iter().all(|s| s.collapsed);
        let label = if all {
            "Expand all sections"
        } else {
            "Collapse all sections"
        };
        items.push(
            Item::new("section-menu-collapse", label).on(move |s, _| s.set_all_collapsed(!all)),
        );
        self.open_menu(Menu::new("section-menu", Anchor::Point(at.0, at.1), items).target(id));
    }

    /// The "Create a section" form; with `with_channel` that conversation moves into it.
    fn ask_new_section(&mut self, with_channel: Option<String>, tx: &mut Tx) {
        let spec = form_modal::Spec {
            title: "Create a section".into(),
            label: "Section name".into(),
            placeholder: "e.g. Projects".into(),
            primary: "Create".into(),
            toggle: None,
            ..form_modal::Spec::default()
        };
        let submit: form_modal::Submit = Arc::new(move |s, _, name, _| {
            s.command(Command::CreateSection {
                name,
                with_channel: with_channel.clone(),
            });
            s.close_form();
        });
        self.open_form(spec, submit, tx);
    }

    /// The "Rename section" form, with the current name in the field.
    fn ask_rename_section(&mut self, id: &str, name: &str, tx: &mut Tx) {
        let spec = form_modal::Spec {
            title: "Rename section".into(),
            label: "Section name".into(),
            placeholder: "Section name".into(),
            primary: "Save".into(),
            toggle: None,
            initial: name.to_string(),
            ..form_modal::Spec::default()
        };
        let id = id.to_string();
        let submit: form_modal::Submit = Arc::new(move |s, _, name, _| {
            s.command(Command::RenameSection {
                id: id.clone(),
                name,
            });
            s.close_form();
        });
        self.open_form(spec, submit, tx);
    }

    /// Opens the delete confirm, with Delete focused so Enter confirms.
    fn ask_delete_section(&mut self, id: &str, tx: &mut Tx) {
        self.menu = None;
        self.msg_focus = None;
        self.confirm_section = Some(id.to_string());
        tx.focus(modal::DELETE_SECTION_KEY, true);
    }

    pub(super) fn section_delete_confirmed(&mut self) {
        if let Some(id) = self.confirm_section.take() {
            self.command(Command::DeleteSection { id });
            self.focus_composer(super::Pane::Channel);
        }
    }

    pub(super) fn cancel_section_delete(&mut self) {
        if self.confirm_section.take().is_some() {
            self.focus_composer(super::Pane::Channel);
        }
    }
}
