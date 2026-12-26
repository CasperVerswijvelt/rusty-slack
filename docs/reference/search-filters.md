# Search sort and filters

Read from Slack's public pages on 2026-12-24. Nothing here was tried on a real account for this
page: the live checks are in [../live-testing.md](../live-testing.md), "Search sort and filters".
What `search.modules` was probed with is in [search-modules.md](search-modules.md).

## Sources

- [`search.messages`](https://docs.slack.dev/reference/methods/search.messages)
- [`search.files`](https://docs.slack.dev/reference/methods/search.files)
- [Help article 202528808, "Search in Slack"](https://slack.com/help/articles/202528808)

## Documented

Both methods take:

| Param | Values |
|---|---|
| `sort` | `score` (default) or `timestamp` |
| `sort_dir` | `desc` (default) or `asc` |
| `count` | default 20, maximum 100 |
| `page` | from 1, maximum 100 |

- The help article: `from:@name`, `in:#channel`, `before:`, `after:`, `on:`, `during:` (a month
  or a year), `has:pin`, `has::emoji:`, `is:saved`, `is:thread`, `with:`, `-in:`, `-from:`,
  `rep*`.
- The `search.messages` page adds `in:<@UserID>`, `from:<@UserID>` and `from:botname`.

`search.files` is documented but we never tried it on a real account. It is not on the
`slack-live` allowlist, and its test fixture follows the documented shape.

## Guesses

Not documented on those pages. The app relies on them:

- `has:link`, `has:file` and `has:reaction`.
- `with:<@UserID>` for a picked or known name.
- Dates written as `YYYY-MM-DD`.
- `before:` and `after:` leaving their own day out.
- A repeated modifier meaning either one (OR). The pickers never write one twice.
- `from:@name` for a name that matches no user: a typed `from:botname` is sent in this form.
- The sort names "Most relevant", "Newest", "Oldest" and the date presets, as in Slack's
  desktop client.

Unprobed: `sort` on the web-only `search.modules`.

## What the app sends

| Order | Messages | Files |
|---|---|---|
| Most relevant | `search.messages`, `score` `desc` | `search.modules`, no sort |
| Newest | `search.messages`, `timestamp` `desc` | `search.files`, `timestamp` `desc` |
| Oldest | `search.messages`, `timestamp` `asc` | `search.files`, `timestamp` `asc` |

Files use `search.files` for the dated orders because a sort that `search.modules` ignores would
show a false order.
