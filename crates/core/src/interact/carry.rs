//! Keeping a choice when an app replaces the element it was made in.

use super::{Choice, Found, Held, OptionKey, option, own_options};
use slack_store::{ElementOptionRecord, ElementRecord};

/// What is held of `old`, for `new` that stands in its place. Options are found again by what
/// they are, not by position; those that are gone are left out. `None` when nothing is left, or
/// `new` is another kind of element.
pub(crate) fn carried(old: &ElementRecord, new: &ElementRecord, held: &Held) -> Option<Held> {
    use ElementRecord as E;
    let same_kind = match (old, new) {
        (E::Select(a), E::Select(b)) => a.wire_type() == b.wire_type(),
        (E::Picker(a), E::Picker(b)) => a.kind == b.kind,
        (E::Choices(a), E::Choices(b)) => a.radio == b.radio,
        _ => false,
    };
    let choice = match held.choice.as_ref().filter(|_| same_kind)? {
        Choice::Options(keys) if !keys.is_empty() => {
            let kept: Vec<_> = keys
                .iter()
                .filter_map(|k| moved(old, new, *k, &held.found))
                .collect();
            if kept.is_empty() {
                return None;
            }
            Choice::Options(kept)
        }
        choice => choice.clone(),
    };
    Some(Held {
        choice: Some(choice),
        found: held.found.clone(),
        labels: held.labels.clone(),
    })
}

fn moved(
    old: &ElementRecord,
    new: &ElementRecord,
    key: OptionKey,
    found: &Found,
) -> Option<OptionKey> {
    if matches!(key, OptionKey::Found { .. }) {
        return Some(key);
    }
    let was = option(old, key, found)?;
    let same =
        |o: &ElementOptionRecord| o.raw == was.raw || (o.value.is_some() && o.value == was.value);
    own_options(new)
        .position(same)
        .map(OptionKey::Own)
        .or_else(|| {
            (0..)
                .map(OptionKey::Initial)
                .map_while(|k| Some((k, option(new, k, found)?)))
                .find(|(_, o)| same(o))
                .map(|(k, _)| k)
        })
}
