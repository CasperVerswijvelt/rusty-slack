//! Search and media bytes.

use super::*;

impl DemoSource {
    pub(super) fn search_demo(
        &self,
        api_query: &str,
        page: u32,
    ) -> slack_api::Result<slack_api::SearchPage> {
        let index = self.index()?;
        Ok(super::search::search(
            &index, &self.pins, api_query, page, self.tz,
        ))
    }

    /// The search index, built when a store write dropped it.
    pub(super) fn index(&self) -> slack_api::Result<Arc<super::search::Index>> {
        if let Some(index) = self.search_index.lock().unwrap().clone() {
            return Ok(index);
        }
        let index = Arc::new(self.read(|s| super::search::Index::build(s, self.p))?);
        *self.search_index.lock().unwrap() = Some(index.clone());
        Ok(index)
    }

    pub(super) fn media_bytes(&self, url: &str) -> Result<slack_api::Media, slack_api::MediaError> {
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
