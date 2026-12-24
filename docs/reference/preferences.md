# Preferences: messages, mark as read, emoji, animations

Read from Slack's public help pages on 2026-12-24. Nothing here was tried on a real account: the
live check is in [../live-testing.md](../live-testing.md), "Reading and layout". What the app
does where Slack says nothing is in [../review-later.md](../review-later.md), "Reading and layout
defaults".

## Documented

[Change how messages are displayed](https://slack.com/help/articles/213893898-Change-how-messages-are-displayed):

- Clean "displays member profile photos beside their messages".
- Compact "uses less white space between messages and hides member profile photos". The page has
  no option to show photos in Compact.

[Manage your emoji preferences](https://slack.com/help/articles/4406393601683-Manage-your-emoji-preferences):

- Preferences, Messages & media, Emoji: "Choose to make emoji larger in messages without text" and
  "Show one-click reactions on messages". With the second one on, you select three emoji.
- Owners and admins can choose the default one-click reactions.
- The default skin tone is chosen in the emoji picker: the hand icon, then "Choose a default skin
  tone".

[Manage animated images and emoji](https://slack.com/help/articles/228023907-Manage-animated-images-and-emoji):

- Preferences, Accessibility, "Other display options": "Automatically play animations in Slack".
  It covers custom emoji and GIFs.

## Guesses

From memory of the official client, not on those pages:

- The three choices under "When I view a channel:" and "Prompt to confirm when marking everything
  as read", with their wording. That the first one marks the channel read on opening, though the
  newest message is not on screen, follows from its wording.
- A Compact row: time, then name, then text on one line; wrapped lines under the name; a follow-up
  message shows its time on hover only.
- Large emoji: 32 px at Slack's 100 %, at most 23 emoji in the message.
- A GIF that stands still plays while the pointer is over it.

Unprobed: the names of the account preferences behind all of these. The app keeps its own choices
on this computer and never calls `users.prefs.set` for them.
