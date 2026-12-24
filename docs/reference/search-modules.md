# search.modules (files and people)

Probed 2026-12-22 through the installed `slack-live` tool: reads only, `call` with `--shape`
and one redacted reply per module, 9 calls. No values are recorded here. Fixtures with fake
values, files only: `crates/slack-api/tests/fixtures/search_modules_files*.json`. In them the
`pagination` key names and the image fields are illustrative, not recorded.

`search.modules` is web-only. The tool allowlists it, but not `search.modules.people` or
`search.files`, so those are "unprobed". Sort orders and query modifiers are in
[search-filters.md](search-filters.md).

## Request

Form POST like `search.messages`, token in the body. Working params:

| Param | Value | Notes |
|---|---|---|
| `module` | `files` or `people` | Required. A bad module answers `invalid_arguments`. |
| `query` | text | Required. Missing answers `invalid_arguments`. |
| `count` | number | Page size. 3 worked. Maximum unprobed. |
| `page` | number from 1 | Page 2 works for both modules. |

Unprobed: `sort`, `sort_dir`, `channel_type`, `cursor`, filter params, `highlight`.
Error shape as for every method: `{"ok": false, "error": "invalid_arguments"}`.

## Reply envelope (both modules)

| Field | Type | Notes |
|---|---|---|
| `ok` | bool | |
| `module`, `query` | string | Echo of the request. |
| `items` | array | The results, flat objects (no `file` or `user` wrapper). |
| `pagination` | object of 6 numbers | See below. |
| `filters`, `manual_filters`, `ai_filters` | object | Empty in every probe. Ignore. |
| `filter_suggestions` | object | Present on people: `title: [{value, facet_count, checked}]`. Ignore. |

Paging is page based, not a cursor. `pagination` holds six numbers. The tool hides the key
names of that object, so they are inferred from the values: `page`, `per_page`, `first` and
`last` (1-based index of the first and last hit on the page), `total_count`, `page_count`.
Checked on page 2 with `count` 3: `first` 4, `last` 6, `page_count` equal to
`ceil(total_count / per_page)`. The names are unprobed. Task 2a should read them leniently
(missing reads as 0) and treat a page with fewer than `count` items, or `page >= page_count`
when known, as the last page.

Empty result: `ok: true`, `items: []`, the same envelope, `pagination` still six numbers
(values unprobed). On people `filter_suggestions` stays (its content when empty is unprobed).

## Files item

Flat file object. Confirmed names and types:

- strings: `id`, `iid`, `name`, `title`, `search_name`, `search_title`, `mimetype`, `filetype`,
  `pretty_type`, `mode`, `user` (uploader id), `user_team`, `username`, `url_private`,
  `url_private_download`, `permalink`, `permalink_public`, `external_type`, `file_access`,
  `edit_link`; `preview`, `preview_highlight`, `search_preview` on text-like files only
- numbers: `size` (bytes), `created` and `timestamp` (unix seconds), `lines`, `lines_more`
- bools: `is_public`, `is_external`, `editable`, `display_as_bot`, `has_rich_preview`,
  `public_url_shared`, `preview_is_truncated`, `skipped_shares`
- array: `editors` (empty)
- an image file has about 17 more numbers and 5 strings whose key names the tool hides. By
  their values they are the `thumb_*`, `thumb_*_w`, `thumb_*_h`, `original_w`, `original_h`
  fields of `files.list`. Names unprobed.

Differences from the existing types:

- `types::File` parses `id`, `name`, `title`, `mimetype`, `filetype`, `size`, `url_private`,
  `url_private_download` and `permalink` as is. Thumbnail fields: unprobed.
- `FileEntry` (`files.list`) has `channels`, `groups`, `ims` (where it was shared). Search
  items have none, so a search result carries no channel: use empty lists.
- `user` and `created` are as in `files.list`. `timestamp`, `username`, `user_team` and the
  preview fields are extra.
- Paging is `pagination.*`, not `paging.{page,pages,total}`.

## People item

Flat user object, not the shape of `types::User`:

- top level: `id`, `username` (handle), `team_id`, `iid`, `phone` (strings), `timestamp`
  (number), `enterprise_user` (null in every probe), `similar`, `top_terms` (bool),
  `is_restricted`, `is_ultra_restricted` (bool or null), `profile` (object)
- `profile` has about 26 keys (strings, one array, one object, nulls, one bool). The tool
  hides the key names. By length and type it is a full Slack profile, but which key is the
  display name, real name, title or avatar is unprobed.
- not at top level: `name`, `real_name`, `deleted`, `is_bot`. Whether they sit in `profile`
  is unprobed.

`types::User` reads `name`, `real_name`, `is_bot` and `deleted` at the top and display name,
title and images under `profile`. A search item has `username` instead of `name` and no flags
at the top, so the `User` parser cannot read it unchanged.

## Recommendation for task 2a

- Files: `search.modules` with `module=files`, `query`, `count=20`, `page` from 1. Confirmed
  live, flat items, `File` parses them. Build `FileEntry` with empty share lists. Paging as
  described above.
- People: keep the existing `edge_users_search`. Its fields (`id`, `name`, `real_name`,
  `is_bot`, `deleted`, `profile.{display_name,real_name,image_72}`) are known and parsed,
  while the people item cannot be mapped without its profile key names. It takes `count`
  and no page, so People shows one page and no "next page".
