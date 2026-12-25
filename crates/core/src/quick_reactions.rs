//! The three quick reaction chips (D19): your own three ([`OneClick`]), or the first of
//! Slack's frequently used emoji, read from the `frecency` pref, else `emoji_use`, padded with
//! Slack's defaults. Read only.

use crate::custom_emoji::CustomEmoji;
use crate::emoji_add::name_char;
use crate::emoji_names::{in_tone, standard};
use crate::mrkdwn::{EmojiRef, emoji_ref_with};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// How many chips the hover toolbar shows.
pub(crate) const COUNT: usize = 3;
/// Slack's list for someone with no history.
pub(crate) const DEFAULTS: [&str; COUNT] = ["slightly_smiling_face", "heart", "+1"];
/// The prefs to ask for.
pub(crate) const PREFS: [&str; 2] = ["frecency", "emoji_use"];

/// What the one-click reactions on a message are.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OneClick {
    #[default]
    MostUsed,
    /// Your own three, by name without skin tone.
    Own([String; COUNT]),
    /// Not shown.
    Off,
}

/// `name` without its skin tone.
pub fn base(name: &str) -> &str {
    name.split_once("::").map_or(name, |(base, _)| base)
}

impl OneClick {
    /// Your own three, starting as the ones that show (Slack's defaults where none do).
    pub fn own_from(shown: &[EmojiRef]) -> OneClick {
        OneClick::Own(std::array::from_fn(|i| {
            let name = shown.get(i).map_or(DEFAULTS[i], |e| base(&e.name));
            name.to_string()
        }))
    }

    /// Your own three with `name` in place `at`; unchanged when the set is not your own.
    pub fn with_slot(&self, at: usize, name: &str) -> OneClick {
        let mut set = self.clone();
        if let OneClick::Own(names) = &mut set
            && let Some(slot) = names.get_mut(at)
        {
            *slot = base(name).to_string();
        }
        set
    }
}

/// The buttons to draw, in skin tone `tone`. One of your own that does not exist (any more), or
/// stands there already, gives its place to a most used one.
pub(crate) fn shown(
    set: &OneClick,
    most_used: &[String],
    custom: &CustomEmoji,
    tone: Option<u8>,
) -> Vec<EmojiRef> {
    let used = || {
        let known = most_used.iter().map(String::as_str);
        known.chain(DEFAULTS)
    };
    let names: Vec<&str> = match set {
        OneClick::Off => Vec::new(),
        OneClick::MostUsed => used().take(COUNT).collect(),
        OneClick::Own(own) => {
            let exists = |n: &str| custom.resolve(n).is_some() || standard(n).is_some();
            let mut slots: [Option<&str>; COUNT] = [None; COUNT];
            for (i, name) in own.iter().enumerate() {
                if exists(name) && !slots.contains(&Some(name.as_str())) {
                    slots[i] = Some(name);
                }
            }
            for i in 0..COUNT {
                if slots[i].is_none() {
                    slots[i] = used().find(|n| !slots.iter().flatten().any(|s| base(s) == base(n)));
                }
            }
            slots.into_iter().flatten().collect()
        }
    };
    names
        .into_iter()
        .map(|n| in_tone(&emoji_ref_with(n, |c| custom.resolve(c)), tone, custom))
        .collect()
}

/// A pref value is JSON text; accept the parsed value too.
fn json(v: &Value) -> Option<Value> {
    match v {
        Value::String(s) => serde_json::from_str(s).ok(),
        other => Some(other.clone()),
    }
}

fn valid(name: &str) -> bool {
    // `+` and `'` are in standard names.
    !name.is_empty() && name.chars().all(|c| name_char(c) || "+'".contains(c))
}

/// `frecency`: entries `{id: "E<name>", count, visits[]}`, in a list or under `emoji`.
fn frecency(v: &Value) -> Vec<(String, u64)> {
    let list = match v {
        Value::Array(a) => a,
        Value::Object(o) => match o.get("emoji") {
            Some(Value::Array(a)) => a,
            _ => return Vec::new(),
        },
        _ => return Vec::new(),
    };
    list.iter()
        .filter_map(|e| {
            let name = e.get("id")?.as_str()?.strip_prefix('E')?;
            let count = e.get("count").and_then(Value::as_u64).or_else(|| {
                e.get("visits")
                    .and_then(Value::as_array)
                    .map(|v| v.len() as u64)
            });
            valid(name).then(|| (name.to_string(), count.unwrap_or(0)))
        })
        .collect()
}

/// `emoji_use`: `{name: count}`.
fn emoji_use(v: &Value) -> Vec<(String, u64)> {
    let Value::Object(o) = v else {
        return Vec::new();
    };
    o.iter()
        .filter(|(n, _)| valid(n))
        .map(|(n, c)| (n.clone(), c.as_u64().unwrap_or(0)))
        .collect()
}

/// The three names: most used first, ties in the order Slack listed them.
pub(crate) fn from_prefs(prefs: &Map<String, Value>) -> Vec<String> {
    let mut used = prefs
        .get("frecency")
        .and_then(json)
        .map(|v| frecency(&v))
        .filter(|l| !l.is_empty())
        .or_else(|| prefs.get("emoji_use").and_then(json).map(|v| emoji_use(&v)))
        .unwrap_or_default();
    used.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
    let mut out: Vec<String> = Vec::new();
    let known = used
        .into_iter()
        .map(|(n, _)| n)
        .chain(DEFAULTS.iter().map(|d| d.to_string()));
    for name in known {
        if out.len() < COUNT && !out.contains(&name) {
            out.push(name);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::custom_emoji::CustomEmoji;

    fn names(of: &[EmojiRef]) -> Vec<&str> {
        of.iter().map(|e| e.name.as_str()).collect()
    }

    fn own(of: [&str; COUNT]) -> OneClick {
        OneClick::Own(of.map(str::to_string))
    }

    #[test]
    fn the_set_is_most_used_your_own_or_none() {
        let used = ["tada", "heart", "+1"].map(str::to_string);
        let custom =
            CustomEmoji::from_pairs([("parrot".to_string(), "https://x/p.gif".to_string())]);
        let at = |set: &OneClick, tone| shown(set, &used, &custom, tone);
        assert_eq!(names(&at(&OneClick::MostUsed, None)), used);
        assert_eq!(
            names(&at(&own(["eyes", "parrot", "fire"]), None)),
            ["eyes", "parrot", "fire"]
        );
        assert!(at(&OneClick::Off, None).is_empty());
        // The chosen three carry the tone.
        assert_eq!(
            names(&at(&own(["wave", "parrot", "+1"]), Some(4))),
            ["wave::skin-tone-4", "parrot", "+1::skin-tone-4"]
        );
    }

    #[test]
    fn a_removed_or_repeated_own_emoji_falls_back_to_a_most_used_one() {
        let used = ["tada", "heart", "+1"].map(str::to_string);
        let custom = CustomEmoji::default();
        let at = |set| shown(&set, &used, &custom, None);
        assert_eq!(
            names(&at(own(["gone", "tada", "fire"]))),
            ["heart", "tada", "fire"]
        );
        assert_eq!(
            names(&at(own(["fire", "fire", "gone"]))),
            ["fire", "tada", "heart"]
        );
    }

    #[test]
    fn custom_names_in_any_script_count_as_used() {
        let prefs = serde_json::json!({ "emoji_use": { "優勝": 5, "Not a name": 9 } });
        let most = from_prefs(prefs.as_object().unwrap());
        assert_eq!(most, ["優勝", "slightly_smiling_face", "heart"]);
    }

    #[test]
    fn own_starts_from_what_shows_and_keeps_base_names() {
        let custom = CustomEmoji::default();
        let used = ["+1", "heart", "tada"].map(str::to_string);
        let toned = shown(&OneClick::MostUsed, &used, &custom, Some(3));
        let set = OneClick::own_from(&toned);
        assert_eq!(set, own(["+1", "heart", "tada"]));
        assert_eq!(
            set.with_slot(1, "wave::skin-tone-2"),
            own(["+1", "wave", "tada"])
        );
        assert_eq!(OneClick::own_from(&[]), own(DEFAULTS));
    }
}
