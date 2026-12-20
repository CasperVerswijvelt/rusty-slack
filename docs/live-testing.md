# Live testing with slack-live

`slack-live` is the only way agents use Casper's real Slack session. It reads the session from
the Keychain as the app does, keeps the token and cookie in memory only, and enforces its rules
itself: callers cannot turn redaction off or write outside the self-DM. It supersedes the old
`slack-probe` (its shape output is `--shape`).

Casper's terms: "Read + self-DM".

## What it may do

- `call <method> [params]`: read methods on the allowlist only (`slack-live methods` prints it).
  Anything else is refused before any request. Never `users.list`.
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
- `gateway --seconds N [--self-only]`: connects to the realtime gateway, sends only pings, and
  records event counts by type and up to 200 redacted events. `--self-only` keeps self-DM events.
  `N` is at most 150 and the handshake counts against it.
- `run [steps]`: up to 50 steps in one process, so later steps can use values from earlier replies
  without the caller seeing them.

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

`--team N` picks the workspace by its position in `sessions.json` (default 0).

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
one Keychain prompt per workspace item, and Casper clicks Always Allow. Installing an unchanged
binary changes nothing.

Rebuild only when the tool itself must change (a new allowlisted method, a redaction fix). New
tests need no rebuild: they are new `call`, `self` or `run` invocations.

The whole request (method and parameter allowlists, channel guard, blocks, references) is checked
with placeholder ids before the session is read, and so are the shared rate limits. Refused
requests, `help` and `methods` never read the Keychain and never call Slack.
