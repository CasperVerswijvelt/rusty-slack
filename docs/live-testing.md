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
  `files.upload`) and a few reads, only in the self-DM. The tool finds the self-DM at runtime
  (`auth.test`, then `conversations.open` with the user's own id). Every channel parameter
  (`channel`, `channel_id`, `item_id`) must be the self-DM, one must be given, and no parameter
  may mention another conversation id. Posted `text` and `initial_comment` start with
  `[rusty-slack test]`; `blocks` without it get a prefix line first.
- `gateway --seconds N [--self-only]`: connects to the realtime gateway, sends only pings, and
  records event counts by type and up to 200 redacted events. `--self-only` keeps self-DM events.
- `run [steps]`: several steps in one process, so later steps can use values from earlier replies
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
"$live" self reactions.add '{"channel": "self", "name": "eyes", "timestamp": "1700000000.000100"}'
"$live" gateway --seconds 60 --self-only
echo '[{"call": "client.userBoot"},
       {"call": "conversations.history", "params": {"channel": "$0/channels/0/id", "limit": 1}}]' \
  | "$live" run -
```

Placeholders: `"self"` in a channel parameter is the self-DM, `"me"` in `user` or `users` is the
signed-in user. `"$N/json/pointer"` takes a value from step N's raw reply (memory only). In a
`self` step only id and timestamp parameters (`ts`, `thread_ts`, `timestamp`, `latest`, ...) may
use a reference, so no read content can be copied into the self-DM and read back.

`--team N` picks the workspace by its position in `sessions.json` (default 0). Calls are paced to
about three a second, and a rate limit waits for `Retry-After` and retries once.

A gateway recording must end within an agent's three minutes: keep `--seconds` at 170 or less.

## The Keychain prompt and rebuilds

macOS ties "Always Allow" to the exact binary. So the tool is built once and installed at the fixed
path above by `scripts/install-live-tool`; agents never rebuild it casually and never run it from
`target/`. After an install that changed the binary, the first run that reads the session shows
one Keychain prompt per workspace item, and Casper clicks Always Allow. Installing an unchanged
binary changes nothing.

Rebuild only when the tool itself must change (a new allowlisted method, a redaction fix). New
tests need no rebuild: they are new `call`, `self` or `run` invocations.

Refused requests, `help` and `methods` never read the Keychain.
