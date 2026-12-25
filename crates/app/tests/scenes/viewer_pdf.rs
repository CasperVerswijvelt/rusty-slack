//! A PDF in the large view (macOS draws it): page 2 of the demo's handbook, and one that
//! cannot show.

use super::viewer_text::cards;
use crate::support::{click, press, wait};
use rune::{ImageCache, Key, Mods, Runtime};
use rusty_slack::ui::{self, State};
use std::sync::Arc;

const PDF: &str = "FDEMOPDF1";

fn drawn(s: &State, page: u32) -> bool {
    let view = s.view_state().pdf_view.as_ref();
    let landed = view.is_some_and(|p| p.picture.as_ref().is_some_and(|i| i.page == page));
    landed && s.images_settled()
}

pub fn page(rt: &mut Runtime<State>) {
    slack_core::set_child_program(env!("CARGO_BIN_EXE_rusty-slack").into());
    rt.state.set_image_cache(ImageCache::new(Arc::new(|| {})));
    rt.on_key = Some(ui::on_key);
    cards(rt);
    click(rt, &format!("file-open-{PDF}"));
    wait(rt, "page 1", |s| drawn(s, 0));
    press(rt, Key::Right, Mods::NONE);
    wait(rt, "page 2", |s| drawn(s, 1));
}

pub fn error(rt: &mut Runtime<State>) {
    page(rt);
    rt.state.edit_view(|v| {
        if let Some(pdf) = &mut v.pdf_view {
            pdf.picture = None;
            pdf.pages = 0;
            pdf.error = Some("Can't show this PDF".into());
        }
    });
}
