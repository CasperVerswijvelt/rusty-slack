//! What the channel browser shows: which channels pass its choices, and in what order.

use slack_api::ChannelInfo;
use std::cmp::Ordering;
use std::collections::HashMap;

use super::BrowserRow;

/// The order of the browser's rows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum BrowseSort {
    #[default]
    NameAsc,
    NameDesc,
    Newest,
    Oldest,
    MostMembers,
    FewestMembers,
}

impl BrowseSort {
    pub const ALL: [BrowseSort; 6] = [
        Self::NameAsc,
        Self::NameDesc,
        Self::Newest,
        Self::Oldest,
        Self::MostMembers,
        Self::FewestMembers,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::NameAsc => "A to Z",
            Self::NameDesc => "Z to A",
            Self::Newest => "Newest channel",
            Self::Oldest => "Oldest channel",
            Self::MostMembers => "Most members",
            Self::FewestMembers => "Fewest members",
        }
    }
}

/// Which channels the browser lists. Only `Archived` lists archived ones.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum BrowseKind {
    #[default]
    All,
    Public,
    Private,
    Archived,
}

impl BrowseKind {
    pub const ALL: [BrowseKind; 4] = [Self::All, Self::Public, Self::Private, Self::Archived];

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "Any type",
            Self::Public => "Public",
            Self::Private => "Private",
            Self::Archived => "Archived",
        }
    }
}

/// The browser's sort and filters. They last until the app quits, per workspace.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BrowseChoices {
    pub sort: BrowseSort,
    pub kind: BrowseKind,
    /// Leaves out the channels in your sidebar.
    pub hide_mine: bool,
}

impl BrowseChoices {
    /// Whether "Clear filters" would change anything. The sort is not a filter.
    pub fn filtered(self) -> bool {
        self.kind != BrowseKind::All || self.hide_mine
    }

    /// Whether `c` passes the filters. A private channel that is not archived must be in the
    /// sidebar: one you left since the list loaded cannot be joined again.
    fn takes(self, c: &ChannelInfo, mine: bool) -> bool {
        let archived = self.kind == BrowseKind::Archived;
        if c.is_archived != archived || (self.hide_mine && mine) {
            return false;
        }
        match self.kind {
            BrowseKind::Archived => true,
            BrowseKind::All => !c.is_private || mine,
            BrowseKind::Public => !c.is_private,
            BrowseKind::Private => c.is_private && mine,
        }
    }

    /// What the list says when nothing passes.
    pub(super) fn empty_line(self, query: &str) -> String {
        let kind = match self.kind {
            BrowseKind::All => "",
            BrowseKind::Public => "public ",
            BrowseKind::Private => "private ",
            BrowseKind::Archived => "archived ",
        };
        let query = query.trim();
        let others = if self.hide_mine {
            " you haven\u{2019}t joined"
        } else {
            ""
        };
        if !query.is_empty() {
            format!("No {kind}channels{others} match \u{201c}{query}\u{201d}")
        } else if self.filtered() {
            format!("No {kind}channels{others}")
        } else {
            "No channels to browse".into()
        }
    }
}

/// `a` against `b`, an unknown value after any known one whichever way the known ones go.
fn known_first<T: Ord>(a: Option<T>, b: Option<T>, descending: bool) -> Ordering {
    match (a, b) {
        (Some(a), Some(b)) if descending => b.cmp(&a),
        (Some(a), Some(b)) => a.cmp(&b),
        (a, b) => b.is_some().cmp(&a.is_some()),
    }
}

/// The order of two channels named `a.0` and `b.0`; ties go by name, then id.
fn order(sort: BrowseSort, a: (&str, &ChannelInfo), b: (&str, &ChannelInfo)) -> Ordering {
    let ((an, a), (bn, b)) = (a, b);
    let first = match sort {
        BrowseSort::NameAsc => Ordering::Equal,
        BrowseSort::NameDesc => bn.cmp(an),
        BrowseSort::Newest => known_first(a.created, b.created, true),
        BrowseSort::Oldest => known_first(a.created, b.created, false),
        BrowseSort::MostMembers => known_first(a.num_members, b.num_members, true),
        BrowseSort::FewestMembers => known_first(a.num_members, b.num_members, false),
    };
    first.then_with(|| (an, &a.id).cmp(&(bn, &b.id)))
}

/// The browser rows of `list` for `query` and `choices`: channels whose name contains the query
/// (any case) first, then those whose topic or purpose does, each in the chosen order. One of
/// yours goes by its name in `joined`: `list` loads once and may hold an older one.
pub(crate) fn browser_rows<'a>(
    list: impl IntoIterator<Item = &'a ChannelInfo>,
    query: &str,
    joined: &HashMap<&str, &str>,
    choices: BrowseChoices,
) -> Vec<BrowserRow> {
    let q = query.trim().to_lowercase();
    let has = |s: &Option<String>| s.as_ref().is_some_and(|s| s.to_lowercase().contains(&q));
    let mut hits: Vec<(bool, &str, &ChannelInfo)> = list
        .into_iter()
        .filter(|c| choices.takes(c, joined.contains_key(c.id.as_str())))
        .filter_map(|c| {
            let known = joined.get(c.id.as_str()).filter(|n| !n.is_empty());
            let name = known.copied().unwrap_or(&c.name);
            if name.to_lowercase().contains(&q) {
                Some((false, name, c))
            } else if has(&c.topic) || has(&c.purpose) {
                Some((true, name, c))
            } else {
                None
            }
        })
        .collect();
    hits.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then_with(|| order(choices.sort, (a.1, a.2), (b.1, b.2)))
    });
    hits.into_iter()
        .map(|(_, name, c)| BrowserRow {
            id: c.id.clone(),
            name: name.into(),
            private: c.is_private,
            archived: c.is_archived,
            joined: joined.contains_key(c.id.as_str()),
            members: match c.num_members {
                Some(1) => "1 member".into(),
                Some(n) => format!("{n} members"),
                None => String::new(),
            },
            topic: c
                .topic
                .clone()
                .or_else(|| c.purpose.clone())
                .unwrap_or_default(),
        })
        .collect()
}

/// "1 channel", "14 channels".
pub(super) fn count_label(n: usize) -> String {
    match n {
        1 => "1 channel".into(),
        n => format!("{n} channels"),
    }
}
