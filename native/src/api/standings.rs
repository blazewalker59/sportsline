//! A League's Standings over `/api/v1` (src/lib/api/entitySchemas.ts): `GET /standings/{league}`.

use serde::Deserialize;

use super::{Client, Colors, Error, League, TeamRef};

#[derive(Clone, Debug, Deserialize)]
pub struct Standings {
    pub season: Option<String>,
    pub teams: Vec<Standing>,
    pub views: Vec<View>,
}

/// A place in a conference or division.
#[derive(Clone, Debug, Deserialize)]
pub struct Place {
    pub name: String,
    pub rank: u32,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Standing {
    /// What the tables' rows name it by.
    pub key: String,
    /// Sportsline's id, when it has one.
    pub team_id: Option<String>,
    pub name: String,
    pub short_name: String,
    pub abbreviation: String,
    pub logo_url: Option<String>,
    pub colors: Option<Colors>,
    pub record: String,
    pub conference_record: Option<String>,
    pub points: Option<i64>,
    pub streak: Option<String>,
    /// A playoff place is certain (`in`), or gone (`out`).
    pub clinched: Option<String>,
    pub conference: Option<Place>,
    pub division: Option<Place>,
    pub overall_rank: Option<u32>,
    pub ap_rank: Option<u32>,
}

impl Standing {
    pub fn team(&self) -> TeamRef {
        TeamRef {
            id: self.team_id.clone().unwrap_or_default(),
            abbreviation: self.abbreviation.clone(),
            logo_url: self.logo_url.clone(),
            colors: self.colors.clone(),
            rank: None,
            conference: None,
            name: Some(self.name.clone()),
        }
    }
}

/// One way to look at them.
#[derive(Clone, Debug, Deserialize)]
pub struct View {
    /// `conference`, `division`, `overall` or `ranking`.
    pub id: String,
    pub label: String,
    pub tables: Vec<Table>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Table {
    pub name: String,
    pub rows: Vec<Row>,
    /// After which row the playoffs cut off, if the season ended today.
    pub cuts: Vec<Cut>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Row {
    pub key: String,
    pub rank: u32,
    pub games_back: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Cut {
    pub after: usize,
    pub label: String,
}

impl Standings {
    pub fn by_key(&self, key: &str) -> Option<&Standing> {
        self.teams.iter().find(|t| t.key == key)
    }

    pub fn of(&self, team_id: &str) -> Option<&Standing> {
        self.teams.iter().find(|t| t.team_id.as_deref() == Some(team_id))
    }
}

impl Client {
    pub fn standings(&self, league: League) -> Result<Standings, Error> {
        self.get(&format!("/api/v1/standings/{}", league.slug()), &[])
    }
}
