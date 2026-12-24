//! Who carries a name, and so what a search writes to mean one of them.

use crate::display::NameForm;
use slack_store::UserRecord;
use std::collections::{HashMap, HashSet};

/// The ids carrying each name (lower case): handle, display name or real name.
#[derive(Default)]
pub(crate) struct Owners(HashMap<String, HashSet<String>>);

impl Owners {
    pub fn of<'a>(users: impl IntoIterator<Item = &'a UserRecord>) -> Owners {
        let mut out = Owners::default();
        for u in users {
            for n in [&u.name, &u.display_name, &u.real_name] {
                if !n.is_empty() {
                    let ids = out.0.entry(n.to_ascii_lowercase()).or_default();
                    ids.insert(u.id.clone());
                }
            }
        }
        out
    }

    /// Someone besides `id` carries `name`.
    fn shared(&self, name: &str, id: &str) -> bool {
        self.0
            .get(&name.to_ascii_lowercase())
            .is_some_and(|ids| ids.iter().any(|i| i != id))
    }
}

/// The name a search writes for `u`: the shown one, else their id when anyone in `owners`
/// shares it or `means` says it is not read as them.
pub(crate) fn search_write<'a>(
    u: &'a UserRecord,
    form: NameForm,
    owners: &[&Owners],
    means: impl Fn(&str) -> bool,
) -> &'a str {
    let shown = form.of(u);
    if !owners.iter().any(|o| o.shared(shown, &u.id)) && means(shown) {
        shown
    } else {
        &u.id
    }
}
