# Live testing with slack-live

`slack-live` is the only way agents use Casper's real Slack session. It reads the session from
the Keychain as the app does, keeps the token and cookie in memory only, and enforces its rules
itself: callers cannot turn redaction off or write outside the self-DM. It supersedes the old
`slack-probe` (its shape output is `--shape`).

Casper's terms: "Read + self-DM". The one exception is a button press, which only Casper can
confirm (see "The press").

## Still to try on a real account

By hand in the app (`scripts/run`), writing only in a test channel or the self-DM.

- Reply bar: `reply_users` of a real parent gives the right pictures, a reply from another device adds its picture once, and deleting a reply updates the bar.
- VoiceOver pass over the rail, sidebar, messages, composer, a dialog and a toast.
- F6 and Shift+F6 order, and Tab order inside each section; the avatar menu by keyboard.
- Increase Contrast on and off.
- Menu separators (0.5 pt) on a non-Retina display.
- Install from the DMG, open it past Gatekeeper (docs/release.md) and sign in from the installed app.
- Dock and Finder icon; notifications from the bundled app, and clicking one opens its conversation.
- macOS, bundled app: a notification leaves Notification Center once its message is read here, on the phone (channel, DM, and a thread reply by reading the thread), is deleted, or you sign out. One left by an earlier run goes once read. Quit, read on the phone, start: it goes.
- Windows and Linux: a toast leaves the list once its message is read on the phone. Linux takes back only this run's own.
- Company network: with a real company proxy (and one that inspects TLS with its own certificate), messages load, live updates arrive, pictures and uploads work; leaving that network recovers without a restart. Also on Windows.
- Update notice once a newer GitHub release is published.
- Windows and Linux: build, sign in, store round-trip (docs/platforms.md).
- Two real workspaces: switch with Cmd+1..9 and Ctrl+Tab, sign out, notifications from both.
- "Manage my sidebar", Filter, Active only: compare with Slack's own list; what goes has had nothing for 30 days, and no conversation in use is missing.
- Scroll a long channel, the sidebar and a picture-heavy channel at 120 Hz.
- Sending, inline edit and delete; threads with "Also send to channel"; reactions and emoji picker.
- Older messages on scroll up without a jump; live updates, and catch-up after Wi-Fi was off; no doubled or false "Not sent" rows.
- Unread divider, Esc, Mark unread, Shift+Esc with Undo, checked on the phone.
- Upload by Cmd+O, drag and paste, also inside a thread; a thread file also sent to the channel.
- Downloads to ~/Downloads (a second gets " (1)"); custom emoji and GIF animation, paused when hidden.
- Drafts survive quit and relaunch.
- Link unfurls and hiding one; copy link gives a working permalink.
- Pins, bookmarks bar (also its More), forward, quick reactions.
- Rich text and @, # and : popovers, compared in Slack's own client.
- Slash commands, including /remind and a workspace command.
- `/archive`, `/remove`, `/rename` and `/description` with and without the right to them, on a test channel: what Slack refuses and what the line says then. `/remove` also with someone who is not in the channel.
- `/msg` to a person not loaded yet, found by the server's search.
- Channel details: edits and members; browse, join, leave, create a private channel.
- A public channel you are not in, opened from the browser or search: its messages load, and no join notice appears for anyone else.
- Bell levels, pause, schedule and keywords, checked on the phone.
- Profile popover and your own status; presence dots, typing, a muted channel.
- Sections and sorting, compared with the phone and web client.
- Unreads, Threads, Activity, Later (with reminders) and Files views.
- A Later reminder falling due: whether `saved_due` arrives, and whether Slack or Slackbot also posts a direct message about it, from which user and with what link. One notification either way, and the Dock badge compared with Slack's own.
- A due reminder completed or moved on the phone: its notification goes and the badge drops. One that falls due while this machine sleeps comes on wake.
- Close the lid for a minute and for more than ten: live again within seconds of opening it, missed messages there, also with Wi-Fi coming back later than the screen.
- End a session from Slack's own "Sign out of all other sessions", with two workspaces: the banner names the right one, and after "Sign in again" drafts and unsent messages are there.
- Lost answers: Wi-Fi off just as a message, and one with a file, is sent: Retry or a second Send shows the first one instead of posting again. Whether Slack drops a second post under one `client_msg_id` is not known.
- A read mark made with Wi-Fi off arrives on the phone after the connection is back.
- This computer's clock an hour off: a sent message keeps its place at the bottom and shows once.
- New DM and group DM; Option+Up/Down, Cmd+[ and Cmd+], Cmd+J.
- Search with modifiers, and jump to a result far back.
- Zoom and theme survive a restart.
- Cmd+K.
- Emoji picker sections.
- Scheduling, scheduled list and editing an older scheduled message (waits for #69).
- "Exceptions to the defaults": Reset and the toggles show the same in Slack.
- How Slack shows a profile link of ours.
- A VIP's message plays the VIP sound.
- What a rich text `color` element looks like.

## Conversation windows, by hand

What headless runs cannot show, with `scripts/run`:

- Focus moves right between windows and to another app and back, and only the window in front marks as read. A covered window marks nothing.
- With the main window closed, a Dock click brings it back. Minimise and restore keep a window's place and what is typed.
- The title bar buttons and the drag area work, and Cmd+W closes only the window in front.
- A window moved to a second screen stays usable, and one opened from there appears on that screen.
- VoiceOver names each window by its conversation. Sign out closes that workspace's windows.

## What it may do

- `call <method> [params]`: read methods on the allowlist only (`slack-live methods` prints it).
  Anything else is refused before any request. Never `users.list`. `stars.list` takes only
  `count`, `page`, `limit` and `cursor`.
- `self <method> [params]`: writes (post, update, delete, schedule, reactions, pins, mark, saved,
  `files.upload`) and a few reads, only in the self-DM. Each method takes only the parameters on
  its own list (`slack-live methods` prints them); `file`, `file_comment`, `attachments`,
  `link_names` and `parse` are on none. The tool finds the self-DM at runtime (`auth.test`, then
  `conversations.open` with the user's own id). Every channel parameter (`channel`, `channel_id`,
  `item_id`) must be the self-DM, one must be given, and no parameter may mention another
  conversation, file or workspace id. Posted `text`, `initial_comment` and `title` start with
  `[rusty-slack test]`, `blocks` always get a prefix line first, file names start with
  `rusty-slack-test-`.
- Casper keeps notes in his self-DM, so any request on an existing message first fetches that
  message (from the history, or its thread for a reply) and is refused unless its text starts
  with `[rusty-slack test]`: edits, deletes, attachments, pins, reactions, saved items,
  `conversations.mark` (`ts`), `subscriptions.thread.mark` (`thread_ts`), and a reply
  (`thread_ts` on `chat.postMessage`, `chat.scheduleMessage`, `files.upload`).
  `chat.deleteScheduledMessage` deletes only a scheduled message with the prefix.
- `self drafts.*`: a scheduled message in the self-DM (#70), nothing else. `destinations` must be
  exactly `[{"channel_id": "self"}]`: no thread, no second entry, no other key. `text` and
  `date_scheduled` (unix seconds) are required and the text gets the prefix. `drafts.list` takes
  no parameters and returns only the tool's own live drafts, with a count of the others. Update
  and delete work only on a draft in that list. The tool fills in the draft's version. Pass
  `"client_last_updated_ts": "now"` only after a `draft_has_conflict`.
- Allowed by Casper (2026-12-23), not in the tool yet: create one unsent draft in the self-DM,
  read it back with its text hidden, and delete it.
- `gateway --seconds N [--self-only]`: connects to the realtime gateway, sends only pings, and
  records event counts by type and up to 200 redacted events. `--self-only` keeps self-DM events.
  `N` is at most 150 and the handshake counts against it. `--steps <steps>` also runs `self`
  steps, as `run` takes them, from the first event on: same guards, same pace. No `call` steps
  and no `drafts.*`. No step starts in the last 5 seconds. A step still waiting at the end gives
  `"error": "recording_ended"` and may have landed. When the handshake failed or no event came,
  no step ran: step 0 gives `"error": "not_started"` and nothing was sent. `--self-only` can hide
  `saved_*` and `star_*` events, whose channel sits elsewhere: leave it off for those.
- `press <target>`: one button press, below.
- `media <ts>`: the files of one self-DM message, see "The media check".
- `edge-pictures <letter>`: does the people search behind `@` send pictures? See "The picture check".
- `run [steps]`: up to 50 steps in one process, so later steps can use values from earlier replies
  without the caller seeing them.

JSON input that gives a key twice is refused.

## The press

`press '{"channel": "C...", "ts": "...", "button": N}'` sends one `blocks.actions`, the call the
web client makes for a button. It can change something in another system, so:

- Casper picks the message and the button. An agent never does, and never runs this command.
- It takes those three parameters only, as plain values. `button` counts the buttons in the
  message's own blocks from the top, from 1. Menus, link buttons and attachment buttons are refused.
- Casper confirms in the macOS dialog: Touch ID, Apple Watch or his login password
  (LocalAuthentication, `deviceOwnerAuthentication`). No flag, variable, stdin or terminal can
  answer it, and an earlier authentication does not count. It closes after 60 seconds. A cancel, an
  error or no answer refuses and sends nothing. Without support for it, as on any other platform,
  the press is refused before the Keychain is read.
- The dialog shows the button's number, the number of buttons and its style. Never the label or the
  value, so he checks the message in Slack first. Slack's own "are you sure" for a button is not
  shown.
- One press per process, never retried, not even after a rate limit. After any error but
  `refused`, look in Slack before anything else: the press may have landed.
- A dialog Casper did not start himself: he cancels it.

## The picture check

`"$live" edge-pictures a` sends the app's own edge `users/search` (same request, 25 people) for one
letter, then `users.info` for the signed-in user, and prints counts only. It is the only edge call
the tool makes. It takes four calls of the budget (`auth.test` and `client.userBoot` come first).

- `with_image_*` and `with_avatar_hash` count non-empty fields in `profile`.
- `no_avatar` counts the people who are not deleted and have neither `image_72` nor `image_48`: the
  app stores them without an avatar, over any it had. `no_avatar_with_hash` counts those of them
  with an `avatar_hash`: Slack has a hash but sent no URL. That does not prove a picture exists.
- `refused_image_*` counts the URLs the app would never request (its media host rule in
  `slack-api`). `image_72`, then `image_48`, is the avatar in lists; `image_192` is the profile. The
  tool does not download pictures.

| Outcome | Proves | Does not prove |
|---|---|---|
| Search: every `with_image_*` 0, `users` above 0. `users_info_me`: `with_image_72` 1 | This search sent no URLs, so in the app it erases the stored avatars of the people it finds | That it is the only cause |
| Search: `with_image_72` equals `users` | This search erases no avatar: look for another cause | That another search or another call erases none |
| Search: some `with_image_*` between 0 and `users` | Nothing on its own: inconclusive. Each person in `no_avatar` loses a stored avatar, if the app had one | That those people have no picture |
| `refused_image_*` above 0 | Those URLs cannot load in the app, whatever is stored | That the other URLs load |
| Every `refused_image_*` 0, some `with_image_*` above 0 | The first URL of each picture passes the host rule | That it loads: a redirect to a refused host or a failed download does not show here |

- `users` at 0 says nothing: try another letter. Every `with_image_*` at 0 in `users_info_me`
  too: there is nothing to compare with.
- A failure is a code (`http_status_403`, `not_allowed`). A failed `users.info` shows its code in
  `users_info_me` and keeps the search counts.

## The media check

`"$live" media 1700000001.000100` reads the self-DM message with that `ts` and, for its first 4
files, fetches `url_private`, `url_private_download`, `mp4`, `mp4_low`, `aac`, `hls`, `vtt` and
`thumb_video` with the `d` cookie alone (no token), as the app's media client does: only Slack's
media hosts get the cookie. A playlist is followed two levels (variant, then init or first segment).
It reads only, up to 25 MB a fetch, each fetch paced and counted like a call. A fetch that gets a
429 ends the command (`ratelimited`) and holds every process for 60 seconds.

It prints, per file, `mimetype`, `filetype`, `subtype`, `mode`, `media_display_type`, `duration_ms`,
the number of waveform samples, the transcription status and whether it has a preview, and per fetch
`ok` or an error code, `slack_host`, the content type, the size, and the container, brand and codecs
read from the bytes. `slack_host` is true when the URL's host is one that gets the cookie. At most 8
codecs, and only known names: any other is `other`. No URL, name, transcript or byte of a file. `html` as container means Slack sent
a page (the sign-in page) instead of the file.

## Output

JSON on stdout. Exit 0 ok, 1 Slack or transport error (`{"ok": false, "error": "<code>"}`),
2 refused (`{"ok": false, "refused": "<reason>"}`).

Replies are redacted, always:

- every string becomes `str(<length>)`,
- Slack ids become `id(<hash>)`, stable across runs of one install, so identity can be compared,
- message timestamps become `ts(#<rank>)`, their order within the reply,
- integers below one million stay (counts), other numbers become `num`,
- field names, bools, nulls, `ok`, error codes and short enum values of `type`, `subtype`,
  `error`, `warning`, `presence` and similar stay,
- keys of map-like objects (emoji names, channel ids as keys) become `key(<hash>)`,
- arrays longer than `--items N` (default 20) end with `more(<n>)`.

In `self` mode (and `gateway --self-only`) timestamps stay plain and a `text` that starts with
`[rusty-slack test]` shows. Nothing else changes.

`--shape` prints one line per key path with types, array lengths and bool counts instead.

## Usage

The binary lives at `~/Library/Application Support/rusty-slack/bin/slack-live`. Params and steps
are JSON, as an argument or on stdin (`-`).

```sh
live="$HOME/Library/Application Support/rusty-slack/bin/slack-live"
"$live" call auth.test
"$live" --shape call client.userBoot
"$live" call conversations.history '{"channel": "self", "limit": 5}'
"$live" self chat.postMessage '{"channel": "self", "text": "hello"}'
echo '[{"self": "chat.postMessage", "params": {"channel": "self", "text": "react here"}},
       {"self": "reactions.add", "params": {"channel": "self", "name": "eyes", "timestamp": "$0/ts"}}]' \
  | "$live" run -
"$live" gateway --seconds 60 --self-only
echo '[{"call": "client.userBoot"},
       {"call": "conversations.history", "params": {"channel": "$0/channels/0/id", "limit": 1}}]' \
  | "$live" run -
```

Placeholders: `"self"` in a channel parameter is the self-DM, `"me"` in `user` or `users` is the
signed-in user. `"$N/json/pointer"` takes a value from step N's raw reply (memory only). A
`self` step may use a reference only in an id or timestamp parameter (`ts`, `thread_ts`,
`timestamp`, `latest`, ...) and only to an earlier `self` step, so no read content or read id
reaches the self-DM.

`--team N` picks the workspace by its position in `sessions.json` (default 0, the first). Signing out
and in again moves a workspace to the end.

## Rate limits

Every slack-live process shares one state in `~/Library/Application Support/rusty-slack/slack-live/`
(`pace.lock`, `pace.json`), so parallel agents queue behind each other:

- at most about three calls a second over all processes, each attempt (retries included) counted
  against a budget of 500 calls per UTC day (`"error": "daily_budget_spent"`),
- a process holds the pace lock from its admission through the send and the response, so the
  next process sends at least one gap later. Waiting for the lock is bounded by the run's
  deadline (`"error": "run_deadline"`),
- a rate limit is recorded at once, and every process refuses calls until its `Retry-After` has
  passed (`"error": "rate_limited_until"`). A recorded limit lies at most 60 seconds ahead,
  whatever `Retry-After` said,
- a `Retry-After` of at most 10 seconds is waited out and the call retried once (uploads too);
  a longer one, or a longer limit another process recorded meanwhile, fails at once
  (`"error": "ratelimited"`, with `retry_after_s`).

Every run ends within an agent's three minutes. 150 seconds after start, `run` starts no more
steps (`{"ok": false, "error": "run_deadline", "step": i}`) and no retry wait may cross that
time. A gateway recording lasts at most 150 seconds with its handshake, shortened so it ends 5
seconds before the backstop. At 170 seconds a watchdog thread stops the process hard and prints
`{"ok": false, "error": "backstop_timeout", "steps": [...]}` with every step that finished.

## Files are off limits

Agents never read or copy files in the app's data directory
(`~/Library/Application Support/rusty-slack`: the SQLite caches, `sessions.json`, the media cache,
`slack-live/`) apart from running the installed `bin/slack-live`. Reading them skips redaction.
Tests use temp directories, never the real cache.

## The Keychain prompt and rebuilds

macOS ties "Always Allow" to the exact binary. So the tool is built once and installed at the fixed
path above by `scripts/install-live-tool`; agents never rebuild it casually and never run it from
`target/`. After an install that changed the binary, the first run that reads the session shows
one Keychain prompt, and Casper clicks Always Allow. Each other workspace (`--team N`) prompts once
too, when first used. Installing an unchanged binary changes nothing.

The install signs the binary with the hardened runtime and no entitlements
(`scripts/sign-live-tool`), so macOS ignores `DYLD_INSERT_LIBRARIES` and refuses debuggers: code
cannot be injected into this binary. It installs nothing when that check fails, and prints the
binary's cdhash, the hash macOS knows it by.

What the signing does not cover:

- An approval of an ad-hoc signed binary is tied to its cdhash, and a new install does not withdraw
  older ones. An older approved build (or `slack-probe`), unhardened, could still read the session without a prompt,
  until its entry is removed (A1 of the sitting).
- The rusty-slack app uses the same Keychain item, and its local builds are unhardened.
- The installed path is writable by the same user, so the binary can be swapped. Only a new Keychain
  prompt gives that away.

Rebuild only when the tool itself must change (a new allowlisted method, a redaction fix). New
tests need no rebuild: they are new `call`, `self` or `run` invocations.

The whole request (method and parameter allowlists, channel guard, blocks, references) is checked
with placeholder ids before the session is read, and so are the shared rate limits. Refused
requests, `help` and `methods` never read the Keychain and never call Slack.

## The sitting with Casper

One rebuild, one Keychain prompt and one sitting for everything that waits on a real account, in two
parts: A with Casper (49 minutes), B afterwards by the agent alone (about 15 minutes). Several
payloads are unconfirmed (docs/reference/drafts-and-actions.md).

| Step | Min | Casper's own min | What | Proves |
|---|---|---|---|---|
| A1 | 1 | 1 | Remove old Keychain approvals | no older build can read the session |
| A2 | 2 | 1 | Install and approve `slack-live` | the tool reads this Mac's session |
| A3 | 2 | 0.5 | Create, move, delete a scheduled draft | `drafts.*` works (#70) |
| A4 | 1 | 0.5 | Schedule one that arrives | `drafts.create` really sends (#70) |
| A5 | 4 | 3 | Record a video and a voice clip, send a GIF; `media` | #105 |
| A6 | 1 | 0 | Did it arrive | #70 |
| A7 | 3 | 1 | Errors of `drafts.list` and `drafts.create` | #70, #104 |
| A8 | 4 | 3 | The app message, one button press | #103, the message form of `blocks.actions` |
| A9 | 2 | 2 | Cleanup | a clean self-DM |
| A10 | 4 | 4 | The GIF picker in rusty-slack | #119 on a real account |
| A11 | 15 | 15 | Controls of app messages, in a local build | #103, L1 to L8, L14, L17 |
| A12 | 10 | 10 | App dialogs, in the same build | #103, L5, L9 to L13, L15, L16 |
| B1 | 1 | 0 | Shape of the GIF | what Slack's picker posts |
| B2 | 2 | 0 | `stars.list`, picture check | the stars shape; do search results carry avatars |
| B3 | 2 | 0 | History with `oldest` | jump to "Beginning" and to a day gets the right page |
| B4 | 2 | 0 | Saved events and own writes | #29, #72, #12 |
| B5 | 4 | 0 | Writes never tried: upload, pin, hide a preview | the upload flow, pin items, `chat.deleteAttachment` |
| B6 | 3 | 0 | Reads never tried | file search, permissions, bookmarks, `messages.list` |

Part A is 49 minutes at the Mac, about 41 of them his own doing. His command (the press) runs in his
own Terminal window, because the agent cannot talk to him while a command of its own runs. Its
output is redacted and goes to files in `/tmp`, which the agent reads once he says it is done.

**Casper has ready:** rusty-slack signed in, the official Slack desktop app, a Terminal window, a camera
and microphone allowed for Slack, **no unsent draft in his self-DM**, and the link of one app message
in a real channel with a button that is harmless to press (ideally in a channel that has bookmarks).
For A11 and A12 also the app described there, and Slack open in a browser.
Every step uses the first workspace in the app's stored list. He has one, so that is the one. A2
checks it.

A link `.../archives/C0123ABCD/p1700000001000100` is channel `C0123ABCD` and ts `1700000001.000100`: a
dot before the last six digits, and nothing from a `?` on. Below, `C0123ABCD` and `1700000001.000100`
stand for that message.

**The agent's part.** For the session Casper talks to, not a subagent. Read all steps first. "Ask"
means: send the message and end the turn. "Stop" means: the sitting is over, tell him why. "Say"
means: one line to him before the command, without waiting for an answer. Run every command from the
root of the checkout, with a timeout of 180 seconds, and set `live` in it as under Usage, because the
shell forgets it between calls. `<ts>` is a value read from the previous output.

**Before he sits down** (agent, 5 min, not in the total):

- [ ] The checkout is the one named to you as reviewed. `tools/slack-live/src/media.rs` and
      `scripts/sign-live-tool` exist there and `git status` shows no changed code. If not, stop.
- [ ] No other agent runs `slack-live` until the sitting is over.
- [ ] Build, so A2 takes seconds. Exit 75: run the same command again.

      ```sh
      PATH="$HOME/.cargo/bin:$PATH" ~/dotfiles/claude/tools/heavy-slot cargo build --release -p slack-live
      ```

- [ ] Note the cdhash the installed tool will have. This installs nothing:

      ```sh
      cp target/release/slack-live /tmp/slack-live-check
      scripts/sign-live-tool /tmp/slack-live-check
      scripts/sign-live-tool --check /tmp/slack-live-check
      ```

      Then, as a command of its own:

      ```sh
      rm -f /tmp/slack-live-check
      ```

- [ ] Before the first write, send this, and ask whether he agrees, has everything under "Casper has
      ready", and what his workspace is called:

      > This is everything that will appear in your account.
      > **I write, in your self-DM only, each starting `[rusty-slack test]`:** scheduled messages
      > (one arrives in five minutes, the others are deleted before they send); messages I react to,
      > save for later, edit, pin, mark read and delete; maybe six filler messages; a message with a
      > link preview I hide; one small uploaded file.
      > **You make:** a video clip, a voice clip, maybe a GIF, a word typed and not sent, one
      > button press on the app message you pick, the presses of A11 and A12 on the test app, and
      > maybe a star you set and remove.
      > **I remove:** my messages, scheduled messages, pin, saved item and reaction.
      > **You delete by hand:** the two clips (in the self-DM and under Files), your typed word, the
      > old `rusty-slack-test-a.txt` and `-b.txt` under Files, and after my final report the GIF and
      > `rusty-slack-test-upload.txt` under Files, and maybe a "pinned a message" notice my pin leaves
      > in your self-DM, which I cannot delete. If a delete of mine fails, I name what is left.

**Calls and time.** Without reruns about 190 of the day's 500 calls, media fetches included (A about 90,
B about 100). Filler messages in B3 add about 30. Other runs of the same UTC day count too.

**When a step fails**, unless the step says otherwise: note the error code and go on with the next
step. `rate_limited_until` or `ratelimited`: wait a minute and rerun. `daily_budget_spent`: stop, and
go on after 00:00 UTC. Never rebuild during the sitting.

**A second Keychain prompt.** One is expected, at the first `auth.test` of A2 (or its rerun, when
nobody answered or he denied it by mistake). At any later one Casper clicks **Deny** and says so. The
agent runs nothing else on the session. It asks which button he clicked at the first prompt, runs
`scripts/sign-live-tool --check "$live"` and compares the `cdhash:` line with the one noted in A2.

- He clicked **Allow**, the check passes and the cdhash is the same: not a swap. Allow covers one read
  only, so the next run had to ask again. Run `"$live" call auth.test` again, he clicks **Always Allow**,
  and once more: no prompt. Then go on. This second try happens once.
- The check fails or the cdhash differs: this is not the binary that was installed. Stop, whatever he
  clicked, and give him both hashes.
- The cdhash is the same but he clicked **Always Allow**, is not sure, or the second try prompts again:
  unexplained. Stop, and tell him so.

## Part A: with Casper

### A1. Remove the old approvals (Casper, 1 min)

- Press Cmd-Space, type `Keychain Access`, press Return. If macOS offers the Passwords app instead,
  click **Open Keychain Access**.
- Click **login** under Default Keychains, then **All Items**, and type `rusty-slack` in the search
  field.
- Double-click the item named `rusty-slack` whose Account is the workspace's id (starts with `T`).
  Leave its password hidden.
- Click the **Access Control** tab. Under **Always allow access by these applications:** select a
  `slack-live` or `slack-probe` entry (the older tool it replaced) and click **-**. Repeat until
  neither is left. Leave every other entry: the app's own, such as `rusty-slack`, stay.
- Click **Save Changes**, type the login password if asked, and close the window.
- Neither is there (likely on a new Mac): nothing to remove. He cannot find the item, or macOS refuses:
  the agent notes that older builds may still be approved, and goes on.

### A2. Install and approve (agent and Casper, 2 min)

Casper sits at the Mac before this starts.

Install, as a command of its own:

```sh
PATH="$HOME/.cargo/bin:$PATH" scripts/install-live-tool
```

- Expect: `installed: ...` and `cdhash: ...`, the same cdhash as noted before he sat down. Another one:
  stop, before anything reads the session.
- `unchanged: ...` means this build was installed before. If A1 did not remove its approval, there is
  no prompt.
- `not installed: ...` or a build error: any old tool is still in place. Stop, the sitting is off.

Only when the cdhash matches:

```sh
"$live" methods
"$live" call auth.test
```

- `methods` must list `stars.list`, `media` and `press`. If not, stop.
- Casper: a Keychain prompt names `slack-live`. He types his login password and clicks **Always
  Allow**, not Allow.
- Expect: `"ok": true`. Run `auth.test` once more: `"ok": true` again, without a prompt. If it prompts:
  "A second Keychain prompt", above.
- The right workspace: `team` is `str(<n>)`, and `n` must be the number of characters in the name of
  Casper's workspace. If it differs, stop.
- `backstop_timeout`: nobody answered within 170 seconds. Rerun. `keychain_read_failed`: he denied the
  first prompt. Rerun if that was a mistake, else stop.

### A3. Schedule, move and delete a draft (#70, agent, 2 min)

**Say** first: "Scheduling a test message for tomorrow in your self-DM, moving it, then deleting it."

```sh
at=$(( $(date +%s) + 86400 ))
"$live" run '[
  {"self": "drafts.create", "params": {"destinations": [{"channel_id": "self"}], "text": "scheduled", "date_scheduled": '$at'}},
  {"self": "drafts.list"},
  {"self": "drafts.update", "params": {"draft_id": "$0/draft/id", "destinations": [{"channel_id": "self"}], "text": "moved", "date_scheduled": '$(( at + 3600 ))'}},
  {"self": "drafts.delete", "params": {"draft_id": "$0/draft/id"}},
  {"self": "drafts.list"}]'
```

- Expect: one draft in the first list, none in the last. Note `other_drafts_hidden` and `has_more`.
- **The delete block**, used by this step, A4, A6, A7 and A9, once per draft that its list shows:

  ```sh
  "$live" run '[
    {"self": "drafts.list"},
    {"self": "drafts.delete", "params": {"draft_id": "$0/drafts/0/id"}}]'
  ```

- Step 0 fails with `attached_draft_exists`: the self-DM already has a draft. Run the delete block, then
  rerun. If its list shows no `drafts`, the draft is Casper's own: he clears it.
- Step 0 fails with `http_error`, `http_status_N`, `stalled`, `reply_not_json`, `internal_error`,
  `fatal_error` or `backstop_timeout`: the draft may have been created. Run the delete block and skip
  A4.
- Step 0 fails with another error: nothing is scheduled. Skip A4.
- `draft_has_conflict`: the draft is still scheduled. Run this, which takes the id from the list:

  ```sh
  at=$(( $(date +%s) + 90000 ))
  "$live" run '[
    {"self": "drafts.list"},
    {"self": "drafts.update", "params": {"draft_id": "$0/drafts/0/id", "destinations": [{"channel_id": "self"}], "text": "moved", "date_scheduled": '$at', "client_last_updated_ts": "now"}},
    {"self": "drafts.delete", "params": {"draft_id": "$0/drafts/0/id", "client_last_updated_ts": "now"}},
    {"self": "drafts.list"}]'
  ```

- Any other error after step 0: the draft may still be scheduled. Run the delete block.
- Casper, before A4: Drafts & sent in Slack shows no `[rusty-slack test]` item. If it does, he
  deletes it there, else it is sent to his self-DM a day later.

### A4. Schedule one that arrives (#70, agent, 1 min)

**Say** first: "Scheduling a test message that arrives in your self-DM in five minutes."

It is due in 5 minutes. A5 fills the wait.

```sh
at=$(( $(date +%s) + 300 ))
date -r $at +%H:%M:%S
"$live" run '[
  {"self": "drafts.create", "params": {"destinations": [{"channel_id": "self"}], "text": "scheduled", "date_scheduled": '$at'}}]'
```

- Expect: `"ok": true`. The agent tells Casper the printed time, asks for the
  clips of A5 and ends its turn.
- `http_error`, `http_status_N`, `stalled`, `reply_not_json`, `internal_error`, `fatal_error` or
  `backstop_timeout`: it may have been created. Run the delete block of A3 and skip A6.
- Another error: nothing is scheduled. Skip A6.
- Casper: looks whether it shows under Scheduled in Drafts & sent, and says so. He leaves it alone.

### A5. Two clips, a GIF, and `media` (#105, Casper and agent, 4 min)

**Say** first: "Your clips and GIF go into your self-DM; you delete the clips at the end, the GIF after my report."

Casper, in the self-DM, in the official desktop app, in this order. Nothing private in picture or
sound.

1. The video clip button: record about 5 seconds, speaking one short sentence, and send.
2. The audio clip button: the same.
3. The GIF button (or `/giphy`, Slack's own picker), pick any GIF, send. Only if it takes a few
   seconds: else skip it, and B1.

He says when they are sent. Then the agent:

At least a minute after they were sent, so the transcript is ready. The first two commands find the
clips: the messages whose `files[].subtype` is `slack_video` and `slack_audio`. Go by that, not by
position: the scheduled message may have arrived among them, and there may be no GIF. Neither subtype
shows: take the two newest messages with `files`, and note it.

```sh
"$live" --items 40 self conversations.history '{"channel": "self", "limit": 20}'
"$live" --shape self conversations.history '{"channel": "self", "limit": 20}'
"$live" media <video ts>
"$live" media <voice ts>
```

- Note per clip: which of `mp4`, `aac`, `hls`, `vtt`, `audio_wave_samples`, `duration_ms` and
  `transcription` come back; each fetch's container and codecs; whether it is `ok` with a content type
  that is not `html`. That answers whether the `d` cookie alone fetches them.
- `transcription` is `processing`: rerun `media` once, a minute later.
- `not_allowed` with `slack_host: false`: the file sits on a host the app will not ask. A finding.
- `not_allowed` with `slack_host: true`: the URL's host gets the cookie, but it redirected to a host
  the app refuses (or the URL is not `https`). A finding.
- `ratelimited`: a fetch got a 429 and `media` stopped there. Wait a minute and rerun.
- `too_large`: the clip is over 25 MB. He records a shorter one.

Then in the app, in a real window, on the same two clips (before A9 removes them):

- A clip sent while rusty-slack is open: an `mp4`, `aac` or waveform that arrives late shows up in the
  message and plays without a restart.
- Memory: the agent runs `footprint rusty-slack` before playing, during, and 10 s after it stops.

### A6. Did it arrive (#70, agent, 1 min)

**Say** first: "Reading the arrived test message and deleting it."

Not before the time from A4: if it is early, the agent ends its turn and Casper says when it is past.

```sh
"$live" self conversations.history '{"channel": "self", "limit": 20}'
"$live" self chat.delete '{"channel": "self", "ts": "<ts>"}'
```

- Expect: a message `[rusty-slack test] scheduled`. Delete it with its `ts`. If `chat.delete` fails,
  Casper deletes it in Slack.
- Not there two minutes after the time: note that, and run the delete block of A3.

### A7. Draft errors (#70, #104, Casper and agent, 3 min)

**Say** first: "Scheduling up to three test messages for tomorrow in your self-DM, deleting them at once."

A baseline first:

```sh
"$live" self drafts.list
```

Ask Casper to type a word in the self-DM's message field in Slack, **not send it**, switch to another
conversation, and say so. Then:

```sh
"$live" self drafts.list
at=$(( $(date +%s) + 86400 ))
"$live" run '[
  {"self": "drafts.create", "params": {"destinations": [{"channel_id": "self"}], "text": "over a draft", "date_scheduled": '$at'}},
  {"self": "drafts.delete", "params": {"draft_id": "$0/draft/id"}}]'
```

- `other_drafts_hidden` one higher than the baseline: `drafts.list` includes unsent drafts, so it can
  sync them (#104). Not higher: it does not, or Slack had not sent it yet. Look again once.
- The create: note whether an unsent draft blocks a scheduled one (`attached_draft_exists`).

Ask him to delete his draft. Then two creates for one conversation:

```sh
at=$(( $(date +%s) + 86400 ))
"$live" run '[
  {"self": "drafts.create", "params": {"destinations": [{"channel_id": "self"}], "text": "first", "date_scheduled": '$at'}},
  {"self": "drafts.create", "params": {"destinations": [{"channel_id": "self"}], "text": "second", "date_scheduled": '$at'}}]'
```

Run the delete block of A3 for what its list shows.

- Note the second create's error code. `internal_error`, `fatal_error`, `has_more: true` or
  `other_drafts_hidden` above the baseline now: Casper looks in Drafts & sent for a
  `[rusty-slack test]` item, and the delete block is run.

### A8. The app message and the one press (#103, agent and Casper, 4 min)

**Say** first: "The press is real: it does in that system what the button does."

Last, because it can change something outside Slack. First the agent reads his app message:

```sh
"$live" --shape call conversations.history '{"channel": "C0123ABCD", "latest": "1700000001.000100", "inclusive": true, "limit": 1}'
```

The button must sit in the message's own blocks (`messages[].blocks`, not
`messages[].attachments[].blocks`). `button` counts from 1.

- Casper, in Terminal, with his own target filled in. It starts a recording, waits 10 seconds for it to
  connect, then asks for the press:

  ```sh
  live="$HOME/Library/Application Support/rusty-slack/bin/slack-live"
  "$live" gateway --seconds 120 > /tmp/slack-live-press-events.json &
  sleep 10
  "$live" press '{"channel": "C0123ABCD", "ts": "1700000001.000100", "button": 1}' | tee /tmp/slack-live-press.json
  wait
  ```

- The dialog comes up a few seconds later and stays for 60 seconds. He compares the button's number and
  style with the message in Slack, then approves with Touch ID or cancels. About two minutes after the
  start the shell prompt is back: he tells the agent, and says what changed in Slack.
- Expect: `"ok": true` in the press file, then `message/message_changed` or a `view_*` event in the
  events file.
- `"refused"`: nothing was sent. If he cancelled, or the message does not fit (its buttons sit in an
  attachment, for example), he may run it again with another message or skip it.
- `"error"`: it may have landed. Do not press again. Note the code and what he sees in Slack. Another
  try is his decision.

### A9. Cleanup (Casper and agent, 2 min)

**Say** first: "Deleting my test messages and scheduled messages."

```sh
"$live" self conversations.history '{"channel": "self", "limit": 20}'
"$live" self drafts.list
```

- The agent deletes every `[rusty-slack test]` message still there (`self chat.delete`) and every
  draft in the list (delete block of A3).
- Casper, by hand in Slack, because the tool never touches what it did not post:
  - in the self-DM: the video clip, the voice clip, and his draft from A7 if still there. The GIF
    stays until the final report (B1 reads it);
  - under Files: the two clips, and the older `rusty-slack-test-a.txt` and `-b.txt` (#72);
  - Drafts & sent and Scheduled: no `[rusty-slack test]` item.

### A10. The GIF picker in rusty-slack (#119, Casper and agent, 4 min)

In rusty-slack built from main, on a normal (not Enterprise Grid) workspace.

**Say** first: "You send a few GIFs from rusty-slack into your self-DM and delete them right after."

- The emoji picker has a GIFs tab and it shows GIFs. This proves `client.extras`: the tab is hidden
  unless the workspace's setting was read as on.
- A search gives results. A search that matches nothing (random letters) shows "No GIFs to show".
- The GIFs still move (they load through Slack's image proxy).
- In the self-DM send a GIF alone, one with text, two at once and one in a thread. Each shows once
  in rusty-slack and looks right in the official client.
- Memory: the agent runs `footprint rusty-slack` with the picker closed, with it full after
  scrolling, and 10 s after closing it.

He deletes these messages by hand before he says done, so the newest message of the self-DM is
again what B1 expects.

### A11. The message controls (#103, agent and Casper, 15 min)

Assumptions L1 to L8, L14 and L17 of docs/reference/slack-web-api.md, "App actions and dialogs". L9 to
L13, L15 and L16 are A12's, in the same build. A11 and A12 may also be a sitting of their own: only one
check of A12 uses `slack-live`.

**Before he sits down** (agent), in a clean checkout of the reviewed commit:

- [ ] Set `APP_ACTIONS_AVAILABLE` in `crates/core/src/sync/interact.rs` to `true`. Never commit it.
- [ ] Run `cargo build -p rusty-slack` through `heavy-slot`, so his start takes seconds.

**The app.** Preferably one we own, in a test channel, that prints each payload it gets and edits its
message after a press. Per row below it posts the controls named there. With someone else's app only
the toast and the app's reaction show, which leaves L3 to L5 open: note them as not checked.

**Say** first: "Every press is real. Skip a control whose effect you do not want."

Casper quits Rusty Slack and runs `scripts/run` in his Terminal, in that checkout. The Keychain may ask
for this new build of `rusty-slack`: here he clicks **Allow**, not Always Allow. He picks and presses,
and says what he sees. He uses each control once.

| Id | Casper does | Confirmed | Refuted |
|---|---|---|---|
| L1 | Presses a button in a message's own blocks | The app prints the press, no toast | "The app didn't respond" |
| L2 | The same in a thread reply, in the thread pane | As L1: we send no `thread_ts` | L1 works and this one gives the toast |
| L3 | Uses one of each: select, multi select (close it to send), overflow, date, time, date and time, checkboxes, radio buttons | `actions` in the payload has the choice made | A toast, or the choice is missing or different. Note which control |
| L4 | In Slack in a browser: sets both selects of one message, and reads `state` of the second `blocks.actions` in the network tab. Then the same here, on a fresh message | Both selects are in `state` in the browser, and in `state.values` of our payload | The browser sends only one, or ours lacks one |
| L5 | Unticks the last checkbox, and empties a multi select | The payload has `[]` | A toast, or no list. The `null` of a single choice is checked in A12: messages offer no clear |
| L6 | Types three letters in an external select, one with groups and one without | The app prints the text, its options show, with their group names | No options, while the app prints nothing or did answer |
| L7 | Picks in a menu of an old attachment (`actions`, not blocks) | The payload has the pick in `selected_options` | A toast, or no pick |
| L8 | Types in an external menu of an old attachment | As L6 | As L6 |
| L17 | In Slack in a browser: clicks a link button with the network tab open | No `blocks.actions` goes out: only opening the link is right | One goes out: we should send it too |
| L14 | Last, in a second build: the L1 press again | As L1 | L1 worked and this one gives the toast |

- A12 runs before the L14 row, in the first build.
- For L14 the agent takes the `app_id` lines out of `push_app` in
  `crates/slack-api/src/methods/apps.rs`, also not committed, and builds again. Casper quits the app and
  starts it once more.
- The network tab also shows his token. He says which blocks `state` names, and copies or shoots nothing.
- "No answer yet. The app may still have run this" proves nothing: look at what the app printed, and do
  not press again before that.
- The app shows no error code, so on a toast note the control and what the app printed.

Afterwards the agent restores both files (`git status` is clean), and Casper quits this build and deletes
the test messages. A refuted row is fixed before the switch goes on.

### A12. App dialogs (#103, agent and Casper, 10 min)

L9 to L13, L15 and L16, and the `null` of L5. It needs A11's first build (`APP_ACTIONS_AVAILABLE` set to
`true`, not committed) and an app we own: with someone else's app, skip the step.

**The app.** A button in a message opens a dialog (`views.open`, `notify_on_close`) with: a required text
input `title`, a button in an `actions` block that prints its payload, a button that calls `views.push`
(a second dialog, also `notify_on_close`), an optional `static_select` with `dispatch_action: true` and
an `initial_option`, and a second optional one without. It prints every payload, and answers a submit by
the text of `title`: `errors` with `response_action:"errors"` for `title`, `update` with
`response_action:"update"`, `wait` after 5 seconds, anything else with an empty 200.

For L9, L10 and L13 the reply itself shows only in the web client: Casper does the same submit in Slack
in a browser, with the network tab open, and reads `ok`, `error` and the field names of the
`views.submit` response. He copies or shoots nothing: the request shows his token.

| Id | Casper does | Confirmed | Refuted |
|---|---|---|---|
| L15 | Presses the button that opens the dialog. In a second run, with `"$live" gateway --seconds 60` recording, presses it in Slack | The dialog opens here, and the recorded `view_opened` has a `view` object | Nothing opens here, or the event has the view's fields flat |
| L16 | Types in `title`, then presses the printing button | The app's `view.state.values` has the typed text | It is missing or old |
| L5 | Empties the reporting select with the x in its box. Empties the other one and submits | The press has `selected_option: null`, and so has the submit's `view.state` | A toast, or the key is missing or keeps the old option |
| L9 | Submits `errors` | The app's text shows under the field. Browser: `validation_failed` with `errors` | The dialog closes, or a line says the app did not answer. Note the browser's reply |
| L10 | Submits `update` | The new content shows. Browser: the reply holds `view` | The dialog closes, or the browser's reply has no `view` |
| L12 | Presses the push button | The second dialog shows on top, with Back | The app's call succeeds and nothing shows |
| L11 | On the second dialog presses Back. Pushes again, then presses the x | `view_closed` for the second with `is_cleared: false` and the first stays. Then `is_cleared: true` and all is gone | No `view_closed`, the wrong view, or the wrong `is_cleared` |
| L13 | Submits `wait` | The dialog stays with its text and says the app did not answer, or may still have run it. Note which, and the browser's `error` | The dialog closes |

- The recording for L15 is the tool's, so the Keychain rules of A2 hold. Without an installed tool,
  note L15 as half checked: the dialog opened, the event's form is unknown.
- A submit answered by nothing (L11, L13) is never repeated before looking at what the app printed.

Afterwards the agent restores the files as after A11. A refuted row is fixed before the switch goes on.

### If there is time

Only if he wants to stay longer. None is needed for the rest.

**Star events (#29, Casper, 2 min).** He needs a conversation he can star.

**Say** first: "You star one conversation and unstar it again."

The tool cannot star, so he does it during a recording.

```sh
"$HOME/Library/Application Support/rusty-slack/bin/slack-live" gateway --seconds 60 > /tmp/slack-live-stars.json
```

- Casper: pastes that in Terminal, waits 10 seconds, stars one conversation in Slack, waits a few
  seconds, and unstars it. After a minute the shell prompt is back: he tells the agent.
- Expect, in the file: `star_added` and `star_removed` in `counts`, and where the channel sits in
  `events`. `"ok": true` with neither: the gateway does not send them. Note that.
- `connect_failed` or `connect_timeout`: once more.

**Emoji in an attachment title (#115, Casper, 1 min).** The tool refuses `attachments`, so it cannot
post this case (see "Not covered"). If Casper knows an app message whose attachment title holds an
emoji code, he opens it in the official client and says whether the standard and the custom emoji draw
as pictures. Otherwise skip: #115 stays open.

**Closing a DM and Slack's sidebar filter (Casper, 3 min).** He needs a DM he can close, with someone
who can write to him, and rusty-slack running with a build that has "Close conversation".

**Say** first: "You close one DM in rusty-slack, and that person sends you a message."

```sh
"$HOME/Library/Application Support/rusty-slack/bin/slack-live" gateway --seconds 60 > /tmp/slack-live-close.json
```

- Casper: pastes that in Terminal, waits 10 seconds, right-clicks the DM in rusty-slack and picks "Close
  conversation". Then the other person writes to him.
- Expect: the DM goes here and in Slack without a toast, `im_close` (`mpim_close` for a group DM) is in
  the file's `counts`, and the new message brings the DM back in both.
- The agent runs `"$live" --shape call client.userBoot` and `"$live" call client.userBoot`, and notes
  whether `prefs` has `sidebar_behavior`, and a key that looks like a section's own filter. The value is
  redacted to its length, so Casper says what "Manage my sidebar" in Slack is set to. The app knows
  `hide_read_channels`, `show_mentions_only` and `hide_read_channels_unless_starred`, all unconfirmed.

## Part B: afterwards, the agent alone

With the tool approved in A2, without rebuilding. Nothing here needs Casper, and nothing is written
that the message before the first write did not list. Never ask him anything: a step that would
need him is noted and skipped. `keychain_read_failed`, or `backstop_timeout` with no finished step: a
Keychain prompt may be waiting. Run nothing else, and tell him in the final report to click **Deny**.
A leftover the agent cannot remove goes in that report too.

### B1. The GIF's shape (agent, 1 min)

Skip when no GIF was sent. It is the newest message of the self-DM: run this before B3 posts
anything.

```sh
"$live" self conversations.history '{"channel": "self", "limit": 1}'
"$live" --shape self conversations.history '{"channel": "self", "limit": 1}'
```

- Note: `subtype`, `bot_id` or `app_id`, whether it has `blocks` (which `type`s), `attachments` or
  `files`, and the size fields. A `<key>` in the shape means an object whose field names are hidden:
  note where.
- The app uses `/giphy` through `chat.command`. A picker GIF that looks different is a finding.

### B2. Stars and pictures (agent, 2 min)

```sh
"$live" call stars.list '{"page": 1, "count": 100}'
"$live" edge-pictures a
```

- Expect: `items[]` with `type` and `channel`, and `paging`. Then counts only, for the letter `a` only.
  Note them. What they mean: "The picture check".

### B3. History with `oldest` (agent, 2 min)

The app's jump to "Beginning" asks with `oldest=0.000001` and expects the first messages
(`crates/core/src/day_chip.rs`).

```sh
"$live" self conversations.history '{"channel": "self", "limit": 5}'
"$live" self conversations.history '{"channel": "self", "limit": 5, "oldest": "0.000001", "inclusive": true}'
"$live" self conversations.history '{"channel": "self", "limit": 5, "latest": "0.000001", "inclusive": true}'
```

Then halfway between the oldest `ts` of the second reply (`a`) and the newest of the first (`b`):

```sh
mid=$(python3 -c 'a, b = <a>, <b>; print(f"{(a + b) / 2:.6f}")')
"$live" self conversations.history '{"channel": "self", "limit": 5, "oldest": "'$mid'", "inclusive": true}'
"$live" self conversations.history '{"channel": "self", "limit": 5, "latest": "'$mid'", "inclusive": true}'
```

- Note for each: whether the page is the oldest or the newest of its range, its order, `has_more`, and
  whether `response_metadata.next_cursor` is there. Wanted: with `oldest` alone, the 5 messages right
  after it. The third reply should be empty.
- Fewer than 6 messages in the self-DM cannot tell the two apart. Then, before the commands above,
  **say** "Posting six filler messages in your self-DM; I delete them right after.", post them,
  and at the end delete each with its `ts`:

  ```sh
  "$live" run '[
    {"self": "chat.postMessage", "params": {"channel": "self", "text": "filler"}},
    {"self": "chat.postMessage", "params": {"channel": "self", "text": "filler"}},
    {"self": "chat.postMessage", "params": {"channel": "self", "text": "filler"}},
    {"self": "chat.postMessage", "params": {"channel": "self", "text": "filler"}},
    {"self": "chat.postMessage", "params": {"channel": "self", "text": "filler"}},
    {"self": "chat.postMessage", "params": {"channel": "self", "text": "filler"}}]'
  "$live" self chat.delete '{"channel": "self", "ts": "<ts>"}'
  ```

### B4. Saved events and own writes (#29, #72, agent, 2 min)

**Say** first: "Posting one test message in your self-DM to save, react to, edit and delete."

```sh
"$live" gateway --seconds 90 --steps '[
  {"self": "chat.postMessage", "params": {"channel": "self", "text": "events"}},
  {"self": "saved.add", "params": {"item_type": "message", "item_id": "self", "ts": "$0/ts"}},
  {"self": "saved.update", "params": {"item_type": "message", "item_id": "self", "ts": "$0/ts", "mark": "completed"}},
  {"self": "saved.delete", "params": {"item_type": "message", "item_id": "self", "ts": "$0/ts"}},
  {"self": "reactions.add", "params": {"channel": "self", "name": "eyes", "timestamp": "$0/ts"}},
  {"self": "reactions.remove", "params": {"channel": "self", "name": "eyes", "timestamp": "$0/ts"}},
  {"self": "chat.update", "params": {"channel": "self", "ts": "$0/ts", "text": "events edited"}},
  {"self": "conversations.mark", "params": {"channel": "self", "ts": "$0/ts"}},
  {"self": "chat.delete", "params": {"channel": "self", "ts": "$0/ts"}}]'
```

- Expect: every step `"ok": true`, and `saved_added`, `saved_updated`, `saved_deleted`,
  `reaction_added`, `reaction_removed`, `message/message_changed`, `message/message_deleted` and
  `im_marked` in `counts`. A missing one is a finding: note it.
- `not_started`: nothing was sent. Rerun as it is.
- A failed step stops the rest and leaves the post. Find its `ts` with
  `"$live" self conversations.history '{"channel": "self", "limit": 3}'`, then remove it. If `saved.add`
  had worked and `saved.delete` had not, run the first line too:

  ```sh
  "$live" self saved.delete '{"item_type": "message", "item_id": "self", "ts": "<ts>"}'
  "$live" self chat.delete '{"channel": "self", "ts": "<ts>"}'
  ```

  Rerun once without the failed step.
- `chat.delete` itself fails: name the message in the report, for him to delete. No rerun.

### B5. Writes never tried (agent, 4 min)

**Say** first: "Uploading a small test file, pinning a test message and posting a link in your self-DM."

Upload, the app's own flow:

```sh
"$live" self files.upload '{"channel": "self", "content": "live test", "filename": "upload.txt"}'
"$live" --shape self conversations.history '{"channel": "self", "limit": 1}'
"$live" self conversations.history '{"channel": "self", "limit": 1}'
"$live" self chat.delete '{"channel": "self", "ts": "<ts>"}'
```

Pins, for the shape of `pins.list` items:

```sh
"$live" --shape run '[
  {"self": "chat.postMessage", "params": {"channel": "self", "text": "pin me"}},
  {"self": "pins.add", "params": {"channel": "self", "timestamp": "$0/ts"}},
  {"self": "pins.list", "params": {"channel": "self"}},
  {"self": "pins.remove", "params": {"channel": "self", "timestamp": "$0/ts"}},
  {"self": "chat.delete", "params": {"channel": "self", "ts": "$0/ts"}}]'
```

Hiding a link preview:

```sh
"$live" self chat.postMessage '{"channel": "self", "text": "https://slack.com/about", "unfurl_links": true}'
"$live" self conversations.history '{"channel": "self", "limit": 1}'
"$live" self chat.deleteAttachment '{"channel": "self", "ts": "<ts>", "attachment": 1}'
"$live" self conversations.history '{"channel": "self", "limit": 1}'
"$live" self chat.delete '{"channel": "self", "ts": "<ts>"}'
```

- Expect: the upload's message has `files`; `attachments` on the link message, gone after
  `deleteAttachment`. No preview after a few seconds: note it and skip that call.
- The tool cannot delete the uploaded file, only its message: `rusty-slack-test-upload.txt` stays
  under Files for him to delete.
- `pins.add` may leave a "pinned a message" notice in the self-DM. The tool cannot delete it: name it
  in the report.
- The pin run fails after `pins.add`: unpin and delete with the message's `ts` (from the history):

  ```sh
  "$live" self pins.remove '{"channel": "self", "timestamp": "<ts>"}'
  "$live" self chat.delete '{"channel": "self", "ts": "<ts>"}'
  ```

### B6. Reads never tried (agent, 3 min)

With the channel and `ts` of Casper's app message:

```sh
"$live" --shape call search.modules '{"module": "files", "query": "", "count": 5, "page": 1}'
"$live" --shape run '[
  {"call": "auth.test"},
  {"call": "permissions.info", "params": {"user_id": "$0/user_id", "channel_id": "C0123ABCD", "permissions": "[\"RENAME_CHANNEL\", \"ARCHIVE_CHANNEL\"]"}}]'
"$live" --shape call bookmarks.list '{"channel": "C0123ABCD", "channel_id": "C0123ABCD", "include_folders": true}'
"$live" --shape call messages.list '{"message_ids": "[{\"channel\": \"C0123ABCD\", \"timestamps\": [\"1700000001.000100\"]}]", "org_wide_aware": true}'
```

- Note the paging keys of the file search (inferred so far), the permission answer's fields, bookmark
  items (an empty list proves nothing), and whether `messages.list` returns the message.

### After it (agent)

Record in docs/reference/drafts-and-actions.md (and docs/reference/slack-web-api.md for the other
methods) what each step showed, with the date. Note the outcome on #69, #72, #103,
#105, #110 and #115, and tell Casper which rows of the table in "The picture check" the counts of B2
match. The final report names what he still deletes: the GIF, `rusty-slack-test-upload.txt` under
Files, any "pinned a message" notice, and any leftover. Then delete the output files:

```sh
rm -f /tmp/slack-live-stars.json /tmp/slack-live-close.json /tmp/slack-live-press-events.json /tmp/slack-live-press.json
```

### Not covered

The tool cannot do these, and this sitting does not prove them. Widening any of them is Casper's call.

- `attachments` on a post (#115), an unscheduled `drafts.create` and a read of a draft Casper typed
  (#104).
- A press on an ephemeral message (#110): `press` sends the `message` container only, and A11 uses
  ordinary messages.
- A `drafts.create` scheduled in the past.
- `client_msg_id` on `chat.postMessage`, `files.share` and deleting files (#72).
- Writes the app makes and the tool has no method for: `chat.command`, `chat.shareMessage`,
  `users.prefs.set` and `setNotifications`, `users.profile.set`, channel section, bookmark and
  conversation management (#69), and edge `users/list`.

## Status and availability

Casper's check in rusty-slack on his own account, without `slack-live`, which cannot set a status or
presence. It changes what others see of him. Keep the official client open beside it.

1. Profile menu (your avatar), "Set yourself as away": the official client shows him away within seconds.
   Restart rusty-slack: the menu still offers "Set yourself as active". Pick it.
2. Set himself away in the official client: rusty-slack's dot and menu follow, at the latest after
   a restart. Set himself active again.
3. Set a status that ends at a chosen time with "Pause notifications" ticked: the official client
   shows the status, that end and the pause.
4. Clear it in rusty-slack: the status and the pause both end in the official client.
5. Pause notifications by hand for longer than a status, then set a status with the pause ticked
   and clear it: the longer pause stays.
6. Hover another person's status emoji in both clients and compare the words.
7. Open a DM with someone who paused their notifications by hand, in both clients: does the line
   above the message box say so here too (does `dnd.info` with a `user` carry their
   `snooze_enabled` and `snooze_endtime`)? The same for someone outside their schedule's hours.
8. Keep that DM open while they pause and resume: does the line follow without reopening (does
   `dnd_updated_user` arrive, and with which fields in `dnd_status`)?

**Probe.** What the web client sends is still unknown: the list is "What a probe must record" in
docs/reference/slack-web-api.md under "Away, status and pause".

## Side lists (pending)

Tracked in #133. Nothing here has run, and `slack-live` is not widened for it. The request of an archive and an
unarchive comes from the official client. A probe must record:

- `saved.list` with `filter=completed` and `filter=archived`: which items come back, `state`,
  `todo_state`, `is_archived`, `date_completed` and the keys of `counts`.
- Whether `filter=saved` returns completed items.
- From the official client: the request of Archive and Unarchive on a Later item (method, `mark`
  or other field, value), and whether `mark=uncompleted` brings an archived item back.
- `activity.feed` with `unread_only`: accepted, and paging with it.
- The `saved_*` event shapes when an item changes state in another client.

## Arranging (needs Casper)

Nothing here has run. These are section writes outside the self-DM and `slack-live` is not widened
for them, so Casper does them in his own workspace, with a test section and conversations he
chooses. A probe must record:

- `users.channelSections.channels.bulkUpdate` with several channels at once: accepted, and all moved.
- The same call with `remove` from Starred: whether it unstars (the app uses `stars.add` and
  `stars.remove`).
- `users.channelSections.create` and `set` with an emoji name: accepted.
- Whether a set emoji reads back from `users.channelSections.list` with or without colons.
- The gateway event each of these echoes, with its fields.
- From the official client: what it sends when a section is dragged to reorder (method and fields),
  and the event it gets back.

Record the answers in docs/reference/slack-web-api.md with the date.

## Named group DMs (pending)

Nothing here has run. The app reads a group DM's own name from the first of `name`,
`name_normalized` and `properties.name` that is not blank and not an `mpdm-` handle, and takes a
rename from `channel_rename`, `group_rename` or `mpim_rename`. No custom name was ever recorded.
A probe must record:

- With a named group DM: which field holds the name in `client.userBoot`.
- The same in `conversations.info`, and whether it can lack a name the boot has.
- From the official client naming, renaming and unnaming a group DM: the event's type and fields.

Record the answers in docs/reference/slack-web-api.md with the date.

## Voice recording

Casper's check of the real microphone in rusty-slack itself, without `slack-live`.

**Build and open.** Run every command here from the root of a checkout that has voice recording. Quit
every running Rusty Slack first, the installed one too: they share one bundle id.

```sh
scripts/run
```

This builds the bundle and starts it from the terminal. Quit it (Cmd-Q) without recording, because
there the microphone permission would belong to the terminal. Then open it as its own app:

```sh
open -n "target/debug/Rusty Slack.app"
```

On demo data with the real microphone (without `RUSTY_SLACK_DEMO_DEVICES=1` a demo records from a fake
one):

```sh
open -n "target/debug/Rusty Slack.app" --env RUSTY_SLACK_DEMO=1 --env RUSTY_SLACK_DEMO_DEVICES=1
```

**Make macOS ask again.** Quit the app, run this, open the app. It also forgets the permission of
the installed app. A rebuild may ask again by itself.

```sh
tccutil reset Microphone be.casperverswijvelt.rustyslack
```

**Checks.** The app asks by itself when Casper presses the record button.

1. Record: the prompt names Rusty Slack and says why. The bars follow your voice and the preview
   sounds right. Meanwhile the agent runs `footprint rusty-slack`.
2. Make macOS ask again, record and refuse: the card says so. Press Open System Settings, allow it
   and record. Note whether the app had to restart.
3. Start a call in another app and record. Connect headphones while recording: it stops and says the
   microphone changed.
4. Minimize while recording (Cmd-M): it has stopped and is there when you return. The same when
   another app's window covers the whole window. Close the lid while recording and open it: the
   recording is there.
5. While recording, open Browse channels (under "Add channels" in the sidebar), then close it: the
   recording has stopped and is there. Delete it, record, and open the emoji picker from the message
   box (the GIF tab is in it too): the same.
6. On the real account (demo recordings go at quit): record, quit, open: the recording is there. Send
   one to your self-DM. It arrives as `Audio clip <date> at <time>.m4a` (when it was recorded, local
   time, for example `Audio clip 2026-12-20 at 14.03.22.m4a`) and plays.
7. Judge the motion, where the focus goes, how Sending and Failed look, and a narrow thread.

**Signed build.** The hardened runtime needs the entitlement, so check 1 once more on a Developer ID
build. `scripts/package` without notary settings signs and does not notarize:

```sh
MACOS_SIGNING_IDENTITY="$(security find-identity -v -p codesigning | sed -n 's/.*"\(Developer ID Application: .*\)"/\1/p' | head -1)" scripts/package
codesign -d --entitlements - "target/package/Rusty Slack.app"
codesign -d --entitlements - "target/package/Rusty Slack.app/Contents/MacOS/rusty-slack-signin"
```

The first command takes your first Developer ID identity. Without one it signs ad hoc, and the
first `codesign` then shows no entitlement.

The app shows `com.apple.security.device.audio-input`, the helper shows no entitlements. Quit Rusty
Slack, make macOS ask again as above, then:

```sh
open -n "target/package/Rusty Slack.app"
```

Record: the prompt appears and the preview has sound. No prompt, or silence, means the entitlement or
the text is missing. The build is a new binary, so the Keychain may ask once too.

If no prompt appears in the `scripts/run` build, note it: that build has only the linker's ad-hoc
signature, and macOS may refuse it silently. The signed build then decides.

## Video recording

Casper's check of the real camera in rusty-slack itself. Nothing here has been run on a camera yet.
Video is off on real accounts (`record::VIDEO_CLIPS_AVAILABLE`); a demo records from a fake camera.

**Build and open** as under "Voice recording": run `scripts/run`, quit without recording, then open
demo data with the real camera and microphone:

```sh
open -n "target/debug/Rusty Slack.app" --env RUSTY_SLACK_DEMO=1 --env RUSTY_SLACK_DEMO_DEVICES=1
```

**Make macOS ask again.** Quit the app, then:

```sh
tccutil reset Camera be.casperverswijvelt.rustyslack
tccutil reset Microphone be.casperverswijvelt.rustyslack
```

**Checks.** There is no script for the measuring: the agent runs `footprint rusty-slack` and Casper
reads the CPU in Activity Monitor, both before, during and after a recording.

1. Record: the camera prompt names Rusty Slack. The light is on only while recording. The preview
   plays with sound and the lips match. Stop and reconsider if recording adds over 80 MB or 25% of a
   core, or stays over 20 MB above idle after stop. The fallback is two data outputs and an
   `AVAssetWriter` behind `Backend`.
2. The picture is mirrored while recording. The preview that plays, the file, is not.
3. Make macOS ask again and refuse the camera, then only the microphone: each card says so.
4. Record during a call. Close the lid while recording and open it: the recording is there.
5. The bin of the preview sits where Stop was. Double click Stop, with mouse and trackpad: the
   recording must not be deleted.
6. Judge the motion, the preview, where the focus goes and a narrow thread.
7. The agent reads the recorded file before the demo quits, which deletes it:

   ```sh
   clip=$(ls -t "$(getconf DARWIN_USER_TEMP_DIR)"rusty-slack-demo-*/recordings/*.mov | head -1)
   avmediainfo "$clip"
   ```

   Expected: 1280 x 720 pixels, H.264, AAC. Write the data rates of both tracks down.
   The H.264 settings name only the codec, so Apple's headers promise neither the size nor the
   bitrate.

**Real account.** Set `VIDEO_CLIPS_AVAILABLE` to `true` in `crates/core/src/record.rs` without
committing it, and build again.

8. Quit while recording and reopen: the recording is there and plays.
9. Kill the app while recording and relaunch: does the file play?
10. Send one to your self-DM. It arrives as `Video clip <date> at <time>.mov` and plays on the Mac
    and on a phone.

**Signed build.** Package as under "Voice recording". The app, not the helper, also shows
`com.apple.security.device.camera`. Run check 1 once more on it: both prompts appear, and there is
picture and sound.

**Not measured** until this check: memory; CPU; whether a killed process leaves a playable `.mov`;
whether the camera's time and free disk limits end the file cleanly; the queue the finish callback
arrives on (if the main one, quit takes 5 seconds); whether the movie output and the preview output
run together on one session; whether the file plays in the app; whether the preview buffers are
IOSurface backed; lips matching sound.

## Search sort and filters

Casper's check in rusty-slack itself (`scripts/run`), about 5 minutes, without `slack-live`:
`search.files` is not on its allowlist. Search for a word with many messages and files.

1. Messages, each sort: Newest and Oldest put the dates in opposite orders, and scrolling to the
   end loads more in the same order. Most relevant is as before.
2. Files, each sort: Newest and Oldest load (the first real `search.files` calls) and are in date
   order. A file opens and downloads as from Most relevant.
3. From and In: pick a person, then a channel, then a direct message. Every hit matches.
4. Date: choose "After" and a day with messages. Is that day itself left out? Then "On" the day.
5. Has: Link, File and Reaction each. Every hit has one, and no known one is missing.
6. Type two values, such as two `from:` people with hits each. Note whether the results hold
   both (repeats mean OR), one, or none.

Record the answers in docs/reference/search-filters.md and move them out of "Guesses".

## Channels left out of search

The app keeps its own list on this computer. Slack's account preference is probably
`search_exclude_channels` (the slack-go library's `info.go`); its format is unknown and the app
never writes it. Read only: after leaving a test channel out in the official client (Preferences,
Advanced, Search options), the agent runs `users.prefs.get` through `"$live"` if it is on the
allowlist and notes the value's shape (ids and separator, no other preference) in
docs/reference/search-filters.md. If it is not on the allowlist, this stays unprobed.
Also note whether real `search.files` answers carry `channels`, `groups` or `shares`: hiding the
files of left out channels needs one of them.

## Keys and input

Casper's check in rusty-slack itself (`scripts/run`), about 3 minutes. Scripted keys cannot show
what a real keyboard layout sends.

1. In the message box of your self-DM, type `[rusty-slack test] :) ` and send. It reads as the
   emoji there and in the official client. Then the agent runs
   `"$live" self conversations.history '{"channel": "self", "limit": 5}'`: the `text` holds
   `:slightly_smiling_face:`, not `:)`.
2. On your own layout, press Cmd+/ with the message box focused: the list of shortcuts opens, and
   the same keys close it. Where "/" needs Shift (German, Nordic), Cmd+Shift+7 opens the list and
   does not start a numbered list.
3. Press Cmd+Shift+\ (the backslash key, or the key that types it): the emoji picker opens for
   the newest message. Close it: the focus is back in the message box.
4. In the self-DM send `[rusty-slack test] take back` and press Cmd+Z at once: the message goes,
   here and in the official client, and its text is in the box. Send it again and choose Edit >
   Undo in the menu bar: the same.

## Reading and layout

Casper's check in rusty-slack itself (`scripts/run`) with the official client beside it, about
5 minutes. The official client must show another conversation, or it marks the channel read itself.
Use a channel with more unread messages than fit on the screen; "Mark unread" on an older message
in the official client makes one. Choose under Preferences, "Mark as read".

1. "Start me where I left off": open the channel. The first unread message is near the top, under
   the New line. Stay without scrolling: after about a second the official client shows the channel
   as read.
2. "Start me at the newest message, and mark the channel read": make it unread again and open it.
   It opens at the bottom, and the official client shows it as read after about a second. Scrolled
   up, a message that arrives stays unread in both.
3. "Start me at the newest message, but leave unseen messages unread": make it unread again, open
   it, scroll, switch away and back. It stays unread in both clients, with the same count of
   mentions. Press Esc: both show it as read.
4. "Prompt to confirm": Shift+Esc asks. Cancel, and nothing changes in the official client.
5. In the official client's Preferences, compare the wording of its Mark as read choices, and a
   Compact channel and a message of one emoji with ours.

Record the answers in docs/reference/preferences.md and move them out of "Guesses".

## People and profiles

Nothing here has run on a real account. About 10 minutes: the agent's reads through `slack-live`
(redacted, and nothing is sent), then Casper's checks in rusty-slack (`scripts/run`). Take `U…`
and `C…` ids from the official client.

```sh
"$live" --shape call users.profile.get '{"user": "U0123ABCD"}'
"$live" --shape call usergroups.list '{"include_users": true, "include_count": true}'
"$live" --shape call conversations.members '{"channel": "C0123ABCD", "limit": 200}'
```

1. Profile: the field names and types, whether `email` and `phone` are there, and the shape of
   `fields` for someone with custom fields and someone without.
2. User groups: an item's fields, and whether `users` comes with it and matches `user_count`. An
   empty list proves nothing.
3. Members: a `members` page of up to 200 and `next_cursor`, or `enterprise_is_restricted` on Grid.

`team.profile.get` and `usergroups.users.list` are not on the tool's allowlist, so the app is the
check:

4. Open a colleague's full profile: the custom fields, their sections and order match the official
   client. No error line.
5. Cmd+Shift+E, then the User groups tab: open a group. The members match. In People, search for
   someone you never talked to: they appear (edge `users/search`), and no "only known people"
   line shows.
6. Edit your own title, then phone, then display name, and save. Each shows in the official
   client, or the dialog gives Slack's reason: note it (this answers whether a member may set them
   with the session token). Put the old values back.
7. In a private test channel, mention someone who is not in it: the dialog names them. Cancel
   sends nothing. "Invite and send" only with a person who agreed to it: the invite reaches them.
   On Grid, note whether the dialog appears at all (the member list then comes from the edge).

Partial `fields` (decides `PROFILE_FIELDS_AVAILABLE`), with two custom fields filled in on your
own profile: set `PROFILE_FIELDS_AVAILABLE` to `true` in `crates/core/src/profile/edit.rs`
without committing it, change one field in rusty-slack and save. The other keeps its value in the
official client. Put the value and the constant back.

Record the answers in docs/reference/slack-web-api.md with the date.

## Files view and the Files and links tab

Casper's check in rusty-slack itself (`scripts/run`), about 5 minutes. Nothing here has run live.

1. Files view: each type filter shows only that type, a person only that person's files, both
   together too. With search text they still hold. Scrolling to the end loads more, and "Clear
   filters" resets.
2. A conversation's Files and links tab, in a channel, a DM and a group DM: files and links newest
   first, the group DM says links are not listed. Compare with the official client.
3. While the tab shows, have someone post: it stays unread, also on your phone. Back on Messages the
   scroll position and draft are as before.
4. Jump to message, from a row of each list, including an old file and a thread reply.
5. Share a file and a link to your self-DM: each arrives with its preview.

Suggestion for `slack-live`, not made: `files.info` and `files.list` are on its allowlist;
`search.files` is not. Adding it as a read would let an agent check the shapes the search filters
read.

## Text snippets

Suggested check in rusty-slack itself (`scripts/run`), about 5 minutes, only in your self-DM. Start
each title with `[rusty-slack test]`.

1. Type two lines in the message box, press Cmd+Shift+Enter, add a title, pick Python, press Create.
   The snippet shows with its lines, the box is empty, and the official client shows the same title
   and type.
2. The same from the reply box of a thread in the self-DM: it lands in that thread.
3. Create one with the type PowerShell: it is posted, as PowerShell or as plain text.
4. Turn Wi-Fi off and press Create: the dialog says why and keeps the text. Turn it on and press
   Create again: it is posted once.
5. Paste a text of nearly 1 MB and create it. One over 1 MB cannot be created.
6. Delete the test messages.

**Probe.** What to record is under "Snippets" in docs/reference/slack-web-api.md. After step 1 the
agent runs `"$live" self conversations.history '{"channel": "self", "limit": 5}'` and notes `mode`,
`filetype`, `title`, `preview`, `lines` and `lines_more` of the file, as far as they are not redacted.

## PDF pages

In rusty-slack on macOS (`scripts/run`), about 2 minutes, nothing is posted. Open a PDF someone sent:
its first page shows in the large view and Left and Right turn it. A protected PDF says "Can't show
this PDF" and offers the download.

## Previous and next

In rusty-slack (`scripts/run`), about 2 minutes, nothing is posted. Open the newest picture of a
channel with many, press Left past the oldest one loaded: older messages load and the pictures go
on, up to the channel's first. The demo only shows this with made-up pages.

## Descriptions of pictures

In your self-DM, about 2 minutes. Send two pictures, one with a name, a description and moved to
second place. In Slack: the names, the order, and the description under the picture's menu. Back in
rusty-slack after a restart, a screen reader says that description on the picture. Repeat as a
thread reply also sent to the channel: `files.share` must keep the order.

## Files after a quit

In your self-DM, about 2 minutes. Attach two files, describe one, quit before sending and start
again: both are back in order, with the description, and upload again. Send them: the message has
each file once.

## Download all

In rusty-slack (`scripts/run`), about 1 minute, nothing is posted. On a message with several files
you do not mind saving, pick "Download all": every file lands in the downloads folder, images and
documents alike, and one toast counts them.

## Deleting your own file

In your self-DM, about 2 minutes. Send a message with only a picture, one with two files and some
words, and one more file. Delete the picture from its message: the row says "This file was
deleted." and Slack shows the same or no message at all (note which). Delete one of the two files:
the other and the words stay. Delete the last file in Slack: it leaves rusty-slack too. Restart:
none of them is back.

## Channel admin

Casper records these from the official web client with the browser's developer tools. `slack-live`
takes no part. Only in a private test channel of his own. The change to private needs a public one:
a new channel he makes for it, that nobody else joins. Note no token or cookie.

For each step record the request (method, parameters, values), the answer and the events on the
socket:

1. Change the public channel to private.
2. Change posting permissions: each choice of who may post, then of who may reply in threads, then
   the @here and @channel switch. Note also where `conversations.info` shows each.
3. Drag a bookmark (`bookmarks.reorder`): to the first place, to the last and between two, then the
   same inside a folder. Note what `left`, `center` and `right` hold each time.
4. Which `permissions.info` name covers changing to private.
5. Edit and remove a bookmark: does the client send `channel` and `bookmark` or `channel_id` and
   `bookmark_id`? rusty-slack sends both with the session token: check there that edit and remove
   work.
6. Unarchive as someone who may not, if such an account is at hand: what `restricted_action` or the
   other refusal looks like.

Then write the request in `crates/slack-api`, with mock server tests, and implement it in the
source (`crates/core/src/source/channel_admin.rs`). No request exists yet for the three, so
flipping a constant alone does nothing useful. Only then set it to `true`:

- `BOOKMARK_ORDER_AVAILABLE` (`crates/core/src/bookmarks.rs`)
- `CONVERT_PRIVATE_AVAILABLE` (`crates/core/src/channel_admin.rs`)
- `POSTING_PERMISSIONS_AVAILABLE` (`crates/core/src/channel_admin.rs`)

Record the answers in docs/reference/slack-web-api.md with the date.

## VIPs and custom emoji

Casper records these from the official web client with the browser's developer tools, as for
channel admin above. Note no token or cookie.

VIPs:

1. Add a VIP and remove one: the request (method, parameters, values) and the answer.
2. Whether `client.userBoot` carries `vip_users`, its exact shape, and the event on the socket
   after a change.
3. The preference name and default of "Always allow notifications from VIPs".
4. With notifications paused: does a plain channel message by a VIP break through?
5. Whether adding a VIP needs a paid plan.

If the write is `users.prefs.set` of `vip_users` as a csv, set `VIP_WRITES_AVAILABLE`
(`crates/core/src/vip.rs`) to `true`. Else change `prefs_set` in `crates/core/src/sync/vip.rs`
to the recorded request first, with mock server tests. A change made in Slack must show in the
app, as Preferences promises.

Custom emoji, in a workspace where Casper may add them (remove them afterwards):

1. Add a picture and an alias: the request, the answer and the errors (name taken, too large,
   not allowed).
2. The real limits: bytes, dimensions, which characters a name takes and how long it may be.
3. `emoji_changed` as it arrives on the gateway.

Then write the request in `crates/slack-api`, with mock server tests, implement
`SlackSource::emoji_add` for the real client, and match `check_name` and `check_picture`
(`crates/core/src/emoji_add.rs`) to the limits. Only then set `EMOJI_ADD_AVAILABLE` there to
`true`: flipping it alone only shows a button that is refused.

Record the answers in docs/reference/slack-web-api.md with the date.

## System options

Only a real machine can confirm these. Use an installed copy.

1. On each system: switch "Start at login" on, log out and in, and the app starts. On Windows and
   Linux it starts without a window, behind the tray.
2. Remove or turn off the login item in the system's settings: the switch follows when the window
   gets focus again with Advanced open.
3. With a screen reader on and the window focused, a message arriving in the open conversation is spoken.
4. Choose a download folder on a drive, unplug it and download: the file lands in Downloads and a
   toast says so. Plug it in again: the next download goes to the drive.

## Drafts & sent and notification sounds

1. Sent on a real account: rows are in time order, note how soon a message just sent is listed
   after a restart, and load more than one page. Send a file without text: its row names the file.
2. Each of our sounds plays on macOS, Windows and Linux, and note what happens with Focus or Do
   not disturb on.

## Screen reader and keyboard check

Needs a person, about 15 minutes, on demo data: `scripts/run --demo`, VoiceOver on (Cmd+F5).
Narrator and Orca later, with Ctrl for Cmd and their own action menus.

1. In an empty message box press Shift+Up. The newest message is read (who, when, text) and a bar
   marks it.
2. Press Up and Down. Each message is read once and stays in view.
3. Open the actions menu (VO+Cmd+Space). It lists what the message allows, such as "Reply in
   thread" and "Add reaction". Choose one and it happens. This needs the app to notice the reader,
   which no test covers.
4. Back on a message, press Tab: the first control of its toolbar (or in the row) is read. Tab a
   few more, then Esc and Shift+Up again. Shift+Tab from a focused message goes to the message box.
5. In the message box type `@a`, `#g`, `:sm` and, in an empty box, `/`. Each time the count is
   heard ("5 suggestions"), Down reads the next one, and Enter inserts the one just read.
6. Open the emoji picker. Arrows read each emoji as words ("sweat smile") and Enter picks it.
   Type a search: its count is heard. Before an arrow, Left and Right move the caret.
7. In each of these, type, press Down twice and listen for the active row and the count: search
   (Cmd+K, counted as "suggestions"), then, counted as "results": "Browse channels" under "Add
   channels", "Forward message", a new message (Cmd+N), "Add people" in a channel's members, and
   Preferences (Cmd+,) > VIP. Text that matches nothing says "No matches" once a list that had
   rows empties.
8. Note whether the counts are too chatty, and whether the reader keeps up while you hold an
   arrow key.
9. VoiceOver off. With Tab and F6, check that the ring is clear on the rail, the sidebar, the
   selected row, a button and inside a dialog. Repeat in light and dark, and with Increase
   contrast (System Settings > Accessibility > Display).
10. VoiceOver on again. Tab to the rail: each item is one stop, read with its unread count; "You"
    says your presence, and paused notifications when they are.
11. Open DMs and Activity, save a message and open Later, open the Pins tab of a channel with pins,
    and open "Drafts & sent" with a draft in it. Each row is one sentence (who or where, unread,
    preview, time or due date). In DMs the row that is open is also said as selected. In Drafts & sent
    reach a row's actions by keyboard: each names its draft.
12. Open a picture. It is read by its alt text or file name. Tab to the zoom slider and use the
    arrows: the percentage is heard. Back on the picture, zoomed, the arrows pan; at fit, Left and
    Right change the file. On a PDF, Page Up and Page Down turn the page. Esc gives the focus back.
13. Quit and run `RUSTY_SLACK_DEMO_CAMERA=send-fails scripts/run --demo`. Attach a file: its tile
    is read with its name and "upload failed", and Retry and Remove are reachable with a visible
    ring. "Couldn't upload" and the file's name is heard once.
14. On the real account (`scripts/run`), in your self-DM only, turn Wi-Fi off and send a message.
    The row says "sending", then "Message not sent" is heard once. Retry and Remove name the
    conversation. Turn Wi-Fi on and Retry: it sends, and a slow send shows "Sending..." after a
    second.
15. Back on demo data. Tab to the sidebar: it is one stop, entered on the open conversation. Up,
    Down, Home and End move over rows, section headers and "Add" rows, each read; nothing opens
    until Enter or Space. On a header, Left folds and Right unfolds, and "collapsed" or "expanded"
    is heard. Tab leaves, and Shift+Tab comes back to the same row. The rail works the same.
16. From the sidebar press F6: the newest message in sight is read, also with a draft in the box.
    F6 again goes to the box, and Shift+F6 back to that message.
17. In Activity, "Drafts & sent" and Scheduled press Down and Up: each row is read as the fill
    moves. Open a row in Activity and in Later: it is then said as selected.
18. Toasts, VoiceOver on, with unread channels: press Shift+Esc (mark all as read). The notice is
    heard, and Tab reaches its Undo. It stays while the pointer or
    focus is on it, else about a minute. Pressing Undo takes it away at once. VoiceOver off, do it
    again and press Cmd+Shift+H within 20 s: the unread marks come back.
19. Dialogs. Open the shortcuts (Cmd+/), the status (Cmd+Shift+Y), Preferences, and a delete
    confirmation from Tab and Space. Each is read with its title, the confirmation with its text,
    Tab stays inside, and Esc puts the focus back on the control it was opened from.
20. VoiceOver off, the window at 1200x800, zoom to 200% (Cmd and +). The formatting strip, then the
    tabs and bookmarks, make room; the header menu has Files, Pins and Bookmarks, and Aa brings the
    strip back. Nothing is cut off that cannot be scrolled to. Cmd+0 afterwards.
21. On Windows, Settings > Accessibility > Text size at 150%, with the app running and after a
    restart. All text and the controls grow with it, the window stays on the screen, and the
    app's own zoom still works on top.

Unreads: only a real account shows whether "Newest first" and "Oldest first" get a latest
message for every conversation.

Search: only a real account shows that Slack reads `with:<@id>` and `is:saved` in message search
(`search.modules`) and in file search (`search.files`).

Preferences: only Windows and Linux machines show that "System font" picks the named family there.

Message rows: only a real account shows that a bot's messages arriving over the realtime socket
carry the same bot id, name and picture as those from history, and so group.

Replies also sent to the channel: only a real account shows that history and the realtime socket
send `root` with a `thread_broadcast`, and how a reply sent to the channel after its post arrives.

Message text: only a real account shows that Slack's `text` carries `>` and `>>>` as `&gt;` and
that the underlined words of a sent message are found (a message with underline, a link and a
quote).

Window: only a real window shows that it opens where and as large as it was quit, also after the
display it was on is gone, and after quitting in full screen.

Copy image: only a real window shows that the picture pastes into another app, full size, also
for a large one (a headless run has no GPU, which Rune's decode waits for).

`+:emoji:`: only a real account shows that `reactions.add` takes the name the box gives, with a skin
tone (`wave::skin-tone-3`) and for a custom emoji alias.

Long text: only a real account shows what Slack does with a message over about 40000 characters
(refused as `msg_too_long`, or cut).

Join and leave lines: only a real account shows that they arrive with `channel_join`,
`channel_leave`, `group_join` and `group_leave`, so that runs of them collapse.

Messages in the wild: only a real account shows which blocks Slack sends that this app does not know
(`markdown`, `table`, `video`, `call`) and in what shape, that files past the plan's limit come with
`mode: hidden_by_limit` and refused ones with `file_access`, and that messages from another company
carry `user_profile`.

Rate limits: only a real account shows how many `users.info` calls a minute Slack takes, whether its
`Retry-After` is always whole seconds, and whether a limit counts per method or per conversation
(`chat.postMessage`).
