# Image viewer (official Slack, dark)

Measured from Casper's shots `viewer/6.png` (the viewer open, controls showing) and
`viewer/7.png` (its `...` menu). Both are 2x: 1470 x 1722 px for a window of 735 x 861 logical px.
The numbers below are logical px (px / 2) at 100% zoom and are used as they are, with no `z()`.
Scripted: pixel scans of rows and columns of the shots. x is from the panel's left edge, y from
its top edge, unless the row says otherwise. `scripts/check-viewer-snap` checks a demo snap
against them.

## Panel

The viewer is a rounded panel inset from the window, over a dimmed backdrop that covers the
window. The panel starts below the title bar: nothing of the viewer (header, close, controls)
draws above the title bar's bottom edge, on any platform.

| Part | Value |
|---|---|
| Panel, left, right and bottom inset from the window | 27 (outer edge including the border) |
| Panel top | the title bar's bottom edge (`TITLE_BAR_H`). 40 here, as in the shot |
| Border | 1, (39, 41, 44) |
| Fill | (7, 9, 14) |
| Radius | about 12 |
| Image room | the panel less 24 at each side and 56 above and below. The image fits it and is never scaled past its natural size |

## Header, top left

| Part | Value |
|---|---|
| Avatar | x 13, y 13.5, 36 x 36, radius about 6 |
| Name | x 57 from the panel (8 after the avatar), 14 px, bold, white |
| Subtitle | "5 hours ago - filename" (an en dash in the app), 12 px regular, white like the name (measured: the ink reaches 251 in the shot) |
| Close glyph | 13.5 wide, ink right edge 20.5 and top 20 from the panel's top right |

## Controls, bottom left

Boxes are 31.5 tall, 1 border (47, 48, 48), radius 6, bottom 11 from the panel's bottom, 8 apart.

| Part | Value |
|---|---|
| Rotate box | x 13 to 48 (35 wide), glyph 14 |
| Zoom box | x 56 to 182 (126 wide) |
| Minus, plus | 14 wide glyphs, x 68 and x 157 |
| Slider track | 54 wide, 1 tall, (53, 54, 58) |
| Slider knob | 12.5, blue (28, 153, 206), on the track at the zoom's place (log scale, fit to 400%) |

## Actions, bottom right

Download, then `...`, 32 pitch, the `...` ink ending 23 from the panel's right edge. Official
Slack has "+ ALT", a side panel toggle and "open in new window" between them. None is built, so
the download button sits next to `...`.

## Menu (`7.png`)

| Part | Value |
|---|---|
| Width | 221 |
| Background | (33, 36, 40), separator (60, 63, 67) |
| Items built | View thread (only for a message in a thread), Open (disabled until downloaded), Copy link to file |

## Behaviour (not pixels)

- A video in the viewer has no zoom, pan or rotate; a click on it plays or pauses.

Click on the image toggles fit and the larger of 100% and twice the fit (within the zoom limit) at the click point, so an image near its full size still zooms (our rule, `Zoom::toggle_at`). Scroll and pinch zoom around the
pointer, a drag pans, the zoom clamps at 400%. The header and both control groups fade out when
the pointer is not over the viewer. Math in `slack_core::viewer`.

Keys on a zoomed picture or page: the arrows pan. On the focused zoom slider the arrows zoom one
step, Page Up and Page Down three (on a PDF they turn the page), Home and End go to fit and the
limit.

## Previous and next (ours)

Images, GIFs and videos of one list; a PDF and a text file have none of this. Round buttons,
32 x 32, lie over the stage 12.5 from the panel's left and right sides, vertically centred, on a
black disc at 70% with a white 16 glyph. They fade with the controls, are disabled at the ends
(no wrap) and spin while older or newer pictures load. "3 of 7" follows the subtitle. A list of
one picture has neither buttons nor count.

Left and Right step too on a fitted picture; on a zoomed one the arrows pan, and only the side
buttons step. A step fits and unturns the new picture, stops a video that played
and crossfades. A video stepped to does not start by itself. Closing goes to the thumbnail of
the shown picture when it is on screen, else the view fades and the focus returns to what
opened it.

## A PDF (ours, D13)

macOS only. The page is a picture (longest side 2400 px): zoom and pan as for images, up to the
drawn pixels, no rotate. Bottom centre: Previous, "2 of 14", Next, in a box like the controls
beside it (150 x 31.5, level with them). Page Up and Page Down turn the page, also from the zoom
slider. Left and Right turn it on a fitted page and pan a zoomed one; the old page stays until the new one is drawn. Failure: "Can't show this PDF" with Download.

Each open PDF is drawn by a child process: the app started again with a hidden argument
(`crates/pdf`), ended when the view closes. An answer that takes over 15 s, a child over 1 GB or a
crash is a failure as above, for that PDF only. The child has no network, writes no files and reads
none of the user's others.
