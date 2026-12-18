//! Wiring for the CLI and the site build: load a league's Weird Rules inputs
//! from Sleeper and nflverse, run the Tuesday tick, and find the state file.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::de::DeserializeOwned;
use serde::Deserialize;
use serde_json::Value;

use super::data::{load_season, SeasonData};
use super::draw::DrawConfig;
use super::engine::Scoring;
use super::state::{self, seed_from_secret, SeasonState};
use super::tick::{tick, TickInput, TickReport};
use crate::config::UsageError;
use crate::raw::{League, PlayerMap, RawMatchup, RawPick, RawRoster, State};
use crate::sleeper::{week_has_scores, SleeperClient};

/// `[weird]` in config.toml.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct WeirdConfig {
    pub enabled: bool,
    /// Defaults to the site's league.
    pub league_id: Option<String>,
    /// Development only: the real league's seed is the WEIRD_SEED secret.
    pub seed: Option<String>,
    pub state_dir: Option<String>,
    pub price_target: Option<f64>,
}

impl WeirdConfig {
    pub fn state_dir(&self) -> PathBuf {
        PathBuf::from(
            self.state_dir
                .clone()
                .unwrap_or_else(|| "weird-state".into()),
        )
    }
}

fn parse<T: DeserializeOwned>(v: Value) -> Result<T> {
    serde_json::from_value(v).map_err(Into::into)
}

/// One league's inputs.
pub struct LeagueInputs {
    pub league: League,
    pub season: String,
    pub data: SeasonData,
    pub rosters: Vec<RawRoster>,
}

impl LeagueInputs {
    pub fn rostered(&self) -> Vec<String> {
        let mut ids: Vec<String> = self
            .rosters
            .iter()
            .flat_map(|r| r.players.clone())
            .collect();
        ids.sort();
        ids.dedup();
        ids
    }

    pub fn draw_config(&self, seed: u64, cfg: &WeirdConfig) -> DrawConfig {
        let mut d = DrawConfig::new(seed, self.league.settings.playoff_week_start);
        if let Some(t) = cfg.price_target {
            d.price_target = t;
        }
        d
    }
}

pub fn load_league(client: &SleeperClient, league_id: &str) -> Result<LeagueInputs> {
    let nfl: State = parse(client.get_state()?)?;
    let league: League = parse(client.get_league(league_id)?)?;
    let season = league.season.clone();
    let players: PlayerMap = parse(client.get_players()?)?;
    let rosters: Vec<RawRoster> = parse(client.get_rosters(league_id, &season)?)?;
    let picks: Vec<RawPick> = match league.draft_id.as_deref().filter(|d| !d.is_empty()) {
        Some(id) => client
            .get_draft_picks(id, true)
            .ok()
            .and_then(|v| parse(v).ok())
            .unwrap_or_default(),
        None => Vec::new(),
    };
    let data = load_season(
        client,
        &season,
        season == nfl.season,
        players,
        Scoring(league.scoring_settings.clone()),
        league.roster_positions.clone(),
        &picks,
    )?;
    Ok(LeagueInputs {
        league,
        season,
        data,
        rosters,
    })
}

/// The draw seed: WEIRD_SEED, else `[weird] seed` (development only).
pub fn seed(cfg: &WeirdConfig) -> Result<(u64, String)> {
    let secret = std::env::var("WEIRD_SEED")
        .ok()
        .filter(|s| !s.is_empty())
        .or_else(|| cfg.seed.clone().filter(|s| !s.is_empty()))
        .ok_or_else(|| {
            UsageError(
                "No Weird Rules seed: set WEIRD_SEED (or [weird] seed in config.toml for testing)."
                    .into(),
            )
        })?;
    Ok(seed_from_secret(&secret))
}

pub fn state_file(cfg: &WeirdConfig, season: &str, league_id: &str) -> PathBuf {
    state::state_path(&cfg.state_dir(), season, league_id)
}

/// Load (or start) the state, tick it at `now`, and save it if it changed.
pub fn run_tick(
    client: &SleeperClient,
    league_id: &str,
    cfg: &WeirdConfig,
    state_dir: &Path,
    now: i64,
) -> Result<TickReport> {
    let mut inputs = load_league(client, league_id)?;
    let (seed, commit) = seed(cfg)?;
    let path = state::state_path(state_dir, &inputs.season, league_id);
    let mut st =
        state::load(&path)?.unwrap_or_else(|| SeasonState::new(league_id, &inputs.season, &commit));
    if st.seed_sha256 != commit {
        return Err(UsageError(format!(
            "The seed doesn't match the one {} was started with (sha256 {}).",
            path.display(),
            st.seed_sha256
        ))
        .into());
    }
    let draw_cfg = inputs.draw_config(seed, cfg);
    let rostered = inputs.rostered();
    let season = inputs.season.clone();
    let current = {
        let nfl: State = parse(client.get_state()?)?;
        nfl.season == season
    };
    let fetch = |week: i64| -> Result<Option<Vec<RawMatchup>>> {
        let v = client
            .get_matchups(league_id, &season, week, !current)
            .with_context(|| format!("week {week} matchups"))?;
        if week_has_scores(&v) {
            Ok(Some(parse(v)?))
        } else {
            Ok(None)
        }
    };
    let report = tick(
        &mut st,
        TickInput {
            data: &mut inputs.data,
            cfg: &draw_cfg,
            rostered,
            matchups: &fetch,
        },
        now,
    )?;
    if !report.changed.is_empty() || !path.exists() {
        state::save(&path, &st)?;
    }
    Ok(report)
}

/// The Weird Rules tab's inputs, or `None` when the tab is off or nothing has
/// been drawn yet. `site_league` is the site's own league id (the default).
pub fn load_site(
    client: &SleeperClient,
    cfg: &WeirdConfig,
    site_league: &str,
    state_dir: &Path,
) -> Result<Option<crate::build::WeirdSite>> {
    if !cfg.enabled {
        return Ok(None);
    }
    let league_id = cfg
        .league_id
        .clone()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| site_league.to_string());
    let league: League = parse(client.get_league(&league_id)?)?;
    let path = state::state_path(state_dir, &league.season, &league_id);
    let Some(st) = state::load(&path)? else {
        return Ok(None);
    };
    if st.draws.is_empty() {
        return Ok(None);
    }
    let inputs = load_league(client, &league_id)?;
    let users: Vec<crate::raw::RawUser> = parse(client.get_users(&league_id, &inputs.season)?)?;
    let teams = crate::compute::build_teams(&inputs.rosters, &users);
    Ok(Some(crate::build::WeirdSite {
        state: st,
        league_id,
        league_name: inputs.league.name.clone(),
        teams,
        rosters: inputs.rosters.clone(),
        roster_positions: inputs.league.roster_positions.clone(),
        playoff_week_start: inputs.league.settings.playoff_week_start,
        playoff_teams: inputs.league.settings.playoff_teams,
        scoring: inputs.data.scoring.clone(),
        last_round: inputs.data.last_round,
        games: inputs.data.games.clone(),
        kickoffs: inputs.data.kickoffs.clone(),
    }))
}
