//! The picture bench's data: a long channel where every picture is another one, all generated.
//!
//! The pictures go into a media disk cache in a temp folder, named as core names them, so core
//! reads each one from disk as it would a picture fetched before. The URLs are on a host that does
//! not exist and is not Slack's, so nothing can reach the network.

use sha2::{Digest, Sha256};
use slack_core::MediaKey;
use slack_store::{
    AttachmentRecord, ClipRecord, ConversationKind, ConversationRecord, FileRecord, MessageRecord,
    ReactionRecord, Store, ThumbRecord, UserRecord,
};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub const PICTURES: &str = "CPICS";
pub const HOME: &str = "CHOME";
/// Messages in the picture channel. The newest [`PLAIN_TAIL`] are text alone, so the bottom of
/// the channel has no picture but the avatars.
pub const MESSAGES: usize = 420;
pub const PLAIN_TAIL: usize = 12;
const USERS: usize = 120;
const EMOJI: usize = 12;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Kind {
    Avatar,
    Photo,
    Gif,
    Link,
    Poster,
    Emoji,
}

pub struct Picture {
    pub kind: Kind,
    /// The generated picture's own size.
    pub source: (u32, u32),
    pub frames: u32,
}

pub struct Scene {
    dir: tempfile::TempDir,
    /// Every picture in the channel by its key.
    pub pictures: HashMap<MediaKey, Picture>,
    /// The keys each message row draws, by message ts.
    pub rows: HashMap<String, Vec<MediaKey>>,
    /// What each message is, by ts (`text` rows too).
    pub row_kind: HashMap<String, &'static str>,
    /// The messages with a GIF, oldest first.
    pub gifs: Vec<String>,
    /// Encoded bytes on disk.
    pub encoded: usize,
}

/// An image's URL. A `demo:` one: core sends any other attachment image through Slack's proxy,
/// and a disk miss there would be a real request.
fn key_of(name: &str) -> String {
    format!("demo:pictures/{name}")
}

fn ts(n: usize) -> String {
    format!("{}.000100", 1_790_000_000 + n * 600)
}

fn noise(x: u32, y: u32, seed: u32) -> u32 {
    let mut h = x
        .wrapping_mul(0x9e37_79b1)
        .wrapping_add(y.wrapping_mul(0x85eb_ca77))
        .wrapping_add(seed.wrapping_mul(0xc2b2_ae3d));
    h ^= h >> 15;
    h = h.wrapping_mul(0x2c1b_3c6d);
    h ^ (h >> 13)
}

/// A gradient with blocky grain, another one for every `seed`.
fn png(w: u32, h: u32, seed: u32) -> Vec<u8> {
    let base = noise(seed, 7, 1).to_le_bytes();
    let mut rgb = Vec::with_capacity((w * h * 3) as usize);
    for y in 0..h {
        for x in 0..w {
            let grain = (noise(x / 4, y / 4, seed) % 24) as u8;
            rgb.extend([
                ((x * 180 / w) as u8).wrapping_add(base[0] / 4) + grain,
                ((y * 180 / h) as u8).wrapping_add(base[1] / 4) + grain,
                base[2] / 2 + grain,
            ]);
        }
    }
    let mut out = Vec::new();
    let mut enc = png::Encoder::new(&mut out, w, h);
    enc.set_color(png::ColorType::Rgb);
    enc.set_depth(png::BitDepth::Eight);
    enc.set_compression(png::Compression::Fast);
    let mut writer = enc.write_header().unwrap();
    writer.write_image_data(&rgb).unwrap();
    writer.finish().unwrap();
    out
}

/// A looping GIF of `frames` whole frames: a banded ground with a block that moves.
fn gif(w: u16, h: u16, frames: u32, seed: u32) -> Vec<u8> {
    let palette: Vec<u8> = (0..16u32)
        .flat_map(|i| {
            let c = noise(i, seed, 3).to_le_bytes();
            [c[0], c[1], c[2]]
        })
        .collect();
    let mut out = Vec::new();
    let mut enc = gif::Encoder::new(&mut out, w, h, &palette).unwrap();
    enc.set_repeat(gif::Repeat::Infinite).unwrap();
    let (w32, h32) = (u32::from(w), u32::from(h));
    for f in 0..frames {
        let at = f * (w32 - 64) / frames;
        let px: Vec<u8> = (0..w32 * h32)
            .map(|i| {
                let (x, y) = (i % w32, i / w32);
                if x >= at && x < at + 64 && y >= h32 / 3 && y < h32 / 3 + 64 {
                    15
                } else {
                    ((x / 24 + y / 16 + noise(x / 8, y / 8, seed) % 3) % 15) as u8
                }
            })
            .collect();
        let frame = gif::Frame {
            width: w,
            height: h,
            delay: 4,
            buffer: px.into(),
            ..gif::Frame::default()
        };
        enc.write_frame(&frame).unwrap();
    }
    drop(enc);
    out
}

/// `(w, h)` fit into a `side` square, never upscaled.
fn fit((w, h): (u32, u32), side: u32) -> (u32, u32) {
    let scale = (f64::from(side) / f64::from(w.max(h))).min(1.0);
    let by = |v: u32| (f64::from(v) * scale).round() as u32;
    (by(w), by(h))
}

struct Builder {
    media: PathBuf,
    scene: Scene,
}

impl Builder {
    /// Writes `bytes` as core's disk cache names them; the key.
    fn put(
        &mut self,
        name: &str,
        kind: Kind,
        source: (u32, u32),
        frames: u32,
        bytes: Vec<u8>,
    ) -> String {
        let url = key_of(name);
        let digest = Sha256::digest(url.as_bytes());
        let file: String = digest.iter().map(|b| format!("{b:02x}")).collect();
        self.scene.encoded += bytes.len();
        std::fs::write(self.media.join(file), bytes).expect("media file");
        let picture = Picture {
            kind,
            source,
            frames,
        };
        self.scene.pictures.insert(MediaKey(url.clone()), picture);
        url
    }

    /// A photo as Slack gives one: the original's size and thumbnails; only the 720 one is
    /// ever drawn, so only it exists.
    fn photo(&mut self, n: usize, sized: bool) -> FileRecord {
        const ORIGINALS: [(u32, u32); 5] = [
            (4000, 3000),
            (3840, 2160),
            (2400, 3200),
            (1600, 1600),
            (1280, 960),
        ];
        let original = ORIGINALS[n % ORIGINALS.len()];
        let (w, h) = fit(original, 720);
        let url = self.put(
            &format!("photo-{n}-720"),
            Kind::Photo,
            (w, h),
            1,
            png(w, h, n as u32),
        );
        let thumb = |size: u32| {
            let (w, h) = fit(original, size);
            ThumbRecord {
                size,
                url: key_of(&format!("photo-{n}-{size}")),
                w: Some(w),
                h: Some(h),
            }
        };
        FileRecord {
            id: format!("FPHOTO{n}"),
            name: Some(format!("photo-{n}.png")),
            mimetype: Some("image/png".into()),
            filetype: Some("png".into()),
            size: Some(2_000_000),
            url_private: Some(key_of(&format!("photo-{n}"))),
            thumbs: vec![
                thumb(360),
                ThumbRecord {
                    url: url.clone(),
                    ..thumb(720)
                },
            ],
            original_w: sized.then_some(original.0),
            original_h: sized.then_some(original.1),
            ..FileRecord::default()
        }
    }

    /// A GIF without thumbnails: the original is what is drawn.
    fn gif_file(&mut self, n: usize) -> FileRecord {
        let w = 300 + (n % 5) as u16 * 50;
        let h = w * 3 / 4;
        let frames = 20 + (n % 5) as u32 * 10;
        let bytes = gif(w, h, frames, n as u32);
        let size = bytes.len() as u64;
        let url = self.put(
            &format!("gif-{n}"),
            Kind::Gif,
            (u32::from(w), u32::from(h)),
            frames,
            bytes,
        );
        FileRecord {
            id: format!("FGIF{n}"),
            name: Some(format!("loop-{n}.gif")),
            mimetype: Some("image/gif".into()),
            filetype: Some("gif".into()),
            size: Some(size),
            url_private: Some(url),
            original_w: Some(u32::from(w)),
            original_h: Some(u32::from(h)),
            ..FileRecord::default()
        }
    }

    fn link(&mut self, n: usize, sized: bool) -> AttachmentRecord {
        let (w, h) = (1200, 630);
        let url = self.put(
            &format!("link-{n}"),
            Kind::Link,
            (w, h),
            1,
            png(w, h, 1000 + n as u32),
        );
        AttachmentRecord {
            id: Some(1),
            title: Some(format!("An invented article, number {n}")),
            title_link: Some(format!("https://articles.invalid/{n}")),
            from_url: Some(format!("https://articles.invalid/{n}")),
            service_name: Some("Articles".into()),
            text: Some("A few lines that describe the page, as a preview gives them.".into()),
            image_url: Some(url),
            image_width: sized.then_some(w),
            image_height: sized.then_some(h),
            ..AttachmentRecord::default()
        }
    }

    fn video(&mut self, n: usize) -> FileRecord {
        let (w, h) = (1280, 720);
        let url = self.put(
            &format!("poster-{n}"),
            Kind::Poster,
            (w, h),
            1,
            png(w, h, 2000 + n as u32),
        );
        FileRecord {
            id: format!("FVIDEO{n}"),
            name: Some(format!("clip-{n}.mp4")),
            mimetype: Some("video/mp4".into()),
            filetype: Some("mp4".into()),
            size: Some(3_000_000),
            url_private: Some(key_of(&format!("video-{n}"))),
            clip: ClipRecord {
                duration_ms: Some(12_000),
                thumb_video: Some(url),
                thumb_video_w: Some(w),
                thumb_video_h: Some(h),
                ..ClipRecord::default()
            },
            ..FileRecord::default()
        }
    }
}

fn message(channel: &str, n: usize, user: usize, text: String) -> MessageRecord {
    MessageRecord {
        root: None,
        channel: channel.into(),
        ts: ts(n),
        user: Some(format!("U{user:04}")),
        text,
        edited: false,
        reply_count: 0,
        subtype: None,
        author_name: None,
        bot_id: None,
        app_id: None,
        bot: None,
        thread_ts: None,
        latest_reply: None,
        reply_users: Vec::new(),
        reactions: Vec::new(),
        files: Vec::new(),
        files_deleted: false,
        attachments: Vec::new(),
        blocks: Vec::new(),
        pinned_to: Vec::new(),
        rich_text: Vec::new(),
    }
}

impl Scene {
    pub fn generate() -> Scene {
        let dir = tempfile::tempdir().expect("temp dir");
        let media = dir.path().join("media");
        std::fs::create_dir(&media).expect("media dir");
        let mut b = Builder {
            media,
            scene: Scene {
                dir,
                pictures: HashMap::new(),
                rows: HashMap::new(),
                row_kind: HashMap::new(),
                gifs: Vec::new(),
                encoded: 0,
            },
        };
        let avatars: Vec<String> = (0..USERS)
            .map(|i| {
                let side = [72, 192, 512][i % 3];
                b.put(
                    &format!("avatar-{i}"),
                    Kind::Avatar,
                    (side, side),
                    1,
                    png(side, side, 3000 + i as u32),
                )
            })
            .collect();
        let emoji: Vec<(String, String)> = (0..EMOJI)
            .map(|i| {
                let url = b.put(
                    &format!("emoji-{i}"),
                    Kind::Emoji,
                    (128, 128),
                    1,
                    png(128, 128, 4000 + i as u32),
                );
                (format!("bench{i}"), url)
            })
            .collect();
        let messages: Vec<MessageRecord> = (0..MESSAGES)
            .map(|n| {
                let user = n % USERS;
                let text = format!("Message {n}: a short line about the pictures of the week.");
                let mut m = message(PICTURES, n, user, text);
                let mut keys = vec![MediaKey(avatars[user].clone())];
                let turn = n / 6;
                let kind = if n + PLAIN_TAIL >= MESSAGES {
                    "text"
                } else {
                    match n % 6 {
                        0 => {
                            m.files.push(b.photo(n, true));
                            "photo"
                        }
                        1 => {
                            m.files.push(b.gif_file(n));
                            b.scene.gifs.push(m.ts.clone());
                            "gif"
                        }
                        2 => {
                            m.attachments.push(b.link(n, true));
                            "link"
                        }
                        3 => {
                            m.files.push(b.video(n));
                            "poster"
                        }
                        4 => {
                            let e = turn % EMOJI;
                            keys.push(MediaKey(emoji[e].1.clone()));
                            m.reactions.push(ReactionRecord {
                                name: emoji[e].0.clone(),
                                count: 1,
                                users: vec!["U0001".into()],
                            });
                            "text"
                        }
                        _ if turn % 2 == 0 => {
                            m.attachments.push(b.link(n, false));
                            "link, no size"
                        }
                        _ => {
                            m.files.push(b.photo(n, false));
                            "photo, no size"
                        }
                    }
                };
                for f in &m.files {
                    let url = (f.clip.thumb_video.clone())
                        .or_else(|| f.thumbs.last().map(|t| t.url.clone()))
                        .or_else(|| f.url_private.clone());
                    keys.extend(url.map(MediaKey));
                }
                for a in &m.attachments {
                    keys.extend(a.image_url.clone().map(MediaKey));
                }
                b.scene.row_kind.insert(m.ts.clone(), kind);
                b.scene.rows.insert(m.ts.clone(), keys);
                m
            })
            .collect();
        let users: Vec<UserRecord> = (0..USERS)
            .map(|i| UserRecord {
                id: format!("U{i:04}"),
                name: format!("person{i}"),
                real_name: format!("Person Number {i}"),
                display_name: format!("person {i}"),
                avatar_url: Some(avatars[i].clone()),
                image_192: Some(avatars[i].clone()),
                status_text: Some(String::new()),
                ..UserRecord::default()
            })
            .collect();
        let store = Store::open(&b.scene.dir.path().join("cache.sqlite")).expect("store");
        fill(&store, &users, &emoji, &messages).expect("filled");
        b.scene
    }

    /// The store, opened anew.
    pub fn store(&self) -> Store {
        Store::open(&self.dir.path().join("cache.sqlite")).expect("store")
    }

    pub fn media_dir(&self) -> PathBuf {
        self.dir.path().join("media")
    }

    pub fn dir(&self) -> &Path {
        self.dir.path()
    }

    pub fn keys(&self) -> Vec<MediaKey> {
        self.pictures.keys().cloned().collect()
    }
}

fn fill(
    store: &Store,
    users: &[UserRecord],
    emoji: &[(String, String)],
    messages: &[MessageRecord],
) -> slack_store::Result<()> {
    store.put_workspace(&slack_store::WorkspaceRecord {
        team_id: "TBENCH".into(),
        team_name: "Benchmark".into(),
        team_url: "https://benchmark.invalid/".into(),
        self_user_id: "U0000".into(),
        icon_url: None,
    })?;
    store.put_users(users)?;
    store.replace_custom_emoji(emoji)?;
    let conversation = |id: &str, name: &str, latest: usize| ConversationRecord {
        id: id.into(),
        name: name.into(),
        kind: ConversationKind::Channel,
        is_private: false,
        unread: false,
        mentions: 0,
        latest_ts: Some(ts(latest)),
        dm_peer: None,
        mpim_members: Vec::new(),
        last_read: Some(ts(latest)),
    };
    store.put_conversations(&[
        conversation(HOME, "home", MESSAGES + 4),
        conversation(PICTURES, "pictures", MESSAGES - 1),
    ])?;
    // Times of their own: a row is told apart by its ts.
    let home: Vec<MessageRecord> = (MESSAGES..MESSAGES + 5)
        .map(|n| message(HOME, n, 0, format!("A quiet line, {n}.")))
        .collect();
    store.put_messages(HOME, &home)?;
    store.put_messages(PICTURES, messages)
}
