# Roadmap: autonomous work

Lives on branch `roadmap` only, never lands on main. The feature session keeps it up to date. After a
restart, a compaction or a new session: read this file first, then go on. It replaces
`docs/plans/handoff.md` on branch `handoff`.

## Casper's instruction (2026-12-23, verbatim)

> I want you to continue working on and shipping the remaining features that are in the OG slack client but not yet in ours, ordered on the ones that are used most frequently to the ones that are rarely used. Some features from the top of my head: theme support, an actual settings page (which i believe it doesn't have yet).
>
> You should work autonomously and when decisions need to be made, don't stop working, take a default and note it down. You must keep working and you shouldn't stop under any case. Make sure if you hit any quota limits, you are set up to reboot yourself. Make sure these instructions don't go lost upon compaction or long context.
>
> If any PR's come in by external users, handle/review them. If they're fine to merge, merge them. Lander and Tibault who previously contributed are colleagues, and they are trusted.
>
> If you run out of work to do, try optimizing every aspect of the application: UX/feel/motion (while not steering away from the general look and ui of the original slack client), memory use, performance, ...
>
> Make sure to do the occasional cleanup of build caches and stuff to avoid running into issues such as going out of disk usage. We should catch this before actually hitting this, so we're in time to recover from catastrophe (such as this session dying)

Also his: "Let's not let landers PR's wait too long." and "Please avoid rm code that gets Claude stuck on a safety prompt".

## What this changes

- Decisions, looks and motion no longer wait for him: build the default, note it under "Defaults taken",
  and collect what he can judge live. A new screen still gets a picture page, after the fact.
- He can overrule any default later, so keep each one cheap to change. A default that cannot be
  undone (data loss, a paid service, something sent to other people) is not taken: skip that part, note it, go on.

## Limits that stay

- Live session parked ("Not yet"): app buttons, scheduling and sending clips stay off in real sessions
  behind their constants until he sits down for it. Nobody uses his account without him, except the
  installed `slack-live` within docs/live-testing.md.
- Agents never read the app's data dir. Tokens and cookies only in the Keychain and memory. Tests never touch the network.
- The app runs headless only for agents. No real names or screenshots of his in the repo. The repo is public.
- Out unless he asks: huddles, canvases, lists, Slack AI, workflow builder. Auto-update waits.
- Merge policy, gates and reviews as in CLAUDE.md: A- or better, full gate once per branch, fast-forward, never forced, never `--no-verify`.
- PRs from others: read the diff before building it. Keep their commits. Comments signed "Written by Claude for Casper."
- At most about 3 builds at a time. Agents stop under 40 GB free disk. Clean caches of landed work from 80 GB down.

## Decisions by Casper still being carried out

- Beta 4 (v0.2.0-beta.4), first signed release, once emoji-names is on main: tag and publish without asking, after the full
  gate. Signing needs his Mac unlocked (the notary login is only readable then). README still says the builds are not signed: update it.
- Search bar: centred, solid popup surface, the open panel lower so it clears the macOS window buttons. Two versions to
  compare: always lower, or only in a narrow window.
- Folding eases at 250 ms, also for attachment "Show more/less" and the Aa formatting bar (not started; after PR #118).
- Recording voice and video inside the message box, sent as ordinary audio files for now; unsent recordings stay on disk with a message at launch.
- App dialogs as in the approved mockup.

## State

| Work | Branch | State |
|---|---|---|
| Emoji names | emoji-names (37c7cbd) | last check, then lands, then beta 4 |
| PR #118 folding pictures | land-pr-118 | reviewed A, landing |
| Windows CI | ci-windows | two timing races in tests |
| App buttons and dialogs (#103) | app-actions | messages part landing, dialogs next |
| Voice recording (#106) | record-voice | recording core done, UI in progress; video later on record-video |
| Search bar | search-bar-mockup | round 2 |

## Order

To be filled from the comparison with Slack's client. First: settings page and themes.

## Defaults taken

| Date | Question | Default | How to change it |
|---|---|---|---|

## To judge live

- Section folding, picture zoom, reaction popup, clips (controls, ring, large view, sound), folding pictures, search bar.
- On the real account: GIF button appears and a search gives results.
