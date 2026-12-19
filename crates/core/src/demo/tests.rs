use super::slack::api_file;
use super::*;

/// FNV-1a: a stable digest of the generated data.
fn digest(s: &str) -> u64 {
    s.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ b as u64).wrapping_mul(0x0100_0000_01b3)
    })
}

/// Snaps and the scroll bench depend on the main demo's data and ids staying as they are.
/// Phase 5 channels and people come after `build` (`demo_channels`).
/// (T8 gave #firehose one mention of you, near its end and one `@here`, so the default view shows every mention kind.)
#[test]
fn main_demo_unchanged() {
    let d = build();
    assert_eq!(d.convs.len(), 8);
    assert_eq!(d.users.len(), 6);
    assert_eq!(d.messages.len(), 11_454);
    let all = format!("{:?}{:?}{:?}", d.convs, d.users, d.messages);
    // Phase 5 T7 added `is_bot` and `deleted` to users: the data itself did not change.
    assert_eq!(digest(&all), 17_229_001_692_883_006_014);
}

/// Each demo workspace mutes a conversation with unreads, and its sidebar row shows it.
#[tokio::test(start_paused = true)]
async fn demo_has_a_muted_channel() {
    for w in [DemoWorkspace::Main, DemoWorkspace::Second] {
        let d = build_for(w);
        assert!(!d.profile.muted.is_empty());
        for id in d.profile.muted {
            let c = d
                .convs
                .iter()
                .find(|c| c.id == *id)
                .expect("muted conversation");
            assert!(c.unread, "{id} has unreads");
        }
        let core = crate::Core::start_demo_in_runtime(false, w, chrono_tz::UTC, || {});
        tokio::time::sleep(Duration::from_millis(50)).await;
        let v = core.view();
        let muted: Vec<_> = v
            .sections
            .iter()
            .flat_map(|s| &s.rows)
            .filter(|r| r.muted)
            .map(|r| r.id.as_str())
            .collect();
        assert_eq!(muted, d.profile.muted);
    }
}

/// The messages after a ts come back as one run whichever end of a range Slack answers.
#[tokio::test]
async fn after_is_contiguous_in_both_orders() {
    let data = build();
    for newest_first in [false, true] {
        let src = DemoSource {
            newest_first,
            ..DemoSource::new(&data, false, chrono_tz::UTC)
        };
        let all = src
            .read(|s| s.latest_messages(GENERAL, usize::MAX))
            .unwrap();
        assert!(all.len() > 120);
        let (msgs, newer) = crate::window::after(&src, GENERAL, &all[10].ts, 25)
            .await
            .unwrap()
            .unwrap();
        assert!(!msgs.is_empty() && newer, "{newest_first}");
        let got: Vec<_> = msgs.iter().map(|m| m.ts.as_str()).collect();
        let want: Vec<_> = all[11..11 + got.len()]
            .iter()
            .map(|m| m.ts.as_str())
            .collect();
        assert_eq!(got, want, "{newest_first}");
    }
}

/// `api_file` is the inverse of `sync::file_record` for every demo file.
#[test]
fn demo_files_round_trip() {
    let files: Vec<FileRecord> = build().messages.into_iter().flat_map(|m| m.files).collect();
    assert!(files.iter().any(|f| !f.thumbs.is_empty()));
    for f in files {
        assert_eq!(crate::sync::file_record(api_file(f.clone())), f);
    }
}
