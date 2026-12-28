//! [`super::Command::Back`] and [`super::Command::Forward`] (D15).

use super::history::{refresh_channel, show_cached};
use super::link_open;
use super::serve::{Ctx, uncover_unpublished};
use super::views;
use crate::model::Model;
use crate::nav::{NavTarget, Place};
use crate::search_state;
use crate::source::SlackSource;
use crate::views::ViewKind;
use std::sync::Arc;

/// Opens the previous (`forward` false) or next entry without recording it. Entries that are
/// gone or already show are skipped.
pub(super) fn step<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, forward: bool) {
    let place = {
        let mut m = ctx.model.lock().unwrap();
        let known = m.known_conversations();
        // The model answers while its history steps.
        let mut history = std::mem::take(&mut m.history);
        let place = history.step(forward, |p| m.reaches(&known, p));
        m.history = history;
        place
    };
    let looked_up = matches!(&place, Some(Place { target: NavTarget::Conversation(id), .. })
        if !ctx.has_conversation(id));
    if !looked_up {
        // With nowhere to step, a lookup still running is dropped.
        ctx.model.lock().unwrap().history.settle(place.is_some());
    }
    match place {
        Some(place) => restore(ctx, place),
        None => ctx.publish(),
    }
}

/// The conversation on screen goes (closed or left) while a step still looks its preview up:
/// history is back on that conversation, and the late answer opens nothing.
pub(super) fn abandon(m: &mut Model) {
    if m.history.stepping() {
        m.history.settle(false);
        m.linking = None;
    }
}

/// Opens `id` with its cached rows selected before the next command, so a repeated Back
/// compares with what this one shows.
pub(super) fn open<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, id: String) {
    // A closed search needs no publish of its own: showing the rows publishes.
    uncover_unpublished(ctx, &id);
    if show_cached(ctx, &id) {
        ctx.spawn_pending(refresh_channel(ctx.clone(), id));
    }
}

/// Shows the history entry `place` without recording it.
fn restore<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, place: Place) {
    let side = place.side;
    let list = place.is_list();
    match place.target {
        NavTarget::Conversation(id) if ctx.has_conversation(&id) => {
            views::restore_side(ctx, side);
            open(ctx, id)
        }
        NavTarget::View(ViewKind::Home) => {
            ctx.model.lock().unwrap().deselect();
            views::show(ctx, ViewKind::Home)
        }
        NavTarget::View(kind) if list => {
            // A conversation that is gone leaves the one selected now.
            match place.beside {
                Some(id) if ctx.has_conversation(&id) => {
                    if ctx.model.lock().unwrap().open.selected.as_ref() != Some(&id) {
                        open(ctx, id);
                    }
                }
                Some(_) => {}
                None => ctx.model.lock().unwrap().deselect(),
            }
            views::show(ctx, kind)
        }
        NavTarget::View(kind) => {
            // A pane view comes back over the side list it covered.
            views::restore_side(ctx, side);
            views::show(ctx, kind)
        }
        NavTarget::Search => {
            views::restore_side(ctx, side);
            views::close(&mut ctx.model.lock().unwrap());
            search_state::reopen(ctx)
        }
        // Not at hand: a preview, looked up again. It adds no entry, as this one is current.
        NavTarget::Conversation(id) => {
            views::restore_side(ctx, side);
            ctx.publish();
            link_open::open(ctx, id, None, None)
        }
    }
}
