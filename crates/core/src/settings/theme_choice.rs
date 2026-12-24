//! The chosen theme: one for every workspace, or one each.

use super::{Rgb, Settings, ThemeId};
use crate::theme::{CustomTheme, SharedTheme, effective_theme};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

/// A theme and the custom colours kept with it, also while a preset shows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct ThemeChoice {
    pub theme: ThemeId,
    #[serde(rename = "custom_theme")]
    pub custom: Option<CustomTheme>,
    /// The custom theme an applied one replaced.
    #[serde(rename = "previous_theme")]
    pub previous: Option<CustomTheme>,
}

impl ThemeChoice {
    /// Takes a pasted theme or one from a message; a custom theme it replaces is kept.
    pub fn apply_shared(&mut self, s: &SharedTheme) {
        let in_use = self.custom.filter(|_| self.theme == ThemeId::Custom);
        self.theme = ThemeId::Custom;
        self.replace_custom(CustomTheme::from_shared(s, in_use.as_ref()));
    }

    /// Takes `new`, keeping a different one it replaces. Edits of the theme in use set `custom`
    /// themselves, so they leave `previous` alone.
    pub(crate) fn replace_custom(&mut self, new: CustomTheme) {
        if let Some(old) = self.custom.replace(new)
            && old != new
        {
            self.previous = Some(old);
        }
    }

    /// The choice every workspace shares. A file from before the four colours has only
    /// `custom_sidebar`.
    pub(super) fn read_shared(file: &Value) -> Self {
        let theme = file.get("theme").and_then(Value::as_str);
        ThemeChoice {
            theme: theme.map(ThemeId::from_id).unwrap_or_default(),
            custom: custom(file, "custom_theme").or_else(|| {
                let old = Rgb::deserialize(file.get("custom_sidebar")?).ok()?;
                Some(CustomTheme::from_sidebar_color(old))
            }),
            previous: custom(file, "previous_theme"),
        }
    }

    /// The choices by team id, without the ones that do not read.
    pub(super) fn read_teams(file: &Value) -> BTreeMap<String, Self> {
        let teams = file.get("workspace_themes").and_then(Value::as_object);
        teams
            .into_iter()
            .flatten()
            .filter_map(|(team, entry)| {
                let choice = ThemeChoice {
                    theme: ThemeId::deserialize(entry.get("theme")?).ok()?,
                    custom: custom(entry, "custom_theme"),
                    previous: custom(entry, "previous_theme"),
                };
                Some((team.clone(), choice))
            })
            .collect()
    }
}

fn custom(from: &Value, key: &str) -> Option<CustomTheme> {
    CustomTheme::deserialize(from.get(key)?).ok()
}

impl Settings {
    /// What `team` shows. An empty team id (signed out) has the shared choice.
    pub fn theme_for(&self, team: &str) -> &ThemeChoice {
        self.workspace_themes
            .get(team)
            .filter(|_| self.theme_per_workspace)
            .unwrap_or(&self.shared_theme)
    }

    /// Changes `team`'s own choice, or the shared one while all workspaces use one theme.
    pub fn set_theme_for(&mut self, team: &str, choice: ThemeChoice) {
        if self.theme_per_workspace && !team.is_empty() {
            self.workspace_themes.insert(team.to_owned(), choice);
        } else {
            self.shared_theme = choice;
        }
    }

    /// On: each team has its own choice again, or the shared one until its first change. Off:
    /// the choice of `active_team` becomes the shared one, and the teams' own are kept.
    pub fn set_theme_per_workspace(&mut self, on: bool, active_team: &str) {
        let shown = *self.theme_for(active_team);
        let was = std::mem::replace(&mut self.theme_per_workspace, on);
        if on || !was {
            return;
        }
        let shared = &mut self.shared_theme;
        // As shown: `Custom` without colours must not pick up the shared ones.
        shared.theme = effective_theme(shown.theme, shown.custom.as_ref());
        // A different shared custom theme takes the previous slot, the team's previous stays in
        // its entry. The same one leaves the slot alone: it may hold the only copy.
        if let Some(own) = shown.custom {
            shared.replace_custom(own);
        }
        shared.previous = shared.previous.or(shown.previous);
    }
}

#[cfg(test)]
mod tests;
