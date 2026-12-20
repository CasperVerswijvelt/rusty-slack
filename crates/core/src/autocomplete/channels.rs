//! `#` rows: channels.

use super::{AcData, AcIcon, AcKind, AcRow, Entry, Insertion, score};

/// A channel the list can offer.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AcChannel {
    pub id: String,
    /// Without the `#`.
    pub name: String,
    pub private: bool,
    /// You are in it.
    pub member: bool,
    pub archived: bool,
}

/// Channels you are in, then the others, then archived ones; each by match, then name.
pub(super) fn entries(query: &str, data: &AcData) -> Vec<Entry> {
    let q = query.to_lowercase();
    let mut found: Vec<(u8, u8, String, &super::AcChannel)> = data
        .channels
        .iter()
        .filter_map(|c| {
            let class = if c.archived {
                2
            } else if c.member {
                0
            } else {
                1
            };
            Some((
                class,
                score(&q, &[&c.name], true)?,
                c.name.to_lowercase(),
                c,
            ))
        })
        .collect();
    found.sort_by(|a, b| (a.0, a.1, &a.2).cmp(&(b.0, b.1, &b.2)));
    found
        .into_iter()
        .map(|(class, _, _, c)| {
            let mut row = AcRow::new(
                format!("channel:{}", c.id),
                AcKind::Channel,
                c.name.clone(),
                AcIcon::Channel { private: c.private },
            );
            row.context = match class {
                2 => Some("Archived".into()),
                1 => Some("Not a member".into()),
                _ => None,
            };
            Entry {
                row,
                insertion: Insertion::Pill {
                    id: format!("channel:{}", c.id),
                    label: format!("#{}", c.name),
                    trailing_space: true,
                },
            }
        })
        .collect()
}
