//! The picture bench's network: every call fails but a media fetch, which waits and then gives
//! the scene's own file. It notes each fetch as it ends.

use crate::picture_bench::scene;
use crate::picture_rig::start_on;
use crate::picture_scene::PICTURES;
use sha2::{Digest, Sha256};
use slack_api::{AuthTest, Counts, HistoryPage, Media, MediaError, Message, SearchPage, User};
use slack_core::{AppSource, ChannelAdminSource, MediaKey, PeopleSource, SlackSource};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// What one fetch takes.
pub const FETCH: Duration = Duration::from_millis(200);

pub struct SlowSource {
    pub media: PathBuf,
    /// The URLs fetched, in the order the fetches ended.
    pub ended: Arc<Mutex<Vec<String>>>,
}

fn offline<T>() -> slack_api::Result<T> {
    Err(slack_api::Error::Slack {
        code: "not_used".into(),
    })
}

impl AppSource for SlowSource {}
impl ChannelAdminSource for SlowSource {}
impl PeopleSource for SlowSource {}

impl SlackSource for SlowSource {
    async fn get_media(&self, url: &str, _: usize) -> Result<Media, MediaError> {
        tokio::time::sleep(FETCH).await;
        let digest = Sha256::digest(url.as_bytes());
        let file: String = digest.iter().map(|b| format!("{b:02x}")).collect();
        let bytes = std::fs::read(self.media.join(file)).map_err(|_| MediaError::Status(404));
        self.ended.lock().unwrap().push(url.to_string());
        Ok(Media {
            bytes: bytes?,
            content_type: None,
        })
    }
    async fn auth_test(&self) -> slack_api::Result<AuthTest> {
        offline()
    }
    async fn user_boot(&self) -> slack_api::Result<slack_api::UserBoot> {
        offline()
    }
    async fn counts(&self) -> slack_api::Result<Counts> {
        offline()
    }
    async fn conversation_history(
        &self,
        _: &str,
        _: u32,
        _: Option<&str>,
    ) -> slack_api::Result<HistoryPage> {
        offline()
    }
    async fn user_info(&self, _: &str) -> slack_api::Result<User> {
        offline()
    }
    async fn history_range(
        &self,
        _: &str,
        _: Option<&str>,
        _: Option<&str>,
        _: bool,
        _: u32,
    ) -> slack_api::Result<HistoryPage> {
        offline()
    }
    async fn replies(
        &self,
        _: &str,
        _: &str,
        _: u32,
        _: Option<&str>,
    ) -> slack_api::Result<HistoryPage> {
        offline()
    }
    async fn post_message(
        &self,
        _: &str,
        _: &str,
        _: Option<&str>,
        _: bool,
    ) -> slack_api::Result<Message> {
        offline()
    }
    async fn update_message(&self, _: &str, _: &str, _: &str) -> slack_api::Result<()> {
        offline()
    }
    async fn delete_message(&self, _: &str, _: &str) -> slack_api::Result<()> {
        offline()
    }
    async fn mark(&self, _: &str, _: &str) -> slack_api::Result<()> {
        offline()
    }
    async fn add_reaction(&self, _: &str, _: &str, _: &str) -> slack_api::Result<()> {
        offline()
    }
    async fn remove_reaction(&self, _: &str, _: &str, _: &str) -> slack_api::Result<()> {
        offline()
    }
    async fn search(&self, _: &str, _: u32) -> slack_api::Result<SearchPage> {
        offline()
    }
}

/// The bench's flick with every picture fetched over a slow network: how many fetches end
/// after the stop before the pictures in view are in.
#[test]
#[ignore]
fn pictures_flick_fetch() {
    let scene = scene();
    let slow = SlowSource {
        media: scene.media_dir(),
        ended: Default::default(),
    };
    let ended = slow.ended.clone();
    let mut b = start_on(&scene, 1.0, true, Some(slow));
    b.open(PICTURES);
    b.settle();
    let oldest = b.oldest_loaded();
    b.rt.state.record_commands();
    let mut frames = 0;
    while frames < 120 && !b.in_view(&oldest) {
        b.wheel(450.0);
        b.frame();
        frames += 1;
    }
    let asked = b.rt.state.media_requests().len();
    let visible: HashSet<MediaKey> = (b.rows().iter())
        .filter_map(|(ts, _)| scene.rows.get(ts))
        .flatten()
        .cloned()
        .collect();
    let before = ended.lock().unwrap().len();
    let stopped = Instant::now();
    loop {
        assert!(stopped.elapsed() < Duration::from_secs(60), "never loaded");
        b.frame();
        let held = b.rt.state.held_images().1;
        if visible
            .iter()
            .all(|k| held.iter().any(|h| &h.key == k && h.size.is_some()))
        {
            break;
        }
    }
    let ms = stopped.elapsed().as_secs_f64() * 1000.0;
    let after = ended.lock().unwrap().len() - before;
    println!(
        "flick fetch ({} ms each): {asked} loads asked, {before} ended during the flick, {after} fetches ended after the stop before the {} pictures in view were in, {ms:.0} ms",
        FETCH.as_millis(),
        visible.len(),
    );
}
