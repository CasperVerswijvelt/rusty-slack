//! A message with files whose answer was lost is looked for before anything is sent again.
use super::*;

const UNCONFIRMED: &str =
    "Slack did not confirm the files: they may have been sent. Press Send to check first.";
const CHECK: &str =
    "The files may have been sent. Check the conversation before you press Send again.";

/// A run with `a.txt` uploaded in #general, whose next posts end as `answers` say.
async fn attached(answers: &[Answer]) -> (tempfile::TempDir, Run, Fakes) {
    let (tmp, dir) = scratch();
    let a = write(&dir, "a.txt", b"aaa");
    let f = Fake {
        answers: Mutex::new(answers.iter().copied().collect()),
        ..Fake::default()
    };
    let fakes = Fakes {
        completed: f.completed.clone(),
        posts: f.posts.clone(),
        pages: f.pages.clone(),
        offline: f.offline.clone(),
    };
    let run = Run::start(f).await;
    run.attach("C1", vec![a]);
    run.until(|v| uploaded_all(&v.pending_files.get("C1").cloned(), 1))
        .await;
    (tmp, run, fakes)
}

struct Fakes {
    completed: Arc<Mutex<Vec<Completed>>>,
    posts: Posts,
    pages: Arc<Mutex<VecDeque<HistoryPage>>>,
    offline: Arc<AtomicBool>,
}

impl Fakes {
    fn calls(&self) -> usize {
        self.completed.lock().unwrap().len()
    }
}

/// Sends `text`, which comes back; what is said then.
async fn refused(run: &Run, text: &str) -> String {
    let seq = |v: &ViewState| v.composer_restores.last().map_or(0, |r| r.seq);
    let before = seq(&run.core.view());
    run.send(None, text);
    run.until(|v| seq(v) > before && v.toast.is_some()).await;
    let v = run.core.view();
    assert_eq!(v.composer_restores.last().unwrap().text, text);
    v.toast.as_ref().unwrap().text.clone()
}

#[tokio::test(start_paused = true)]
async fn a_lost_answer_never_posts_the_files_twice() {
    // Found at once.
    let (_tmp, run, f) = attached(&[Answer::LostPosted]).await;
    run.send(None, "hi");
    run.until(|v| !v.pending_files.contains_key("C1")).await;
    run.until(|v| v.messages.iter().any(|m| m.ts == POSTED))
        .await;
    assert!(run.core.view().composer_restores.is_empty());
    assert_eq!(f.calls(), 1);

    // Slack cannot be asked: posted, or not.
    for (first, calls) in [(Answer::LostPosted, 1), (Answer::Lost, 2)] {
        let (_tmp, run, f) = attached(&[first, Answer::Posted]).await;
        f.offline.store(true, Ordering::SeqCst);
        assert_eq!(refused(&run, "hi").await, UNCONFIRMED);
        run.until(|v| v.toast.is_none()).await;
        assert_eq!(refused(&run, "hi").await, UNCONFIRMED);
        assert_eq!(f.calls(), 1, "not sent on a guess");
        f.offline.store(false, Ordering::SeqCst);
        run.send(None, "hi");
        run.until(|v| !v.pending_files.contains_key("C1")).await;
        run.until(|v| v.messages.iter().any(|m| m.ts == POSTED))
            .await;
        assert_eq!((f.calls(), f.posts.lock().unwrap().len()), (calls, 1));
    }
}

/// The first attempt was there after all: only what it held goes.
#[tokio::test(start_paused = true)]
async fn what_was_changed_after_a_lost_answer_stays() {
    let (_tmp, run, f) = attached(&[Answer::LostPosted]).await;
    f.offline.store(true, Ordering::SeqCst);
    refused(&run, "first").await;
    run.until(|v| v.toast.is_none()).await;
    let (_tmp2, dir) = scratch();
    run.attach("C1", vec![write(&dir, "b.txt", b"bbb")]);
    run.until(|v| uploaded_all(&v.pending_files.get("C1").cloned(), 2))
        .await;
    f.offline.store(false, Ordering::SeqCst);
    let said = refused(&run, "other words").await;
    assert!(said.starts_with("The files were sent before."), "{said}");
    let s = run.strip("C1").unwrap();
    let names: Vec<&str> = s.files.iter().map(|f| f.name.as_str()).collect();
    assert_eq!((names, f.calls()), (vec!["b.txt"], 1));
}

/// Too much was written since to look through: the user looks, and the next Send posts.
#[tokio::test(start_paused = true)]
async fn a_look_that_cannot_reach_the_send_asks_once() {
    let (_tmp, run, f) = attached(&[Answer::Lost, Answer::Posted]).await;
    f.offline.store(true, Ordering::SeqCst);
    refused(&run, "hi").await;
    run.until(|v| v.toast.is_none()).await;
    f.offline.store(false, Ordering::SeqCst);
    let busy = HistoryPage {
        messages: vec![Message {
            ts: format!("{}.000100", chrono::Utc::now().timestamp()),
            ..Default::default()
        }],
        has_more: true,
        next_cursor: None,
    };
    let fill = || f.pages.lock().unwrap().extend(vec![busy.clone(); 10]);
    fill();
    assert_eq!(refused(&run, "hi").await, CHECK);
    assert_eq!(f.calls(), 1);
    fill();
    run.send(None, "hi");
    run.until(|v| !v.pending_files.contains_key("C1")).await;
    assert_eq!(f.calls(), 2);
}

/// The files are in the thread but not in the channel: what is said is the way out, and it works.
#[tokio::test(start_paused = true)]
async fn files_in_the_thread_alone_say_how_to_go_on() {
    let (_tmp, dir) = scratch();
    let key = composer_key("C1", Some(ROOT));
    let f = Fake {
        answers: Mutex::new([Answer::LostPosted].into()),
        ..Fake::default()
    };
    let (completed, offline) = (f.completed.clone(), f.offline.clone());
    let run = Run::start(f).await;
    run.attach(&key, vec![write(&dir, "a.txt", b"aaa")]);
    run.until(|v| uploaded_all(&v.pending_files.get(&key).cloned(), 1))
        .await;
    offline.store(true, Ordering::SeqCst);
    run.send_with(Some(ROOT), "hi", false);
    run.until(|v| v.toast.is_some()).await;
    run.until(|v| v.toast.is_none()).await;
    offline.store(false, Ordering::SeqCst);
    run.send_with(Some(ROOT), "hi", true);
    run.until(|v| v.toast.is_some()).await;
    assert_eq!(
        run.core.view().toast.as_ref().unwrap().text,
        "The files are in the thread, but not in the channel. Untick \"Also send to\" or remove the files, then press Send again."
    );
    run.send_with(Some(ROOT), "hi", false);
    run.until(|v| !v.pending_files.contains_key(&key)).await;
    assert_eq!(completed.lock().unwrap().len(), 1, "sent once");
}
