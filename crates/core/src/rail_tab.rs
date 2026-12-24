//! The rail's views. Their order, and how the Ctrl keys step through them, come from
//! `Settings.rail_order` (`nav_prefs`). More is a menu, not a view.

use crate::{ActivityFilter, LaterTab, ViewKind};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RailTab {
    Home,
    Dms,
    Activity,
    Later,
    Files,
}

impl RailTab {
    /// In the order of a new install.
    pub(crate) const ALL: [RailTab; 5] = [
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

    /// Its name in settings and element keys, as serde writes it.
    pub fn id(self) -> &'static str {
        match self {
            Self::Home => "home",
            Self::Dms => "dms",
            Self::Activity => "activity",
            Self::Later => "later",
            Self::Files => "files",
        }
    }

    /// The name under its icon.
    pub fn label(self) -> &'static str {
        match self {
            Self::Home => "Home",
            Self::Dms => "DMs",
            Self::Activity => "Activity",
            Self::Later => "Later",
            Self::Files => "Files",
        }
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
