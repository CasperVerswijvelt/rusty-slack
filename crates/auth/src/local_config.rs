use secrecy::SecretString;
use serde::Deserialize;
use std::collections::BTreeMap;

/// One signed-in team from Slack's `localConfig_v2` local storage entry.
#[derive(Debug, Clone)]
pub struct TeamToken {
    pub id: String,
    pub name: String,
    pub url: String,
    pub token: SecretString,
}

#[derive(Deserialize)]
struct LocalConfig {
    #[serde(default)]
    teams: BTreeMap<String, LocalTeam>,
}

#[derive(Deserialize)]
struct LocalTeam {
    id: Option<String>,
    name: Option<String>,
    url: Option<String>,
    token: Option<String>,
}

/// Teams with a token, in team id order. Invalid JSON gives no teams.
pub fn parse_local_config(json: &str) -> Vec<TeamToken> {
    let Ok(Some(config)) = serde_json::from_str::<Option<LocalConfig>>(json) else {
        return Vec::new();
    };
    config
        .teams
        .into_iter()
        .filter_map(|(key, team)| {
            let token = team.token.filter(|t| !t.is_empty())?;
            Some(TeamToken {
                id: team.id.unwrap_or(key),
                name: team.name.unwrap_or_default(),
                url: team.url?,
                token: SecretString::from(token),
            })
        })
        .collect()
}
