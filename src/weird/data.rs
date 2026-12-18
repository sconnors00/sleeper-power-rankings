//! Turning Sleeper and nflverse data into the engine's inputs.
//!
//! * Sleeper: league (roster slots, scoring), matchups (ordered starters and
//!   their points), the player map (positions, jersey numbers, experience),
//!   draft picks (rounds).
//! * nflverse: weekly player stats (`stats_player_week_<season>.csv`) and the
//!   schedule with final scores, kickoff times, neutral sites and division
//!   games (`games.csv`).
//! * DynastyProcess's id map links Sleeper ids to the NFL (gsis) ids nflverse
//!   uses, filling the many players Sleeper has no `gsis_id` for.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::time::Duration;

use anyhow::{Context, Result};
use serde::Deserialize;

use super::engine::{
    Lineup, PlayerInfo, RawStats, Scoring, Slot, TeamGame, WeekContext, NON_STARTER_SLOTS,
};
use crate::raw::{PlayerMap, RawMatchup, RawPick};
use crate::sleeper::SleeperClient;

pub const STATS_URL: &str =
    "https://github.com/nflverse/nflverse-data/releases/download/stats_player/stats_player_week_{season}.csv";
pub const GAMES_URL: &str =
    "https://raw.githubusercontent.com/nflverse/nfldata/master/data/games.csv";
pub const IDS_URL: &str =
    "https://raw.githubusercontent.com/dynastyprocess/data/master/files/db_playerids.csv";

/// How long a cached nflverse file is trusted for the current season.
const FRESH: Duration = Duration::from_secs(3 * 60 * 60);

/// nflverse team codes that differ from Sleeper's.
pub fn sleeper_team(code: &str) -> String {
    match code {
        "LA" => "LAR".to_string(),
        other => other.to_string(),
    }
}

fn url(template: &str, season: &str) -> String {
    let base = std::env::var("NFLVERSE_BASE").ok();
    let url = template.replace("{season}", season);
    match base {
        // Tests point every file at one local directory.
        Some(base) => format!("{base}/{}", url.rsplit('/').next().unwrap_or_default()),
        None => url,
    }
}

/// Everything about one season the engine reads, beyond the lineups.
#[derive(Debug, Default)]
pub struct SeasonData {
    pub players: PlayerMap,
    pub scoring: Scoring,
    pub roster_positions: Vec<String>,
    /// Sleeper id -> draft round.
    pub draft_rounds: HashMap<String, i64>,
    pub last_round: i64,
    /// Sleeper id -> gsis id.
    pub gsis: HashMap<String, String>,
    /// (week, gsis id) -> (stats, NFL team that week).
    pub stats: HashMap<(i64, String), (RawStats, String)>,
    /// Week -> team -> game.
    pub games: BTreeMap<i64, HashMap<String, TeamGame>>,
    pub nfl_teams: BTreeSet<String>,
    /// Week -> every game's kickoff, in order.
    pub kickoffs: BTreeMap<i64, Vec<Kickoff>>,
    /// Player details fixed when the week's rule was drawn (jersey numbers,
    /// rookie status, draft rounds), by week; used in place of today's.
    pub snapshots: BTreeMap<i64, BTreeMap<String, PlayerInfo>>,
}

#[derive(Debug, Clone, serde::Serialize, Deserialize, PartialEq)]
pub struct Kickoff {
    pub away: String,
    pub home: String,
    /// Unix seconds (UTC).
    pub utc: i64,
}

/// The parsed schedule.
#[derive(Debug, Default)]
pub struct Schedule {
    pub games: BTreeMap<i64, HashMap<String, TeamGame>>,
    pub teams: BTreeSet<String>,
    pub kickoffs: BTreeMap<i64, Vec<Kickoff>>,
}

impl SeasonData {
    pub fn byes(&self, week: i64) -> usize {
        let playing = self.games.get(&week).map_or(0, HashMap::len);
        self.nfl_teams.len().saturating_sub(playing)
    }

    pub fn byes_by_week(&self) -> BTreeMap<i64, usize> {
        self.games.keys().map(|w| (*w, self.byes(*w))).collect()
    }

    /// First and last game day of a week (days since the epoch, Eastern).
    pub fn game_days(&self, week: i64) -> Option<(i64, i64)> {
        let days: Vec<i64> = self
            .kickoffs
            .get(&week)?
            .iter()
            .map(|k| (k.utc + super::clock::et_offset(k.utc) * 3600).div_euclid(86_400))
            .collect();
        Some((*days.iter().min()?, *days.iter().max()?))
    }

    /// Every game of the week has a final score.
    pub fn week_final(&self, week: i64) -> bool {
        self.games
            .get(&week)
            .is_some_and(|g| !g.is_empty() && g.values().all(|t| t.points_for.is_some()))
    }

    /// nflverse has published stats for the week.
    pub fn has_stats(&self, week: i64) -> bool {
        self.stats.keys().any(|(w, _)| *w == week)
    }

    /// Player details as they are now, for everyone in `ids`.
    pub fn snapshot(&self, ids: impl IntoIterator<Item = String>) -> BTreeMap<String, PlayerInfo> {
        ids.into_iter()
            .map(|pid| {
                let info = self.player_info(&pid, None);
                (pid, info)
            })
            .collect()
    }

    /// One player's details; `row_team` (his team in that week's stats) wins
    /// over Sleeper's current team.
    fn player_info(&self, pid: &str, row_team: Option<&String>) -> PlayerInfo {
        let raw = self.players.get(pid);
        let position = raw.and_then(|p| p.position.clone()).unwrap_or_default();
        let nfl_team = if position == "DEF" {
            Some(pid.to_string())
        } else {
            row_team
                .cloned()
                .or_else(|| raw.and_then(|p| p.team.clone()))
        };
        let last_name = raw.and_then(|p| p.last_name.clone()).unwrap_or_else(|| {
            if position == "DEF" {
                pid.to_string()
            } else {
                String::new()
            }
        });
        let name = raw
            .and_then(|p| p.full_name.clone())
            .or_else(|| {
                raw.map(|p| {
                    format!(
                        "{} {}",
                        p.first_name.clone().unwrap_or_default(),
                        p.last_name.clone().unwrap_or_default()
                    )
                    .trim()
                    .to_string()
                })
            })
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| pid.to_string());
        PlayerInfo {
            name,
            last_name,
            position,
            nfl_team,
            number: raw.and_then(|p| p.number),
            years_exp: raw.and_then(|p| p.years_exp),
            draft_round: self.draft_rounds.get(pid).copied(),
        }
    }

    /// The engine's lineups for a week of Sleeper matchups.
    pub fn lineups(&self, raw: &[RawMatchup]) -> Vec<Lineup> {
        let slots: Vec<&String> = self
            .roster_positions
            .iter()
            .filter(|p| !NON_STARTER_SLOTS.contains(&p.as_str()))
            .collect();
        raw.iter()
            .map(|m| Lineup {
                roster_id: m.roster_id,
                matchup_id: m.matchup_id,
                slots: slots
                    .iter()
                    .enumerate()
                    .map(|(i, slot)| {
                        let pid = m
                            .starters
                            .get(i)
                            .filter(|p| !p.is_empty() && *p != "0")
                            .cloned();
                        let base = match &pid {
                            None => 0.0,
                            Some(p) => m
                                .starters_points
                                .get(i)
                                .copied()
                                .flatten()
                                .or_else(|| m.players_points.get(p).copied().flatten())
                                .unwrap_or(0.0),
                        };
                        Slot {
                            slot: (*slot).clone(),
                            player_id: pid,
                            base,
                        }
                    })
                    .collect(),
            })
            .collect()
    }

    /// The week's context, with player details for everyone in `lineups`:
    /// the draw-time snapshot when there is one (the NFL team still comes
    /// from that week's stats, so a mid-week trade is followed).
    pub fn context(&self, week: i64, lineups: &[Lineup]) -> WeekContext {
        let mut players = HashMap::new();
        let mut stats = HashMap::new();
        let snapshot = self.snapshots.get(&week);
        for pid in lineups
            .iter()
            .flat_map(|l| &l.slots)
            .filter_map(|s| s.player_id.as_ref())
        {
            let row = self
                .gsis
                .get(pid)
                .and_then(|g| self.stats.get(&(week, g.clone())));
            if let Some((s, _)) = row {
                stats.insert(pid.clone(), s.clone());
            }
            let row_team = row.map(|(_, team)| team);
            let mut info = match snapshot.and_then(|s| s.get(pid)) {
                Some(snap) => snap.clone(),
                None => self.player_info(pid, row_team),
            };
            if info.position != "DEF" {
                if let Some(team) = row_team {
                    info.nfl_team = Some(team.clone());
                }
            }
            players.insert(pid.clone(), info);
        }
        WeekContext {
            week,
            players,
            stats,
            games: self.games.get(&week).cloned().unwrap_or_default(),
            scoring: self.scoring.clone(),
            last_round: self.last_round,
        }
    }
}

/// Load the nflverse files and Sleeper metadata for a season. `current`
/// seasons trust cached nflverse files for a few hours; past ones forever.
pub fn load_season(
    client: &SleeperClient,
    season: &str,
    current: bool,
    players: PlayerMap,
    scoring: Scoring,
    roster_positions: Vec<String>,
    picks: &[RawPick],
) -> Result<SeasonData> {
    let max_age = current.then_some(FRESH);
    let stats_csv = client
        .get_text(
            &url(STATS_URL, season),
            &format!("nflverse/stats_player_week_{season}.csv"),
            max_age,
        )
        .context("nflverse weekly stats")?;
    let games_csv = client
        .get_text(&url(GAMES_URL, season), "nflverse/games.csv", Some(FRESH))
        .context("nflverse schedule")?;
    let ids_csv = client
        .get_text(
            &url(IDS_URL, season),
            "nflverse/db_playerids.csv",
            Some(Duration::from_secs(7 * 24 * 3600)),
        )
        .context("player id map")?;

    let mut gsis = parse_id_map(&ids_csv)?;
    for (pid, p) in &players {
        if let Some(g) = p
            .gsis_id
            .as_ref()
            .map(|g| g.trim())
            .filter(|g| !g.is_empty())
        {
            gsis.insert(pid.clone(), g.to_string());
        }
    }
    let schedule = parse_games(&games_csv, season)?;
    let draft_rounds: HashMap<String, i64> = picks
        .iter()
        .map(|p| (p.player_id.clone(), p.round))
        .collect();
    let last_round = picks.iter().map(|p| p.round).max().unwrap_or(1);
    Ok(SeasonData {
        players,
        scoring,
        roster_positions,
        draft_rounds,
        last_round,
        gsis,
        stats: parse_stats(&stats_csv)?,
        games: schedule.games,
        nfl_teams: schedule.teams,
        kickoffs: schedule.kickoffs,
        snapshots: BTreeMap::new(),
    })
}

#[derive(Deserialize)]
struct IdRow {
    sleeper_id: Option<String>,
    gsis_id: Option<String>,
}

pub fn parse_id_map(text: &str) -> Result<HashMap<String, String>> {
    let mut out = HashMap::new();
    for row in csv::Reader::from_reader(text.as_bytes()).deserialize::<IdRow>() {
        let row = row?;
        let ok = |v: &Option<String>| {
            v.as_ref()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty() && s != "NA")
        };
        if let (Some(s), Some(g)) = (ok(&row.sleeper_id), ok(&row.gsis_id)) {
            out.insert(s, g);
        }
    }
    Ok(out)
}

fn num(row: &csv::StringRecord, idx: Option<usize>) -> f64 {
    idx.and_then(|i| row.get(i))
        .and_then(|v| v.trim().parse::<f64>().ok())
        .unwrap_or(0.0)
}

/// nflverse weekly stats: regular season only, keyed by (week, gsis id).
pub fn parse_stats(text: &str) -> Result<HashMap<(i64, String), (RawStats, String)>> {
    let mut reader = csv::Reader::from_reader(text.as_bytes());
    let headers = reader.headers()?.clone();
    let col = |name: &str| headers.iter().position(|h| h == name);
    let (pid, week, kind, team) = (
        col("player_id"),
        col("week"),
        col("season_type"),
        col("team"),
    );
    let c = |name: &str| col(name);
    let cols = [
        c("completions"),
        c("passing_yards"),
        c("passing_tds"),
        c("passing_interceptions"),
        c("passing_first_downs"),
        c("passing_2pt_conversions"),
        c("carries"),
        c("rushing_yards"),
        c("rushing_tds"),
        c("rushing_first_downs"),
        c("rushing_2pt_conversions"),
        c("receptions"),
        c("receiving_yards"),
        c("receiving_tds"),
        c("receiving_first_downs"),
        c("receiving_2pt_conversions"),
        c("rushing_fumbles_lost"),
        c("receiving_fumbles_lost"),
        c("sack_fumbles_lost"),
        c("special_teams_tds"),
        c("fumble_recovery_tds"),
    ];
    let mut out = HashMap::new();
    for row in reader.records() {
        let row = row?;
        if kind.and_then(|i| row.get(i)).is_some_and(|k| k != "REG") {
            continue;
        }
        let (Some(id), Some(wk)) = (
            pid.and_then(|i| row.get(i)).filter(|s| !s.is_empty()),
            week.and_then(|i| row.get(i))
                .and_then(|s| s.parse::<i64>().ok()),
        ) else {
            continue;
        };
        let v: Vec<f64> = cols.iter().map(|i| num(&row, *i)).collect();
        let s = RawStats {
            completions: v[0],
            pass_yds: v[1],
            pass_td: v[2],
            pass_int: v[3],
            pass_fd: v[4],
            pass_2pt: v[5],
            carries: v[6],
            rush_yds: v[7],
            rush_td: v[8],
            rush_fd: v[9],
            rush_2pt: v[10],
            receptions: v[11],
            rec_yds: v[12],
            rec_td: v[13],
            rec_fd: v[14],
            rec_2pt: v[15],
            fumbles_lost: v[16] + v[17] + v[18],
            st_td: v[19],
            fum_rec_td: v[20],
        };
        let team = sleeper_team(team.and_then(|i| row.get(i)).unwrap_or_default());
        out.insert((wk, id.to_string()), (s, team));
    }
    Ok(out)
}

/// Is this a standalone (prime-time) game? Anything not on a Sunday (Thursday,
/// Friday, Saturday, Monday), any Christmas game, and Sunday games kicking off
/// at 7 PM ET or later.
pub fn is_standalone(weekday: &str, gameday: &str, gametime: &str) -> bool {
    weekday != "Sunday" || gameday.ends_with("-12-25") || gametime >= "19:00"
}

pub fn parse_games(text: &str, season: &str) -> Result<Schedule> {
    let mut reader = csv::Reader::from_reader(text.as_bytes());
    let headers = reader.headers()?.clone();
    let col = |name: &str| headers.iter().position(|h| h == name);
    let idx = [
        "season",
        "game_type",
        "week",
        "gameday",
        "weekday",
        "gametime",
        "away_team",
        "away_score",
        "home_team",
        "home_score",
        "div_game",
    ]
    .map(col);
    let get = |row: &csv::StringRecord, i: usize| -> String {
        idx[i]
            .and_then(|c| row.get(c))
            .unwrap_or_default()
            .trim()
            .to_string()
    };
    let mut out = Schedule::default();
    for row in reader.records() {
        let row = row?;
        if get(&row, 0) != season || get(&row, 1) != "REG" {
            continue;
        }
        let Ok(week) = get(&row, 2).parse::<i64>() else {
            continue;
        };
        let (away, home) = (sleeper_team(&get(&row, 6)), sleeper_team(&get(&row, 8)));
        let (away_pts, home_pts) = (
            get(&row, 7).parse::<i64>().ok(),
            get(&row, 9).parse::<i64>().ok(),
        );
        let standalone = is_standalone(&get(&row, 4), &get(&row, 3), &get(&row, 5));
        let division = get(&row, 10) == "1";
        if let (Some(day), Some((h, m))) = (
            super::clock::parse_date(&get(&row, 3)),
            super::clock::parse_time(&get(&row, 5)),
        ) {
            out.kickoffs.entry(week).or_default().push(Kickoff {
                away: away.clone(),
                home: home.clone(),
                utc: super::clock::et_to_utc(day, h, m),
            });
        }
        let week_games = out.games.entry(week).or_default();
        week_games.insert(
            home.clone(),
            TeamGame {
                opponent: away.clone(),
                home: true,
                points_for: home_pts,
                points_against: away_pts,
                standalone,
                division,
            },
        );
        week_games.insert(
            away.clone(),
            TeamGame {
                opponent: home.clone(),
                home: false,
                points_for: away_pts,
                points_against: home_pts,
                standalone,
                division,
            },
        );
        out.teams.insert(home);
        out.teams.insert(away);
    }
    for list in out.kickoffs.values_mut() {
        list.sort_by_key(|k| k.utc);
    }
    Ok(out)
}
