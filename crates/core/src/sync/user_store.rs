//! Storing users: the cache, the model and which of them are fresh this run.

use super::serve::{Ctx, SyncError};
use super::users::has_picture;
use slack_store::UserRecord;
use std::collections::HashMap;

impl<S> Ctx<S> {
    /// Stores users a `users.info` reply answered for: fresh this run, with or without pictures.
    pub fn add_users(&self, users: Vec<UserRecord>) -> Result<(), SyncError> {
        self.store_users(users, true)
    }

    /// Stores users from a members or search reply. One left without any picture is not fresh:
    /// the background refresh fetches the full record once.
    pub fn add_listed_users(&self, users: Vec<UserRecord>) -> Result<(), SyncError> {
        self.store_users(users, false)
    }

    fn store_users(&self, mut users: Vec<UserRecord>, answered: bool) -> Result<(), SyncError> {
        self.keep_known_pictures(&mut users)?;
        self.store.lock().unwrap().put_users(&users)?;
        self.user_refresh.fresh(
            users
                .iter()
                .filter(|u| answered || has_picture(u))
                .map(|u| &u.id),
        );
        let mut m = self.model.lock().unwrap();
        for u in users {
            m.users.insert(u.id.clone(), u);
        }
        drop(m);
        self.status_wake.notify_one();
        Ok(())
    }

    /// Fills missing pictures from what is known: the model, else the cache (one query for
    /// every user the model lacks).
    fn keep_known_pictures(&self, users: &mut [UserRecord]) -> Result<(), SyncError> {
        let bare = |u: &UserRecord| u.avatar_url.is_none() || u.image_192.is_none();
        let m = self.model.lock().unwrap();
        let cached: Vec<String> = users
            .iter()
            .filter(|u| bare(u) && !m.users.contains_key(&u.id))
            .map(|u| u.id.clone())
            .collect();
        let cached = if cached.is_empty() {
            Vec::new()
        } else {
            self.store.lock().unwrap().users(&cached)?
        };
        let cached: HashMap<&str, &UserRecord> =
            cached.iter().map(|c| (c.id.as_str(), c)).collect();
        for u in users.iter_mut().filter(|u| bare(u)) {
            let known = m
                .users
                .get(&u.id)
                .or_else(|| cached.get(u.id.as_str()).copied());
            super::users::keep_pictures(known, u);
        }
        Ok(())
    }

    /// Stores those of `users` that differ from the model; returns whether any did.
    pub fn update_users(&self, users: Vec<UserRecord>) -> Result<bool, SyncError> {
        self.update(users, true)
    }

    /// [`Ctx::update_users`] for a members or search reply (see [`Ctx::add_listed_users`]).
    pub fn update_listed_users(&self, users: Vec<UserRecord>) -> Result<bool, SyncError> {
        self.update(users, false)
    }

    fn update(&self, mut users: Vec<UserRecord>, answered: bool) -> Result<bool, SyncError> {
        self.keep_known_pictures(&mut users)?;
        let changed: Vec<UserRecord> = {
            let m = self.model.lock().unwrap();
            users
                .into_iter()
                .filter(|u| m.users.get(&u.id) != Some(u))
                .collect()
        };
        let any = !changed.is_empty();
        self.store_users(changed, answered)?;
        Ok(any)
    }
}
