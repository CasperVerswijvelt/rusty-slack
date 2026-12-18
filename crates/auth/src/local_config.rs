use secrecy::SecretString;
use serde::Deserialize;
use std::collections::BTreeMap;
use url::Url;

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

/// The team url becomes the API base, so it must be https on Slack.
pub(crate) fn is_slack_team_url(url: &Url) -> bool {
    url.scheme() == "https"
        && url
            .host_str()
            .is_some_and(|h| h == "slack.com" || h.ends_with(".slack.com"))
}

/// Teams with a token and an https Slack url, in team id order. Invalid JSON
/// gives no teams.
pub fn parse_local_config(json: &str) -> Vec<TeamToken> {
    let Ok(Some(config)) = serde_json::from_str::<Option<LocalConfig>>(json) else {
        return Vec::new();
    };
    config
        .teams
        .into_iter()
        .filter_map(|(key, team)| {
            let token = team.token.filter(|t| !t.is_empty())?;
            let url = team
                .url
                .filter(|u| Url::parse(u).is_ok_and(|u| is_slack_team_url(&u)))?;
            Some(TeamToken {
                id: team.id.unwrap_or(key),
                name: team.name.unwrap_or_default(),
                url,
                token: SecretString::from(token),
            })
        })
        .collect()
}
