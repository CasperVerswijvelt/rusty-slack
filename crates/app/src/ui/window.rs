//! The window: `view`, the main layout and the status fades.

use super::*;
use rune::{ChromeInsets, ColorScheme};
use slack_core::record::ScreenFlags;
use slack_core::{Appearance, SavedWindow};

/// Whether a status change fades. One that lands within `Motion::MEDIUM` of the window's start
/// (its logical clock, which is 0 until the first frame) comes in with the window instead.
pub(super) fn status_fades(tx: &Tx) -> bool {
    tx.clock() >= motion::Motion::MEDIUM.as_secs_f64()
}

thread_local! {
    /// The native window, for its screen and size (Rune hands it to `on_window` only).
    static WINDOW: std::cell::RefCell<Option<rune::WindowHandle>> = const { std::cell::RefCell::new(None) };
}

/// Keeps the native window (each time it is created).
pub fn on_window(w: &rune::WindowHandle) {
    WINDOW.with(|c| *c.borrow_mut() = Some(w.clone()));
}

/// A hidden or covered window holds animated emoji and images on their frame and stops a
/// recording; shown, they play.
/// Showing also sets the window's minimum size for the saved zoom.
pub fn on_visibility(s: &mut State, visible: bool, tx: &mut Tx) {
    tx.set_animated_images_paused(!visible);
    if visible {
        // Another window coming back says nothing of a closed main one.
        if s.in_main() {
            s.window_reopened();
        }
        sync_min_size(s, tx);
    } else {
        let hidden = ScreenFlags {
            window_hidden: true,
            ..ScreenFlags::default()
        };
        s.record_away(hidden, tx);
        s.save_window();
    }
}

/// `on_visibility` hears only changes after the first frame, so the first placement (delivered
/// once after the window shows) sets the minimum for the saved zoom; a move to another screen
/// sets it again. Rune calls this on move, resize and scale only, never every frame.
pub fn on_placement(s: &mut State, p: rune::WindowPlacement, tx: &mut Tx) -> bool {
    let screen = p
        .work_area
        .map(|(_, size)| slack_core::screen_points(size, p.scale));
    if s.frame.min_screen != Some(screen) {
        sync_min_size(s, tx);
    }
    if s.in_main() {
        s.window_placed(&p, tx);
    }
    // Windows only: a snap or a program can go below the minimum there. A tiling window manager
    // on Linux would fight a resize.
    if s.os == "windows" && !p.full_screen && !p.maximized && !p.minimized {
        s.grow_back(&p, tx);
    }
    false
}

/// Where the main window is.
pub(super) fn main_placement() -> Option<rune::WindowPlacement> {
    WINDOW.with(|c| c.borrow().as_ref()?.placement())
}

/// The saved window as Rune reopens it.
pub fn placement_of(w: SavedWindow) -> rune::WindowPlacement {
    rune::WindowPlacement {
        position: (w.x, w.y),
        content_size: (w.width, w.height),
        scale: w.scale(),
        maximized: w.maximized,
        full_screen: w.full_screen,
        ..Default::default()
    }
}

impl State {
    /// The real app keeps its window's place; `restored` is what this run opened with.
    pub fn remember_window(&mut self, restored: Option<SavedWindow>) {
        self.keeps_window = true;
        self.fit_window |= restored.is_some();
    }

    /// Off macOS every start fits its first placement: the first size was fitted to the primary
    /// screen, and the window may open on a smaller one.
    pub fn fit_first_placement(&mut self) {
        self.fit_window = true;
    }

    /// Notes where the window is. Written when it is hidden or closed, and at quit: a drag
    /// reports many places. A first placement larger than its screen or off it is brought inside, once.
    fn window_placed(&mut self, p: &rune::WindowPlacement, tx: &mut Tx) {
        if self.keeps_window {
            self.keep_place(p);
        }
        let fit = std::mem::take(&mut self.fit_window);
        if fit && !p.full_screen && !p.maximized && !p.minimized {
            self.fit_to_screen(p, tx);
        }
    }

    fn keep_place(&mut self, p: &rune::WindowPlacement) {
        let now = SavedWindow {
            x: p.position.0,
            y: p.position.1,
            width: p.content_size.0,
            height: p.content_size.1,
            scale_percent: (p.scale * 100.0).round() as u32,
            maximized: p.maximized,
            full_screen: p.full_screen,
        };
        self.settings.window = SavedWindow::remember(self.settings.window, now, p.minimized);
    }

    /// Fits the size, then the place, to the screen holding most of the window, else the
    /// primary one.
    fn fit_to_screen(&mut self, p: &rune::WindowPlacement, tx: &mut Tx) {
        let primary = || {
            let d = rune::displays().into_iter().find(|d| d.primary)?;
            let ((x, y), size) = d.work_area();
            let at = (f64::from(x) / d.scale, f64::from(y) / d.scale);
            Some((at, slack_core::screen_points(size, d.scale)))
        };
        let Some((corner, screen)) = p.logical_work_area().or_else(primary) else {
            return;
        };
        let scale = p.scale.max(1.0);
        let at = p.logical_position();
        let inner = (
            f64::from(p.content_position.0) / scale,
            f64::from(p.content_position.1) / scale,
        );
        // A system title bar takes of the height. macOS keeps the whole screen for the content.
        let title = match self.os {
            "macos" => 0.0,
            _ => (inner.1 - at.1).max(0.0) as f32,
        };
        let room = (screen.0, screen.1 - title);
        let min = slack_core::min_window(self.zoom_factor(), Some(room));
        let mut size = p.logical_content_size();
        if let Some(to) = slack_core::fitted_to_screen(size, room, min) {
            tx.resize_window_instant(to);
            size = to;
        }
        let area = (corner, (f64::from(screen.0), f64::from(screen.1)));
        let size = (f64::from(size.0), f64::from(size.1));
        let to = slack_core::window_onto_screen(at, inner, size, area);
        if let (Some(to), Some(app)) = (to, &self.app) {
            app.set_logical_position(to);
        }
    }

    /// Grows the window in turn back to its minimum, once per undersized result. Rune's resize
    /// keeps it on its screen.
    fn grow_back(&mut self, p: &rune::WindowPlacement, tx: &mut Tx) {
        let Some((_, screen)) = p.logical_work_area() else {
            return;
        };
        let (zoom, size) = (self.zoom_factor(), p.logical_content_size());
        let min = match self.in_main() {
            true => slack_core::min_window(zoom, Some(screen)),
            false => slack_core::min_conversation_window(zoom, Some(screen)),
        };
        let Some(to) = self.frame.undersized.grow(size, min) else {
            return;
        };
        tx.resize_window_instant(to);
    }

    /// Writes the window's place when it moved since the last write.
    pub fn save_window(&mut self) {
        if self.keeps_window && self.settings.window != self.saved_window {
            self.saved_window = self.settings.window;
            self.change_settings(|_| {});
        }
    }
}

/// The visible area (width, height in points) of the screen `window` is on; the primary
/// screen's before the window has one.
pub(super) fn window_screen(window: Option<&rune::WindowHandle>) -> Option<(f32, f32)> {
    let own = window.and_then(rune::WindowHandle::display);
    let d = own.or_else(|| rune::displays().into_iter().find(|d| d.primary))?;
    Some(slack_core::screen_points(d.work_area().1, d.scale))
}

impl State {
    /// Native menus, file panels and window buttons follow the light or dark choice.
    /// System clears the override.
    pub(super) fn apply_color_scheme(&self) {
        let Some(app) = &self.app else { return };
        app.set_color_scheme(match self.settings.appearance {
            Appearance::System => ColorScheme::System,
            Appearance::Light => ColorScheme::Light,
            Appearance::Dark => ColorScheme::Dark,
        });
    }
}

/// A zoom step, from a key or Preferences: saved, and the window's minimum follows.
pub(super) fn zoom(s: &mut State, tx: &mut Tx, step: fn(&mut Settings)) {
    s.change_settings(step);
    sync_min_size(s, tx);
}

/// The native window in turn.
fn turn_window(s: &State) -> Option<rune::WindowHandle> {
    match s.in_main() {
        true => WINDOW.with(|c| c.borrow().clone()),
        false => s.win.native.handle(),
    }
}

/// Sets the minimum size of the window in turn for the zoom (`slack_core::min_window`), never past the visible
/// area of the window's own screen, and grows the window to it when it is smaller. Where the cap
/// bites, the layout degrades instead of growing. The growth is one resize that Rune clamps to the
/// screen; a full-screen, zoomed or minimized window is left alone (Rune's resize does not skip
/// them). Rune reports no tiled state, so a tiled window may be resized.
pub(super) fn sync_min_size(s: &mut State, tx: &mut Tx) {
    let window = turn_window(s);
    let (zoom, screen) = (s.zoom_factor(), window_screen(window.as_ref()));
    s.frame.min_screen = Some(screen);
    s.frame.min_zoom = Some(zoom);
    let min = match s.in_main() {
        true => slack_core::min_window(zoom, screen),
        false => slack_core::min_conversation_window(zoom, screen),
    };
    tx.set_window_size_limits(Some(min), None);
    let placement = window.and_then(|w| w.placement());
    if let Some(p) = placement.filter(|p| !p.full_screen && !p.maximized && !p.minimized) {
        let k = p.scale.max(1.0) as f32;
        let current = (p.content_size.0 as f32 / k, p.content_size.1 as f32 / k);
        if let Some(to) = slack_core::grown_to_min(current, min) {
            tx.resize_window_instant(to);
        }
    }
}

/// `AppSpec.poll`: runs at every frame and after every handler, so the title follows whatever changed the
/// main pane, an edit box due for a reveal is scrolled to, and the day chips follow the date (true
/// when the day moved).
pub fn poll(s: &mut State, clock: f64, tx: &mut Tx) -> bool {
    let (own, shared) = s.poll_window(clock, tx);
    s.open_windows(tx);
    s.refocus_profile_edit(tx);
    let drafted = s.drafts_poll(tx);
    s.keep_restored_new_message();
    let docked = s.poll_list(tx);
    redraws(own, shared || docked || drafted, tx)
}

/// What a poll says: `own` changed only what the window in turn draws, `shared` maybe more.
pub(super) fn redraws(own: bool, shared: bool, tx: &mut Tx) -> bool {
    if own && !shared {
        tx.local_only();
    }
    own || shared
}

impl State {
    /// The part of [`poll`] that any window needs for its own conversation. What moved, for
    /// [`redraws`].
    pub(super) fn poll_window(&mut self, clock: f64, tx: &mut Tx) -> (bool, bool) {
        let taken = self.take_next(tx);
        // The main one's follows the wake (`refresh_where`).
        if !self.in_main() {
            self.sync_pdf();
        }
        let title = self.title();
        if title != self.frame.title {
            tx.set_title(title.clone());
            self.frame.title = title;
        }
        // The zoom moved in another window, or the system's text size while the app runs: the
        // minimum follows.
        let zoom = self.zoom_factor();
        // Off macOS the text size is taken before any placement too, as Wayland gives none.
        let first =
            self.os != "macos" && self.frame.min_zoom.is_none() && self.text_scale.get() != 1.0;
        if first || self.frame.min_zoom.is_some_and(|z| z != zoom) {
            sync_min_size(self, tx);
        }
        if first {
            // The first placement sets it once more, for its screen, and grows the window.
            self.frame.min_screen = None;
        }
        self.apply_edit_reveal(tx);
        self.flash_poll(tx);
        self.poll_dialog_focus(tx);
        self.channel_tab_poll(tx);
        self.tabs_dialog_poll(tx);
        let invited = self.absent_poll(tx);
        self.say_dm_notice(tx);
        self.keep_open_edit();
        // A pane edge let go of: its width is saved, and the other pane fits beside it.
        let refit = self.save_widths(false) && self.layout_swapped();
        if refit {
            tx.instant();
        }
        // After the layouts are fitted: a covering thread hides the list and its clip.
        let clip_moved = self.clip_poll(clock, tx);
        let record_moved = self.record_poll(clock, tx);
        let ticked = self.record_ticked();
        let opened = self.poll_slash_open(tx);
        let day_moved = super::day_jump::poll(self, clock, tx);
        self.poll_copy(tx);
        for text in std::mem::take(&mut self.win.says) {
            tx.announce(text, rune::LiveRegion::Polite);
        }
        for action in std::mem::take(&mut self.win.asked) {
            self.menu_here(slack_core::MenuBarCommand::Window(action), tx);
        }
        // What the menu bar offers follows what every handler changes.
        self.in_turn_of(super::windows::WinId::MAIN, State::update_app_menu);
        let own = taken || clip_moved || ticked;
        let shared = invited || refit || record_moved && !ticked || opened || day_moved;
        (own, shared)
    }

    pub(super) fn zoom_factor(&self) -> f32 {
        slack_core::zoom_factor(self.settings.zoom_percent, self.text_scale.get())
    }

    /// What the main pane shows in place of the conversation, in the order `main_window` picks.
    fn pane_name(&self) -> Option<&'static str> {
        let v = self.view_state();
        if self.new_msg.is_some() {
            Some("New message")
        } else if v.search.is_some() {
            Some("Search results")
        } else {
            v.view.as_ref().and_then(|d| views::pane_title(d.kind))
        }
    }

    /// The window title.
    fn title(&self) -> String {
        if self.shows_signin() {
            return slack_core::APP_NAME.to_string();
        }
        self.view_state().window_title(self.pane_name())
    }
}

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    s.sidebar_window.window_h.set(cx.window_height());
    let (t, dark) = themed(s, cx);
    s.arrange.drawn_in(&t);
    let window = if s.shows_signin() {
        // A quit can be held here too.
        root(signin::screen(s, &t), quit_confirm::view(s, &t))
    } else {
        // Read only while the viewer is open: a resize rebuilds the view only then.
        let size = s.viewer.is_some().then(|| cx.window_size());
        let window_w = cx.window_width();
        let top = (cx.titlebar_inset(), cx.chrome_insets());
        // On our title bar; the sign-in screen keeps the system's colour.
        cx.caption_color(t.frame_text);
        main_window(s, &t, dark, (window_w, cx.window_height(), top), size)
    };
    measured(window).on_window_focus(|s: &mut State, focused, _| s.window_focus(focused))
}

/// What every window reads and sets before it draws: the theme and whether it is dark, the zoom,
/// the motion and the focus ring.
pub(super) fn themed(s: &State, cx: &mut Cx<State>) -> (Theme, bool) {
    // The saved choice, or the system's appearance: Rune re-runs the view when that changes.
    // On macOS it stays the real system value under `apply_color_scheme`'s override.
    let dark = s.settings.appearance.is_dark(cx.system_dark());
    s.system_dark.set(cx.system_dark());
    let contrast = cx.system_increased_contrast() || s.force_contrast;
    s.text_scale.set(cx.system_text_scale());
    s.underline_links
        .set(s.settings.underline_links || cx.differentiate_without_color());
    s.animations_play
        .set(s.settings.animations_play(cx.system_reduced_motion()));
    // Before any row asks for its picture.
    s.apply_animations();
    // Read before any pane is built: a resize rebuilds the view.
    s.frame.low.set(slack_core::low_window(cx.window_height()));
    let zoom = s.zoom_factor();
    s.track_scale(cx.env().scale, zoom);
    cx.zoom(zoom);
    // The window buttons Rune draws off macOS are as tall as our bar.
    cx.titlebar_height(theme::TITLE_BAR_H * zoom);
    motion::Motion::sync(cx, s.settings.reduce_motion);
    s.frame.hoverless.set(cx.hover_none());
    s.reader_on.set(cx.a11y_active() || s.reader_listening);
    let choice = s.drawn_theme();
    let palette = slack_core::palette(choice.theme, choice.custom.as_ref());
    let mut t = Theme::themed(dark, contrast, &palette);
    let ends = cx.chrome_insets();
    if s.os != "macos" && (ends.leading > 0.0 || ends.trailing > 0.0) {
        t.dialog_top = theme::TITLE_BAR_H;
    }
    // The ring of the pane, popups and modals; the rail, the sidebar and filled buttons set their
    // own.
    cx.focus_ring(theme::RING_W, t.ring_offset, t.focus_ring);
    cx.help_look(tooltip::look(dark, &t));
    (t, dark)
}

/// `window` with the watches every window has.
pub(super) fn measured(window: El) -> El {
    window
        .on_focus_within_change(State::window_focus_within)
        // The window in view points: it changes with the window's size and with the zoom.
        .on_layout_tx(|s: &mut State, r: [f32; 4], tx: &mut Tx| {
            // The rail folds its tabs by this: in an instant commit, as a resize moves nothing.
            // The first report is no resize, and must not take the motion of what came with it.
            if s.frame.window_h > 0.0 && s.frame.window_h != r[3] {
                tx.instant();
            }
            s.frame.window_h = r[3];
            // Grown: the strip Aa brought back counts for the low window only.
            s.frame.low_strip_shown &= slack_core::low_window(r[3]).strip;
            s.view_resized([r[2], r[3]])
        })
}

/// The open conversation of the window in turn, with its composer.
pub(super) fn conversation(s: &State, t: &Theme) -> El {
    let pane = s.pane(Slot::Channel);
    messages::pane(s, pane, t, composer::view(s, pane, t))
}

/// The card of the window: the message area with `pane` in it, named `label`, and the thread
/// beside or over it. The main window has its sidebar there too.
pub(super) fn panes(s: &State, t: &Theme, dark: bool, pane: El, label: String) -> El {
    // The split's grips are Rune's own elements: the kit gives them their ring.
    let mut kit = Kit::neutral(dark);
    kit.c.border_focus = t.grip_ring();
    let full = s.pane_full();
    let side_label = if side_pane::profile_shown(s).is_some() {
        "Profile"
    } else {
        "Thread"
    };
    // With no room beside the thread, the thread takes the message area and the pane waits
    // hidden next to it, still mounted: its scroll position and composer text are there when the
    // thread's close button brings it back.
    // Its size changes with the sidebar and the thread's edge, which the card's width does not
    // see: the layout watch for those.
    let mut main = col()
        .key("main-slot")
        .on_layout_tx(|s: &mut State, _: [f32; 4], tx: &mut Tx| {
            if s.layout_swapped() {
                tx.instant();
            }
            if s.check_clip_away() {
                tx.instant();
            }
            // A thread that covered the list may have stopped: no view says so.
            s.recheck_top(s.pane(Slot::Channel), tx);
        })
        .w_full()
        .h_full()
        .fill(t.pane_bg);
    let label = if full {
        main = main.child(pane.hidden(true)).child(
            switcher::fade_through("thread-main", side_pane::view(s, t))
                .w_full()
                .h_full(),
        );
        side_label.to_string()
    } else {
        main = main.child(pane);
        label
    };
    // F6 cycles the landmarks in tree order: search, rail, sidebar, messages, composer, thread.
    let main = main.role("main").label(label);
    let mut split = SplitView::new(main);
    if s.in_main() {
        split = split
            .sidebar(
                &s.frame.sidebar,
                |s: &mut State| &mut s.frame.sidebar,
                // Never mounted twice: the list over the messages has it.
                edge_rule(
                    if s.list_over.is_none() {
                        sidebar::view(s, t)
                    } else {
                        el()
                    },
                    Edge::Right,
                    t,
                ),
            )
            .on_sidebar_width_change(|s: &mut State, _| s.sidebar_width_changed());
    }
    if !full {
        split = split
            .inspector(
                &s.open.thread_pane,
                |s: &mut State| &mut s.open.thread_pane,
                edge_rule(side_pane::view(s, t), Edge::Left, t),
            )
            .on_inspector_width_change(|s: &mut State, w| s.thread_width_changed(w));
    }
    let split = split
        .grip_step(theme::THREAD_KEY_STEP, theme::THREAD_KEY_STEP * 4.0)
        .grip_tab_stop(true)
        // Rune's side panes are `region` landmarks of their own (and own the grip). Naming them
        // makes them the F6 stops for the sidebar and the thread.
        .region_labels(list_over::panel_name(s.side_kind()), side_label)
        .main_min_width(s.split_main_min())
        .pane_motion(motion::Motion::pane())
        .reduced_motion(motion::Motion::reduced())
        .titlebar(false)
        .flat_main(true)
        .background(Some(t.sidebar_bg))
        .build(&kit)
        .grow(1.0)
        .min_h(0.0);
    // The sidebar and the message area are one card on the frame: a 1 px border all round, rounded
    // where it meets the frame (`docs/reference/chrome.md`). The border is drawn over the panes.
    el().key("chrome-card")
        // A resize crossing the thread's threshold swaps the layouts in the commit this report
        // causes: live resizing never animates.
        .on_layout_tx(|s: &mut State, r: [f32; 4], tx: &mut Tx| {
            s.frame.card_w = r[2];
            s.layout_swapped();
            s.check_clip_away();
            tx.instant();
        })
        .grow(1.0)
        .min_w(0.0)
        .min_h(0.0)
        .mr(theme::CHROME_FRAME)
        .mb(theme::CHROME_FRAME)
        .radius(theme::CHROME_RADIUS)
        .clip_rounded(theme::CHROME_RADIUS)
        .child(split.w_full().h_full())
        .child(
            el().key("chrome-border")
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .radius(theme::CHROME_RADIUS)
                .border(theme::CHROME_BORDER, t.divider),
        )
}

fn main_window(
    s: &State,
    t: &Theme,
    dark: bool,
    (window_w, window_h, (lights, ends)): (f32, f32, (f32, ChromeInsets)),
    size: Option<(f32, f32)>,
) -> El {
    let pane = new_message::pane(s, t)
        .or_else(|| search_results::pane(s, t))
        .or_else(|| views::pane(s, t))
        .unwrap_or_else(|| conversation(s, t));
    let label = s
        .pane_name()
        .map_or_else(|| s.view_state().pane_label.clone(), str::to_string);
    let card = panes(s, t, dark, pane, label);
    let window = shell(t)
        .child(
            row()
                .key("title-bar")
                .w_full()
                .h(TITLE_BAR_H)
                .fill(t.frame)
                .window_drag()
                // Over the panes: the open search panel reaches down into them.
                .paint_order(1)
                .children(search::title_bar_content(s, t, ends))
                // Ahead of the field: see `workspace_mark`.
                .child(search::workspace_mark(s))
                // In the title bar's place in the tree, so Tab and F6 reach search where they
                // always did.
                .child(search_menu::surface(
                    s,
                    t,
                    (window_w, window_h),
                    (lights, ends),
                )),
        )
        .child(
            row()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .fill(t.frame)
                .child(rail::view(
                    &s.tiles(),
                    s.active,
                    s.can_add_workspace(),
                    &s.self_tile(),
                    &rail::Nav::new(s),
                    |team, tile| arrange_drag::workspace_item(s, team, tile, t),
                    t,
                ))
                .child(card),
        )
        .children(mini_player::view(s, t, window_w));
    // A list filled line by line, not a chain of iterators: each link of a chain is a frame deeper
    // and larger than the last, which overflowed a 2 MB thread.
    let mut over = Vec::new();
    over.extend(bounds::area(t));
    // Under every dialog and menu: they open over it.
    over.extend(list_over::view(s, t, window_w));
    over.extend(profile::edit_dialog(s, t));
    over.extend(status_modal::view(s, t));
    over.extend(schedule_modal::view(s, t));
    over.extend(forward::view(s, t));
    over.extend(details::view(s, t, window_h));
    over.extend(group::view(s, t));
    over.extend(add_people::view(s, t));
    over.extend(size.and_then(|size| viewer::view(s, t, size)));
    over.extend(day_jump::calendar(s, t, s.pane(Slot::Channel), dark));
    over.extend(status_modal::calendar(s, t, dark, window_h));
    over.extend(search_pickers::view(s, t, dark));
    over.extend(views::files_picker(s, t));
    over.extend(reaction_tip::view(s, t));
    over.extend(emoji_picker::popover(s, t, false));
    over.extend(autocomplete::popover(s, t));
    over.extend(pins::popover(s, t, s.pane(Slot::Channel)));
    over.extend(profile::popover(s, t, window_h));
    over.extend(modal::delete_confirm(s, t));
    over.extend(super::file_delete::confirm(s, t));
    over.extend(modal::delete_section_confirm(s, t));
    over.extend(modal::delete_scheduled_confirm(s, t));
    over.extend(super::draft_intent::delete_confirm(s, t));
    over.extend(modal::sign_out_confirm(s, t));
    over.extend(bookmarks::confirm(s, t));
    over.extend(broadcast_confirm::view(s, t));
    over.extend(absent_confirm::view(s, t));
    over.extend(alt_confirm::view(s, t));
    over.extend(mark_all_confirm::view(s, t));
    over.extend(form_modal::view(s, t));
    over.extend(snippet_modal::view(s, t));
    over.extend(link_dialog::view(s, t));
    over.extend(edit_tabs::view(s, t));
    over.extend(workspace_menu::popover(s, t));
    over.extend(nav_bar::popover(s, t));
    over.extend(new_message::dropdown(s, t));
    over.extend(channel_browser::view(s, t, window_h));
    // Over the details, and over the browser's rows.
    over.extend(details::confirm(s, t));
    over.extend(bulk_manage::view(s, t, window_h));
    over.extend(cleanup::view(s, t, window_h));
    over.extend(super::section_find::view(s, t));
    over.extend(shortcuts::view(s, t, window_h));
    over.extend(prefs::modal(s, t, dark));
    over.extend(prefs::picker_view(s, t, dark));
    // Over whatever its picker was opened from; its alias picker over it.
    over.extend(emoji_add::view(s, t));
    over.extend(emoji_picker::popover(s, t, true));
    // An app's dialog goes over every other modal, and what it opens goes over it.
    over.extend(app_dialog::view(s, t));
    over.extend(menu::view(s, t));
    over.extend(controls::popover_view(s, t));
    over.extend(controls::picker_view(s, t, dark));
    over.extend(controls::confirm_view(s, t));
    // A held quit asks over everything.
    over.extend(quit_confirm::view(s, t));
    // Last: over every dialog.
    over.push(toast::over_dialog(s, t));
    root(window, over)
}

/// The column a window's title bar and panes go in, which hears its keys first.
pub(super) fn shell(t: &Theme) -> El {
    col()
        .w_full()
        .h_full()
        .fill(t.pane_bg)
        // Whatever has focus, Cmd+. closes the right pane and the global keys work. A running
        // recording takes Esc before what Esc does otherwise.
        .on_key_preview(|s: &mut State, ev: &KeyEvent, tx: &mut Tx| {
            // Only noted: the field still takes the key.
            s.note_copy_key(ev);
            s.esc_stops_recording(ev, tx)
                || s.esc_closes_profile(ev)
                || hide_right_sidebar(s, ev)
                || s.view_key(ev, tx)
                // Before the global keys: Alt+Left is Back off macOS.
                || s.move_file_key(ev, tx)
                || global_keys(s, ev, tx)
        })
}

#[derive(Clone, Copy)]
enum Edge {
    Left,
    Right,
}

/// `content` with a 1 px rule down one edge: the line between two panes of the card.
fn edge_rule(content: El, edge: Edge, t: &Theme) -> El {
    let (left, right) = match edge {
        Edge::Left => (Some(0.0), None),
        Edge::Right => (None, Some(0.0)),
    };
    el().w_full().h_full().child(content).child(
        el().key("pane-rule")
            .w(theme::CHROME_BORDER)
            .fill(t.divider)
            .pin(left, Some(0.0), right, Some(0.0)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, Runtime};

    /// The sign-in screen hears the focus too: a window reopened there starts unfocused.
    #[test]
    fn signin_screen_tracks_the_window_focus() {
        let mut state = State::new(None, None, chrono_tz::Tz::UTC);
        state.window_focus(false);
        let mut rt = Runtime::new(state, view, (800.0, 600.0), Env::new(true, 1.0));
        rt.frame(0.0);
        assert!(rt.state.shows_signin());
        rt.window_focus(true);
        rt.frame(0.1);
        assert!(rt.state.frame.focused);
    }

    /// A status change fades only once the window has been up for `Motion::MEDIUM`.
    #[test]
    fn status_changes_landing_with_the_window_do_not_fade() {
        let state = State::new(None, None, chrono_tz::Tz::UTC);
        let mut rt = Runtime::new(state, view, (800.0, 600.0), Env::new(true, 1.0));
        let fades = |rt: &mut Runtime<State>| {
            let mut out = false;
            rt.update(|_, tx| out = status_fades(tx));
            out
        };
        assert!(!fades(&mut rt), "before the first frame");
        rt.frame(0.0);
        rt.frame(0.1);
        assert!(!fades(&mut rt), "100 ms in");
        rt.frame(0.2);
        assert!(fades(&mut rt), "300 ms in");
    }
}
