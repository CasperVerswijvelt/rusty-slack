//! The window: `view`, the main layout and the status fades.

use super::*;

/// Whether a status change fades. One that lands within `Motion::MEDIUM` of the window's start
/// (its logical clock, which is 0 until the first frame) comes in with the window instead.
pub(super) fn status_fades(tx: &Tx) -> bool {
    tx.clock() >= motion::Motion::MEDIUM.as_secs_f64()
}

/// A hidden or covered window holds animated emoji and images on their frame; shown, they play.
pub fn on_visibility(_: &mut State, visible: bool, tx: &mut Tx) {
    tx.set_animated_images_paused(!visible);
}

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    // Follows the macOS appearance; Rune re-runs the view when it changes.
    let dark = cx.system_dark();
    let contrast = cx.system_increased_contrast() || s.force_contrast;
    cx.zoom(f32::from(s.settings.zoom_percent) / 100.0);
    motion::Motion::sync(cx);
    let t = Theme::themed(
        dark,
        contrast,
        &slack_core::palette(s.settings.theme, s.settings.custom_sidebar),
    );
    if contrast {
        // A wider ring, a step away from the control, in the link colour.
        cx.focus_ring(3.0, 2.0, t.link);
    }
    cx.help_look(tooltip::look(dark, &t));
    if s.shows_signin() {
        return signin::screen(s, &t);
    }
    // Read only while the viewer is open: a resize rebuilds the view only then.
    let size = s.viewer.is_some().then(|| cx.window_size());
    main_window(s, &t, dark, cx.window_height(), size)
}

fn main_window(s: &State, t: &Theme, dark: bool, window_h: f32, size: Option<(f32, f32)>) -> El {
    let kit = Kit::neutral(dark);
    let full = s.thread_full();
    let (pane, label) = if let Some(p) = new_message::pane(s, t) {
        (p, "New message".to_string())
    } else if let Some(p) = search::pane(s, t) {
        (p, "Search results".to_string())
    } else if let Some((p, title)) = views::pane(s, t) {
        (p, title.to_string())
    } else {
        let label = s.view_state().pane_label.clone();
        (messages::pane(s, t, composer::view(s, t)), label)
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
        })
        .w_full()
        .h_full()
        .fill(t.pane_bg);
    let label = if full {
        main = main.child(pane.hidden(true)).child(
            switcher::fade_through("thread-main", thread::view(s, t))
                .w_full()
                .h_full(),
        );
        "Thread".to_string()
    } else {
        main = main.child(pane);
        label
    };
    // F6 cycles the landmarks in tree order: search, rail, sidebar, messages, composer, thread.
    let main = main.role("main").label(label);
    let mut split = SplitView::new(main).sidebar(
        &s.sidebar,
        |s: &mut State| &mut s.sidebar,
        edge_rule(sidebar::view(s, t), Edge::Right, t),
    );
    if !full {
        split = split
            .inspector(
                &s.thread_pane,
                |s: &mut State| &mut s.thread_pane,
                edge_rule(thread::view(s, t), Edge::Left, t),
            )
            .on_inspector_width_change(|s: &mut State, w| s.thread_width_changed(w));
    }
    let split = split
        .grip_step(theme::THREAD_KEY_STEP, theme::THREAD_KEY_STEP * 4.0)
        .grip_tab_stop(true)
        // Rune's side panes are `region` landmarks of their own (and own the grip). Naming them
        // makes them the F6 stops for the sidebar and the thread.
        .region_labels("Channels and direct messages", "Thread")
        .main_min_width(theme::MAIN_MIN_W)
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
    let card = el()
        .key("chrome-card")
        // A resize crossing the thread's threshold swaps the layouts in the commit this report
        // causes: live resizing never animates.
        .on_layout_tx(|s: &mut State, r: [f32; 4], tx: &mut Tx| {
            s.card_w = r[2];
            s.layout_swapped();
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
        );

    let window = col()
        .w_full()
        .h_full()
        .fill(t.pane_bg)
        // Whatever has focus, Cmd+. closes the thread pane and the global keys work.
        .on_any_press(|s: &mut State, _, _, _| s.user_input())
        .on_key_preview(|s: &mut State, ev: &KeyEvent, tx: &mut Tx| {
            s.user_input();
            hide_right_sidebar(s, ev) || s.view_key(ev, tx) || global_keys(s, ev, tx)
        })
        .child(
            row()
                .key("title-bar")
                .w_full()
                .h(TITLE_BAR_H)
                .fill(t.frame)
                .window_drag()
                .children(search::title_bar_content(s, t)),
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
                    (s.view_kind(), s.side_kind()),
                    (s.view_state().activity_unread, s.more_menu_open()),
                    t,
                ))
                .child(card),
        );
    root(
        window,
        status_modal::view(s, t)
            .into_iter()
            .chain(schedule_modal::view(s, t))
            .chain(forward::view(s, t))
            .chain(details::view(s, t, window_h))
            .chain(add_people::view(s, t))
            .chain(size.and_then(|size| viewer::view(s, t, size)))
            .chain(menu::view(s, t))
            .chain(emoji_picker::popover(s, t))
            .chain(autocomplete::popover(s, t))
            .chain(profile::popover(s, t))
            .chain(pins::popover(s, t))
            .chain(modal::delete_confirm(s, t))
            .chain(modal::delete_section_confirm(s, t))
            .chain(modal::delete_scheduled_confirm(s, t))
            .chain(modal::sign_out_confirm(s, t))
            .chain(form_modal::view(s, t))
            .chain(details::confirm(s, t))
            .chain(link_dialog::view(s, t))
            .chain(workspace_menu::popover(s, t))
            .chain(nav_bar::popover(s, t))
            .chain(search::dropdown(s, t))
            .chain(new_message::dropdown(s, t))
            .chain(quick_switcher::modal(s, t))
            .chain(channel_browser::view(s, t, window_h))
            .chain(prefs::modal(s, t, dark)),
    )
    .on_window_focus(|s: &mut State, focused, _| s.window_focus(focused))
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
