//! The channel header's data: who is in the conversation (for the member stack and count) and
//! the header's own facts, so the app only draws them.

use crate::media::MediaKey;
use crate::model::Model;
use crate::sync::{ConvView, ViewState};
use crate::view::{ChannelKind, ChannelRow, initial};
use slack_api::Presence;
use slack_store::{ConversationKind, UserRecord};

/// Faces in the member stack.
pub const HEADER_FACES: usize = 3;

/// One face of the member stack.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeaderFace {
    pub user: String,
    pub avatar: Option<MediaKey>,
    /// The tile's label until the picture shows.
    pub tile: String,
}

/// The open channel's people: Slack's count, and the first faces once its members are known
/// (the Members tab loads them; the header does not ask for them).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HeaderPeople {
    pub count: u32,
    pub faces: Vec<HeaderFace>,
}

/// What the header of the open conversation draws.
#[derive(Debug, Clone, PartialEq)]
pub struct ChannelHeader {
    pub id: String,
    pub title: String,
    /// A channel (public or private), not a direct message: it has a star, a topic and Leave.
    pub is_channel: bool,
    /// A private channel: leaving asks first.
    pub private: bool,
    /// Channels only; empty until read.
    pub topic: String,
    /// `None` when it cannot be starred (Slack's section list is unknown, or the conversation
    /// is not in the sidebar); else whether it is.
    pub starred: Option<bool>,
    /// People button: channels and group DMs with a known count; 0 hides it.
    pub member_count: u32,
    pub faces: Vec<HeaderFace>,
    /// A direct message's person: their id, avatar tile, presence and status.
    pub peer: Option<String>,
    pub avatar: Option<MediaKey>,
    pub tile: String,
    pub presence: Option<Presence>,
    pub status: Option<crate::StatusChip>,
    pub can_leave: bool,
    /// Unread or mentioned: "Mark as read" works.
    pub unread: bool,
}

impl ChannelHeader {
    /// The people button's name: "1 member", "3 members".
    pub fn members_label(&self) -> String {
        crate::details::member_count(self.member_count as usize)
    }
}

impl Model {
    /// The open conversation's kind, read from its record.
    pub(crate) fn selected_kind(&self) -> Option<ChannelKind> {
        let c = self
            .convs
            .iter()
            .find(|c| Some(&c.id) == self.open.selected.as_ref())?;
        Some(match c.kind {
            ConversationKind::Channel if c.is_private => ChannelKind::PrivateChannel,
            ConversationKind::Channel => ChannelKind::Channel,
            ConversationKind::Im => ChannelKind::Im,
            ConversationKind::Mpim => ChannelKind::Mpim,
        })
    }

    /// The open channel's people for the header.
    pub(crate) fn header_people(&self) -> HeaderPeople {
        let Some(facts) = self
            .open
            .selected
            .as_deref()
            .and_then(|c| self.details.facts.get(c))
        else {
            return HeaderPeople::default();
        };
        let faces = facts
            .members
            .iter()
            .flatten()
            .filter_map(|id| Some((id, self.users.get(id)?)))
            .filter(|(_, u)| !u.deleted)
            .take(HEADER_FACES)
            .map(|(id, u)| face(id, u, self.display.names))
            .collect();
        HeaderPeople {
            count: facts.count,
            faces,
        }
    }
}

fn face(id: &str, u: &UserRecord, form: crate::NameForm) -> HeaderFace {
    HeaderFace {
        user: id.to_string(),
        avatar: u.avatar_url.clone().map(MediaKey),
        tile: initial(form.of(u)),
    }
}

/// The app's display name.
pub const APP_NAME: &str = "Rusty Slack";

impl ViewState {
    /// The window's title, as Slack's: "dev (Channel) - Acme - Rusty Slack". `pane` names what
    /// shows in place of the conversation. Parts that are not known are left out.
    pub fn window_title(&self, pane: Option<&str>) -> String {
        let shown = match pane {
            Some(p) => p.to_string(),
            None if self.open.thread_window => match &self.open.thread {
                Some(t) => format!("Thread in {}", t.title),
                None => "Thread".into(),
            },
            None if self.channel_title.is_empty() => String::new(),
            None if self.open_kind(&self.open).is_channel() => {
                let name = self.channel_title.trim_start_matches('#');
                format!("{name} (Channel)")
            }
            None => format!("{} (DM)", self.channel_title),
        };
        [shown.as_str(), &self.workspace_name, APP_NAME]
            .into_iter()
            .filter(|p| !p.is_empty())
            .collect::<Vec<_>>()
            .join(" - ")
    }

    /// The sidebar row of conversation `c`.
    pub(crate) fn open_row(&self, c: &ConvView) -> Option<&ChannelRow> {
        let id = c.selected.as_deref()?;
        self.sections
            .iter()
            .find_map(|s| s.rows.iter().find(|r| r.id == id))
    }

    /// The kind of conversation `c`.
    fn open_kind(&self, c: &ConvView) -> ChannelKind {
        c.selected_kind
            .or_else(|| self.open_row(c).map(|r| r.kind))
            .unwrap_or(ChannelKind::Channel)
    }

    /// The header of the open conversation; `None` when none is open.
    pub fn header(&self) -> Option<ChannelHeader> {
        self.header_of(&self.open)
    }

    /// The header of conversation `c`; `None` when it has none open.
    pub fn header_of(&self, c: &ConvView) -> Option<ChannelHeader> {
        let id = c.selected.as_deref()?;
        let found = self.open_row(c);
        let kind = self.open_kind(c);
        let channel = kind.is_channel();
        let dm = kind == ChannelKind::Im;
        Some(ChannelHeader {
            id: id.to_string(),
            // The lock stands for the "#" in a private channel.
            title: match kind {
                ChannelKind::PrivateChannel => c.channel_title.trim_start_matches('#').into(),
                _ => c.channel_title.clone(),
            },
            is_channel: channel,
            private: kind == ChannelKind::PrivateChannel,
            topic: if channel {
                c.channel_topic.clone()
            } else {
                String::new()
            },
            starred: found.filter(|_| self.sections_editable).map(|r| r.starred),
            member_count: match kind {
                ChannelKind::Mpim => found.map_or(0, |r| r.member_count),
                _ if channel => c.header_people.count,
                _ => 0,
            },
            faces: if channel {
                c.header_people.faces.clone()
            } else {
                Vec::new()
            },
            peer: c.selected_peer.clone().filter(|_| dm),
            avatar: found.filter(|_| dm).and_then(|r| r.avatar.clone()),
            tile: found.map(|r| r.tile_label()).unwrap_or_default(),
            presence: c.selected_presence.filter(|_| dm),
            status: found.filter(|_| dm).and_then(|r| r.status.clone()),
            can_leave: channel && found.is_some_and(|r| r.can_leave()),
            unread: found.is_some_and(|r| r.unread || r.mentions > 0),
        })
    }
}

/// How many of `widths` (side by side, `gap` apart, in order) fit in `avail`: the first that does
/// not fit ends the list, so the shown ones are always a prefix. A width of 0 is an item layout
/// has not measured yet. No measured room (`avail` 0 or less) shows all.
pub fn fit_leading(widths: &[f32], gap: f32, avail: f32) -> usize {
    if avail <= 0.0 {
        return widths.len();
    }
    let mut used = 0.0;
    widths
        .iter()
        .take_while(|w| {
            used += **w + if used > 0.0 { gap } else { 0.0 };
            used <= avail + 0.01
        })
        .count()
}

/// What a title row has room for beside the conversation's whole name.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TitleRoom {
    pub topic: bool,
    pub huddle: bool,
}

/// The least width a topic is worth showing at.
const TOPIC_MIN: f32 = 80.0;

/// The topic goes first, then the huddle button, before the name is cut. `fixed` is what the row
/// always takes, `controls` every control's width with the gaps, huddle among them. Both show
/// until the row and the name are measured.
pub fn title_room(row: f32, fixed: f32, name: f32, controls: f32) -> TitleRoom {
    let spare = if row > 0.0 && name > 0.0 {
        row - fixed - name - controls
    } else {
        f32::INFINITY
    };
    TitleRoom {
        topic: spare >= TOPIC_MIN,
        huddle: spare >= 0.0,
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::ConvView;
    use crate::view::SidebarSection;
    use crate::view_sidebar::SectionKind;

    pub(crate) fn row(id: &str, name: &str, kind: ChannelKind) -> ChannelRow {
        ChannelRow {
            id: id.into(),
            peer: None,
            name: name.into(),
            kind,
            unread: false,
            mentions: 0,
            avatar: None,
            has_draft: false,
            last_activity: None,
            member_count: 0,
            muted: false,
            presence: None,
            out_of_sight: false,
            starred: false,
            status: None,
            a11y_label: String::new(),
            general: false,
            second_name: String::new(),
            search_name: String::new(),
            last_message: String::new(),
            aliases: Vec::new(),
            home: SectionKind::Channels,
            vip: false,
            vip_can_change: false,
            lifted_from: None,
        }
    }

    pub(crate) fn view(rows: Vec<ChannelRow>, selected: &str) -> ViewState {
        ViewState {
            sections: vec![SidebarSection {
                title: "Channels".into(),
                rows,
                id: "channels".into(),
                kind: SectionKind::Channels,
                collapsed: false,
                show: None,
                effective_show: Default::default(),
                can_rename: false,
                can_delete: false,
                emoji: None,
                sort: None,
                effective_sort: Default::default(),
                can_move_up: false,
                can_move_down: false,
            }],
            sections_editable: true,
            open: ConvView {
                selected: Some(selected.into()),
                channel_title: "#dev".into(),
                channel_topic: "Ship it".into(),
                header_people: HeaderPeople {
                    count: 12,
                    faces: Vec::new(),
                },
                ..Default::default()
            },
            ..Default::default()
        }
    }

    #[test]
    fn window_title_names_pane_workspace_and_app() {
        let mut v = view(Vec::new(), "C1");
        v.workspace_name = "Acme".into();
        assert_eq!(v.window_title(None), "dev (Channel) - Acme - Rusty Slack");
        assert_eq!(
            v.window_title(Some("Threads")),
            "Threads - Acme - Rusty Slack"
        );
        v.channel_title = "Ann".into();
        v.selected_kind = Some(ChannelKind::Im);
        assert_eq!(v.window_title(None), "Ann (DM) - Acme - Rusty Slack");
        assert_eq!(ViewState::default().window_title(None), "Rusty Slack");
    }

    #[test]
    fn nothing_open_has_no_header() {
        assert_eq!(ViewState::default().header(), None);
    }

    #[test]
    fn channel_header_has_topic_count_and_star() {
        let mut r = row("C1", "dev", ChannelKind::Channel);
        r.starred = true;
        let h = view(vec![r], "C1").header().unwrap();
        assert_eq!(h.topic, "Ship it");
        assert_eq!(h.member_count, 12);
        assert_eq!(h.starred, Some(true));
        assert!(h.can_leave);
    }

    #[test]
    fn star_needs_sections_and_a_sidebar_row() {
        let rows = vec![row("C1", "dev", ChannelKind::Channel)];
        let mut v = view(rows, "C1");
        v.sections_editable = false;
        assert_eq!(v.header().unwrap().starred, None);
        let v = view(Vec::new(), "C9");
        let h = v.header().unwrap();
        assert_eq!((h.starred, h.can_leave), (None, false));
        assert!(h.is_channel);
    }

    #[test]
    fn closed_dm_without_a_row_is_not_a_channel() {
        let mut v = view(Vec::new(), "D1");
        v.selected_kind = Some(ChannelKind::Im);
        let h = v.header().unwrap();
        assert_eq!((h.is_channel, h.can_leave), (false, false));
        assert_eq!(h.topic, "");
        v.selected_kind = Some(ChannelKind::PrivateChannel);
        let h = v.header().unwrap();
        assert!(h.is_channel && h.private);
    }

    #[test]
    fn a_private_channel_is_titled_without_the_hash() {
        let mut v = view(Vec::new(), "G1");
        v.selected_kind = Some(ChannelKind::PrivateChannel);
        v.channel_title = "#secret".into();
        assert_eq!(v.header().unwrap().title, "secret");
        v.selected_kind = Some(ChannelKind::Channel);
        assert_eq!(v.header().unwrap().title, "#secret");
    }

    #[test]
    fn one_member_is_singular() {
        let mut h = view(vec![row("C1", "x", ChannelKind::Channel)], "C1")
            .header()
            .unwrap();
        h.member_count = 1;
        assert_eq!(h.members_label(), "1 member");
        h.member_count = 2;
        assert_eq!(h.members_label(), "2 members");
    }

    #[test]
    fn general_cannot_be_left() {
        let mut r = row("C1", "general", ChannelKind::Channel);
        r.general = true;
        assert!(!view(vec![r], "C1").header().unwrap().can_leave);
    }

    #[test]
    fn dm_header_has_no_topic_or_stack() {
        let r = row("D1", "Ann", ChannelKind::Im);
        let mut v = view(vec![r], "D1");
        v.selected_presence = Some(Presence::Active);
        let h = v.header().unwrap();
        assert_eq!((h.topic.as_str(), h.member_count), ("", 0));
        assert_eq!(h.presence, Some(Presence::Active));
        assert_eq!(h.tile, "A");
    }

    #[test]
    fn only_a_dm_header_names_its_person() {
        let peer = |kind| {
            let mut v = view(vec![row("C1", "x", kind)], "C1");
            v.selected_peer = Some("U1".into());
            v.header().unwrap().peer
        };
        assert_eq!(peer(ChannelKind::Im).as_deref(), Some("U1"));
        assert_eq!(peer(ChannelKind::Channel), None);
    }

    #[test]
    fn group_dm_counts_its_row_people() {
        let mut r = row("G1", "Ann, Bob", ChannelKind::Mpim);
        r.member_count = 3;
        let h = view(vec![r], "G1").header().unwrap();
        assert_eq!(h.member_count, 3);
        assert_eq!(h.tile, "3");
    }

    #[test]
    fn unread_row_offers_mark_as_read() {
        let mut r = row("C1", "dev", ChannelKind::Channel);
        r.mentions = 1;
        assert!(view(vec![r], "C1").header().unwrap().unread);
    }

    #[test]
    fn fit_leading_keeps_a_prefix_that_fits() {
        use super::fit_leading;
        assert_eq!(fit_leading(&[40.0, 40.0, 40.0], 6.0, 140.0), 3);
        // 40 + 6 + 40 = 86 fits; the third would end at 132.
        assert_eq!(fit_leading(&[40.0, 40.0, 40.0], 6.0, 131.0), 2);
        assert_eq!(fit_leading(&[40.0, 40.0, 40.0], 6.0, 85.0), 1);
        assert_eq!(fit_leading(&[40.0, 40.0], 6.0, 39.0), 0);
        // A small item after one that did not fit stays out: the order is kept.
        assert_eq!(fit_leading(&[100.0, 10.0], 6.0, 60.0), 0);
    }

    #[test]
    fn the_topic_and_then_the_huddle_give_way_to_the_name() {
        use super::title_room;
        // 100 fixed, a 120 name and 200 of controls: 420 holds them with no topic.
        for (row, topic, huddle) in [
            (900.0, true, true),
            (500.0, true, true),
            (499.0, false, true),
            (420.0, false, true),
            (419.0, false, false),
            // Not measured yet.
            (0.0, true, true),
        ] {
            let got = title_room(row, 100.0, 120.0, 200.0);
            assert_eq!((got.topic, got.huddle), (topic, huddle), "{row}");
        }
        let unnamed = title_room(300.0, 100.0, 0.0, 200.0);
        assert!(unnamed.topic && unnamed.huddle);
    }

    #[test]
    fn fit_leading_shows_all_before_layout_has_measured() {
        use super::fit_leading;
        assert_eq!(fit_leading(&[40.0, 40.0], 6.0, 0.0), 2);
        assert_eq!(fit_leading(&[0.0, 0.0], 6.0, 10.0), 2);
    }
}
