//! A large demo workspace, for measuring:
//! `RUSTY_SLACK_DEMO_SIZE=joined=20000,users=50000,unread=1000,emoji=5000` makes the main demo
//! hold that many joined conversations, known users, unread conversations and custom emoji (each
//! a total; a part left out adds nothing). It also adds the four channels of [`BIG`]. Unset, the
//! demo is as always.

use super::*;

/// Totals to reach.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Size {
    pub joined: usize,
    pub users: usize,
    pub unread: usize,
    pub emoji: usize,
}

/// (id, name) of the channels whose newest message is hard to draw.
const BIG: [(&str, &str); 4] = [
    ("CSIZELONG", "size-long-message"),
    ("CSIZEWORD", "size-one-word"),
    ("CSIZECODE", "size-code-block"),
    ("CSIZEREACT", "size-reactions"),
];

const LONG: usize = 40_000;
const CODE_LINES: usize = 5_000;
const REACTIONS_ON_ONE: usize = 50;

pub(super) fn from_env() -> Option<Size> {
    std::env::var("RUSTY_SLACK_DEMO_SIZE")
        .ok()
        .map(|v| parse(&v))
}

/// `name=count` parts, comma separated; an unknown or unreadable one is left at zero.
fn parse(spec: &str) -> Size {
    let mut size = Size::default();
    for (name, n) in spec.split(',').filter_map(|p| p.split_once('=')) {
        let n = n.trim().parse().unwrap_or(0);
        match name.trim() {
            "joined" => size.joined = n,
            "users" => size.users = n,
            "unread" => size.unread = n,
            "emoji" => size.emoji = n,
            _ => {}
        }
    }
    size
}

/// Whether `id` is one [`extend`] made: simulated events stay out of them.
pub(super) fn added(id: &str) -> bool {
    id.get(1..5) == Some("SIZE")
}

/// The custom emoji past the demo's own `have`, every tenth an alias.
pub(super) fn emoji(size: Size, have: usize) -> impl Iterator<Item = (String, String)> {
    (0..size.emoji.saturating_sub(have)).map(|i| {
        let value = match i % 10 {
            9 => format!("alias:team-emoji-{:05}", i - 1),
            _ => format!("demo:emoji-size-{i}"),
        };
        (format!("team-emoji-{i:05}"), value)
    })
}

fn uid(i: usize) -> String {
    format!("USIZE{i:06}")
}

pub(super) fn extend(d: &mut Data, size: Size) {
    let end = end();
    let me = d.profile.self_id();
    let new_users = size.users.saturating_sub(d.users.len());
    d.users.extend((0..new_users).map(|i| UserRecord {
        id: uid(i),
        name: format!("user{i}"),
        real_name: format!("Test Person {i}"),
        display_name: format!("person{i}"),
        avatar_url: Some(format!("demo:avatar-{i}")),
        status_emoji: i.is_multiple_of(10).then(|| ":palm_tree:".into()),
        status_text: i.is_multiple_of(10).then(|| "Away for a while".into()),
        ..Default::default()
    }));
    let peer = |i: usize| match new_users {
        0 => "UDEMO1".to_string(),
        n => uid(i % n),
    };
    let had_unread = d.convs.iter().filter(|c| c.unread).count();
    let new = size.joined.saturating_sub(d.convs.len() + BIG.len());
    let unread = size.unread.saturating_sub(had_unread).min(new);
    let text = d.profile.texts;
    for i in 0..new {
        use ConversationKind::*;
        // Six in ten are channels, three DMs, one a group DM.
        let mut c = match i % 10 {
            0..=5 => conv(
                &format!("CSIZE{i:06}"),
                &format!("project-{i}-updates"),
                Channel,
            ),
            6..=8 => {
                let mut c = conv(&format!("DSIZE{i:06}"), "", Im);
                c.dm_peer = Some(peer(i));
                c
            }
            _ => {
                let mut c = conv(&format!("GSIZE{i:06}"), "", Mpim);
                c.mpim_members = (0..3).map(|k| peer(i + k)).collect();
                c
            }
        };
        let at = end - 3600 - i as i64 * 60;
        // Spread evenly over the new ones.
        if (i + 1) * unread / new > i * unread / new {
            let author = peer(i);
            let top = messages(text, &c.id, 4, &[&author], i as u64 + 1, at);
            c.unread = true;
            c.mentions = u32::from(i % 3 == 0);
            place(&mut c, &top, &[], 3, me);
            d.messages.extend(top);
        } else {
            c.latest_ts = Some(format!("{at}.000100"));
            c.last_read = c.latest_ts.clone();
        }
        d.convs.push(c);
    }
    big_channels(d, end);
}

fn big_channels(d: &mut Data, end: i64) {
    let text = d.profile.texts;
    let custom = |i: usize| format!("team-emoji-{:05}", i * 10);
    for (n, (id, name)) in BIG.into_iter().enumerate() {
        let mut c = conv(id, name, ConversationKind::Channel);
        let mut top = messages(
            text,
            id,
            40,
            &["UDEMO1", "UDEMO2"],
            90 + n as u64,
            end - 600,
        );
        let last = top.last_mut().expect("messages");
        match n {
            0 => {
                let words = "the invented report is ready and nothing else changed ";
                last.text = words.chars().cycle().take(LONG).collect();
            }
            1 => last.text = "x".repeat(LONG),
            2 => {
                let lines: String = (0..CODE_LINES)
                    .map(|i| format!("    let value_{i} = compute({i}); // invented\n"))
                    .collect();
                last.text = format!("```\n{lines}```");
            }
            _ => {
                last.reactions = (0..REACTIONS_ON_ONE)
                    .map(|i| reaction(&custom(i), &["UDEMO1", "UDEMO2"]))
                    .collect();
            }
        }
        place(&mut c, &top, &[], 0, d.profile.self_id());
        d.messages.extend(top);
        d.convs.push(c);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_size_spec_reaches_its_totals() {
        let size = parse("joined=200, users=50,unread=20,emoji=30,other=1,bad");
        let want = Size {
            joined: 200,
            users: 50,
            unread: 20,
            emoji: 30,
        };
        assert_eq!(size, want);
        assert_eq!(parse("joined=many"), Size::default());

        let mut d = build_for(DemoWorkspace::Main);
        extend(&mut d, size);
        assert_eq!(d.convs.len(), 200);
        assert_eq!(d.users.len(), 50);
        assert_eq!(d.convs.iter().filter(|c| c.unread).count(), 20);
        assert_eq!(emoji(size, 3).count(), 27);
    }
}
