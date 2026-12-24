//! The rail's views in the order it shows them, as the Ctrl keys step through them. More is a
//! menu, not a view.

use crate::{ActivityFilter, LaterTab, ViewKind};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RailTab {
    Home,
    Dms,
    Activity,
    Later,
    Files,
}

impl RailTab {
    const ALL: [RailTab; 5] = [
        RailTab::Home,
        RailTab::Dms,
        RailTab::Activity,
        RailTab::Later,
        RailTab::Files,
    ];

    /// The tab the window is on, from the pane view and the side list shown. A pane view that
    /// is not a tab (Unreads, Threads) counts as Home.
    pub fn of(pane: Option<ViewKind>, side: Option<ViewKind>) -> Self {
        match pane.or(side) {
            Some(ViewKind::Dms) => Self::Dms,
            Some(ViewKind::Activity(_)) => Self::Activity,
            Some(ViewKind::Later(_)) => Self::Later,
            Some(ViewKind::Files) => Self::Files,
            _ => Self::Home,
        }
    }

    /// The next tab, or the previous one, wrapping.
    pub fn step(self, forward: bool) -> Self {
        let n = Self::ALL.len();
        let at = Self::ALL.iter().position(|t| *t == self).unwrap_or(0);
        Self::ALL[(at + if forward { 1 } else { n - 1 }) % n]
    }

    /// The view that shows the tab.
    pub fn view(self) -> ViewKind {
        match self {
            Self::Home => ViewKind::Home,
            Self::Dms => ViewKind::Dms,
            Self::Activity => ViewKind::Activity(ActivityFilter::All),
            Self::Later => ViewKind::Later(LaterTab::InProgress),
            Self::Files => ViewKind::Files,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_keys_step_through_the_tabs_and_wrap() {
        let mut tab = RailTab::Home;
        for next in [
            RailTab::Dms,
            RailTab::Activity,
            RailTab::Later,
            RailTab::Files,
            RailTab::Home,
        ] {
            tab = tab.step(true);
            assert_eq!(tab, next);
        }
        assert_eq!(RailTab::Home.step(false), RailTab::Files);
        assert_eq!(RailTab::Dms.step(false), RailTab::Home);
    }

    #[test]
    fn a_view_without_a_tab_counts_as_home() {
        let of = RailTab::of;
        assert_eq!(of(None, None), RailTab::Home);
        assert_eq!(of(Some(ViewKind::Unreads), None), RailTab::Home);
        assert_eq!(
            of(Some(ViewKind::Threads), Some(ViewKind::Dms)),
            RailTab::Home
        );
        assert_eq!(of(None, Some(ViewKind::Dms)), RailTab::Dms);
        assert_eq!(
            of(Some(ViewKind::Files), Some(ViewKind::Dms)),
            RailTab::Files
        );
        for tab in RailTab::ALL {
            let v = tab.view();
            let (pane, side) = if v.is_side_list() {
                (None, Some(v))
            } else {
                (Some(v).filter(|v| *v != ViewKind::Home), None)
            };
            assert_eq!(of(pane, side), tab, "{v:?}");
        }
    }
}
