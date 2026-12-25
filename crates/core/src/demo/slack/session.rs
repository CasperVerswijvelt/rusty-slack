//! Session-level reads: the realtime stream, boot data and counts.

use super::*;

impl DemoSource {
    pub(super) fn realtime_stream(&self) -> Option<Realtime> {
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        // Connected at once: no "Connecting" banner.
        let _ = tx.send(GatewayEvent::Connected);
        let (sender, frames) = GatewaySender::recording();
        let mut sim = self.sim.lock().unwrap();
        // Everyone's presence, sent up front as Slack answers the `presence_query` (the demo
        // drops outgoing frames, so it cannot wait for the query).
        for p in [Presence::Active, Presence::Away] {
            let users = self
                .p
                .users
                .iter()
                .zip(&sim.presence)
                .filter(|(_, q)| **q == p)
                .map(|(u, _)| u.0.to_string())
                .collect();
            let _ = tx.send(GatewayEvent::Event(Event::PresenceChange {
                users,
                presence: p,
            }));
        }
        for (user, presence) in super::channels::dm_peers_presence() {
            let _ = tx.send(GatewayEvent::Event(Event::PresenceChange {
                users: vec![user.into()],
                presence,
            }));
        }
        sim.tx = Some(tx);
        sim.frames = Some(frames);
        Some(Realtime::from_channel(rx).with_sender(sender))
    }

    pub(super) fn boot(&self) -> slack_api::Result<slack_api::UserBoot> {
        let me = self.read(|s| s.users(&[self.p.self_id().to_string()]))?;
        let me = me
            .into_iter()
            .next()
            // An admin, so the demo shows what admins may do (remove people from a channel).
            .map(|u| slack_api::User {
                is_admin: true,
                ..api_user(u)
            })
            .ok_or(slack_api::Error::InvalidAuth)?;
        let mut boot = slack_api::UserBoot {
            self_user: me,
            team: Team {
                id: self.p.team_id.into(),
                name: self.p.name.into(),
                domain: None,
                url: None,
                icon: None,
            },
            channels: Vec::new(),
            ims: Vec::new(),
            mpims: Vec::new(),
            is_open: Vec::new(),
            muted: self.notify.muted(),
            channel_sort: None,
            sidebar_behavior: None,
            enterprise_id: None,
            notify_prefs: self.notify.prefs(),
        };
        for c in self.convs()? {
            let open = self.channels.is_open(&c);
            let mut c = api_conv(c, self.p.self_id());
            c.is_archived = self.archived_demo(&c.id);
            if c.kind != slack_api::ConversationKind::Channel {
                c.is_open = Some(open);
                boot.is_open.extend(open.then(|| c.id.clone()));
            }
            match c.kind {
                slack_api::ConversationKind::Channel => boot.channels.push(c),
                slack_api::ConversationKind::Im => boot.ims.push(c),
                slack_api::ConversationKind::Mpim => boot.mpims.push(c),
            }
        }
        Ok(boot)
    }

    pub(super) fn conv_counts(&self) -> slack_api::Result<Counts> {
        let mut counts = Counts {
            channels: Vec::new(),
            mpims: Vec::new(),
            ims: Vec::new(),
            threads: Default::default(),
        };
        for c in self.convs()? {
            let n = ConversationCounts {
                id: c.id,
                has_unreads: c.unread,
                mention_count: c.mentions,
                latest: c.latest_ts,
                last_read: c.last_read,
            };
            match c.kind {
                ConversationKind::Channel => counts.channels.push(n),
                ConversationKind::Im => counts.ims.push(n),
                ConversationKind::Mpim => counts.mpims.push(n),
            }
        }
        Ok(counts)
    }
}
