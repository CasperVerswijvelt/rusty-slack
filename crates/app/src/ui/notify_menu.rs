//! The channel bell menu (slack-ui.md "Notifications per channel"): "Notify you about…" with the
//! three levels (core's `BellChoice`, the checked one from `ChannelBell::choice`), and "More
//! options" with the temporary mutes and "Edit default preferences". The rows and the commands
//! they send come from `slack_core`; there is no Advanced settings modal (D13).

use super::{
    Pane, State,
    menu::{Anchor, Item, Menu},
    prefs,
};
use rune::Tx;
use rune_kit::Placement;
use slack_core::{BellChoice, ChannelBell, Command};

/// The bell menu is 300 wide.
const WIDTH: f32 = 300.0;
/// Key of the header's bell button.
pub(super) const HEADER_BELL: &str = "header-bell";
/// Key of the details modal's bell button.
pub(super) const DETAILS_BELL: &str = "details-bell";

fn choice_key(c: BellChoice) -> &'static str {
    match c {
        BellChoice::AllNewPosts => "bell-all",
        BellChoice::JustMentions => "bell-mentions",
        BellChoice::MuteAndHide => "bell-mute",
    }
}

/// The bell's rows for `channel`: the levels, and the temporary mutes with "Edit default
/// preferences". The header's menu puts the second list behind "More options"; the sidebar row's
/// "Notifications" submenu shows both flat.
pub(super) fn bell_items(channel: &str, bell: &ChannelBell) -> (Vec<Item>, Vec<Item>) {
    let mut levels = vec![Item::header("Notify you about…")];
    for c in BellChoice::ALL {
        let (ch, b) = (channel.to_string(), bell.clone());
        levels.push(
            Item::new(choice_key(c), c.label())
                .checked(bell.choice() == c)
                .on(move |s: &mut State, _: &mut Tx| {
                    for cmd in c.commands(&b, &ch) {
                        s.command(cmd);
                    }
                }),
        );
        if c == BellChoice::MuteAndHide
            && let Some(label) = &bell.temp_muted_until_label
        {
            levels.push(Item::new("bell-temp-until", label.clone()));
        }
    }
    let mut more = vec![Item::header("Temporarily mute…")];
    for (i, o) in bell.temp_options.iter().enumerate() {
        let (channel, mute) = (channel.to_string(), o.kind);
        more.push(Item::new(format!("bell-temp-{i}"), o.label.clone()).on(
            move |s: &mut State, _: &mut Tx| {
                s.command(Command::TempMute {
                    channel: channel.clone(),
                    mute,
                })
            },
        ));
    }
    more.push(Item::separator());
    more.push(
        Item::new("bell-edit-prefs", "Edit default preferences")
            .on(|s: &mut State, _: &mut Tx| s.open_prefs_at(prefs::NOTIFICATIONS)),
    );
    (levels, more)
}

impl State {
    /// Opens the bell menu of the open conversation under the header's bell.
    pub(super) fn open_header_bell(&mut self, pane: Pane, by_key: bool) {
        let v = self.conv(pane);
        let (Some(channel), Some(bell)) = (v.selected.clone(), v.bell.clone()) else {
            return;
        };
        let anchor = self.bell_anchor(pane);
        self.open_bell_menu(channel, bell, anchor, Placement::BottomEnd);
        if by_key {
            self.menu = self.menu.take().map(Menu::keyed);
        }
    }

    /// Opens the bell menu of `channel` under the element keyed `anchor`.
    pub(super) fn open_bell_menu(
        &mut self,
        channel: String,
        bell: ChannelBell,
        anchor: &str,
        placement: Placement,
    ) {
        let (mut items, more) = bell_items(&channel, &bell);
        items.push(Item::separator());
        items.push(Item::new("bell-more", "More options").submenu(more));
        let anchor = Anchor::Element {
            key: anchor.to_string(),
            placement,
            gap: super::theme::MENU_GAP,
        };
        let menu = Menu::new("bell-menu", anchor, items).named("Notifications");
        self.open_menu(menu.width(WIDTH));
    }
}
