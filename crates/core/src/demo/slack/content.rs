//! Search and media bytes.

use super::*;

/// What the demo's GIF picker finds: every GIF without a query, else those whose words hold it.
pub(super) fn gifs(query: &str) -> Vec<slack_api::Gif> {
    let query = query.to_lowercase();
    ["bounce", "party", "slow clap", "thumbs up", "hello wave"]
        .iter()
        .cycle()
        .take(30)
        .enumerate()
        .filter(|(_, alt)| alt.contains(&query))
        .map(|(n, alt)| {
            let (width, height) = super::media::gif_size(n);
            slack_api::Gif {
                url: format!("demo:gif-{n}"),
                alt: alt.to_string(),
                width,
                height,
                bytes: 0,
            }
        })
        .collect()
}

impl DemoSource {
    pub(super) fn search_demo(
        &self,
        api_query: &str,
        page: u32,
        sort: slack_api::SearchSort,
    ) -> slack_api::Result<slack_api::SearchPage> {
        let index = self.index()?;
        Ok(super::search::search(
            &index, &self.pins, api_query, page, self.tz, sort,
        ))
    }

    /// The search index, built when a store write dropped it.
    pub(super) fn index(&self) -> slack_api::Result<Arc<super::search::Index>> {
        if let Some(index) = self.search_index.lock().unwrap().clone() {
            return Ok(index);
        }
        let mut index = self.read(|s| super::search::Index::build(s, self.p))?;
        index.gone = self.uploads.deleted();
        let index = Arc::new(index);
        *self.search_index.lock().unwrap() = Some(index.clone());
        Ok(index)
    }

    pub(super) fn media_bytes(&self, url: &str) -> Result<slack_api::Media, slack_api::MediaError> {
        if let Some(media) = self.emoji.picture(url) {
            return Ok(media);
        }
        if let Some(bytes) = self.uploads.bytes(url) {
            return Ok(slack_api::Media {
                bytes,
                content_type: Some("image/png".into()),
            });
        }
        let (bytes, content_type) =
            super::media::generate(url).ok_or(slack_api::MediaError::Status(404))?;
        Ok(slack_api::Media {
            bytes,
            content_type: Some(content_type.into()),
        })
    }
}
