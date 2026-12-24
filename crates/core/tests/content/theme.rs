//! A theme written in a message.

use super::rows::{msg, row};
use slack_core::{Rgb, parse_theme};
use slack_store::{BlockRecord, BlockTextRecord};

const THEME: &str = "#111111,#222222,#333333,#444444";

#[test]
fn row_carries_a_theme() {
    let theme = |text: &str| row(&msg(text), None).theme;
    let want = parse_theme(THEME).ok();
    assert_eq!(theme(&format!("try mine: {THEME}")), want);
    assert_eq!(theme(&format!("*{THEME}*")), want, "styled text");
    assert_eq!(theme("no theme, only #111111"), None);
    assert_eq!(theme(&format!("`{THEME}`")), None, "inline code");
    assert_eq!(theme(&format!("```{THEME}```")), None, "code block");

    let mut m = msg("notification text");
    m.blocks = vec![BlockRecord::Section {
        text: Some(BlockTextRecord {
            text: "#AAAAAA,#222222,#333333,#444444".into(),
            mrkdwn: true,
            emoji: true,
        }),
        fields: Vec::new(),
        accessory_image: None,
        accessory: None,
    }];
    let found = row(&m, None).theme.expect("from the block");
    assert_eq!(found.colors[0], Rgb(0xaa, 0xaa, 0xaa));
}
