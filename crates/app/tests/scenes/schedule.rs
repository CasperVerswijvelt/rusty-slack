//! The phase 7 T14a scenes: the send button's schedule menu and the custom time modal.

use super::type_text;
use rune::Runtime;
use rusty_slack::ui::State;

/// The send menu open over a composer with text.
pub fn menu(rt: &mut Runtime<State>) {
    type_text(rt, "Thanks, I will send the build log tomorrow.");
    rt.click("composer-send-options");
    rt.frame(1.0 / 60.0);
}

/// The custom time modal with its time menu closed.
pub fn custom(rt: &mut Runtime<State>) {
    menu(rt);
    rt.click("schedule-custom");
    rt.frame(1.0 / 60.0);
}
