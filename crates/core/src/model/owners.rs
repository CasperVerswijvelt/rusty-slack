//! Who carries a name, and so what a search writes to mean one of them.

use crate::display::NameForm;
use slack_store::UserRecord;
use std::collections::{HashMap, HashSet};

fn names(u: &UserRecord) -> impl Iterator<Item = &String> {
    let all = [&u.name, &u.display_name, &u.real_name];
    all.into_iter().filter(|n| !n.is_empty())
}

/// The ids carrying each name (lower case): handle, display name or real name.
#[derive(Default)]
pub(crate) struct Owners(HashMap<String, HashSet<String>>);

impl Owners {
    pub fn of<'a>(users: impl IntoIterator<Item = &'a UserRecord>) -> Owners {
        let mut out = Owners::default();
        for u in users {
            out.add(u);
        }
        out
    }

    fn add(&mut self, u: &UserRecord) {
        for n in names(u) {
            let ids = self.0.entry(n.to_ascii_lowercase()).or_default();
            ids.insert(u.id.clone());
        }
    }

    /// `u` as it is now, `old` as it was, if known.
    pub fn change(&mut self, old: Option<&UserRecord>, u: &UserRecord) {
        if old.is_some_and(|o| names(o).eq(names(u))) {
            return;
        }
        for n in old.into_iter().flat_map(names) {
            if let Some(ids) = self.0.get_mut(&n.to_ascii_lowercase()) {
                ids.remove(&u.id);
            }
        }
        self.add(u);
    }

    /// The ids carrying `name`, in any case.
    pub fn of_name(&self, name: &str) -> impl Iterator<Item = &String> {
        self.0.get(&name.to_ascii_lowercase()).into_iter().flatten()
    }

    /// Someone besides `id` carries `name`.
    fn shared(&self, name: &str, id: &str) -> bool {
        self.of_name(name).any(|i| i != id)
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
