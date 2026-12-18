//! The season's locked record: every draw (with its log and the player
//! details fixed at the draw) and every locked week's results. Written by
//! `ffpr weird tick`, committed to the `weird-data` branch by CI, and never
//! recomputed: a locked week keeps its numbers whatever Sleeper or nflverse
//! say later.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::draw::{Format, WeekDraw};
use super::engine::{FfaRow, MatchupResult, PlayerInfo, RuleDraw, TeamResult};

pub const STATE_VERSION: u32 = 1;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SeasonState {
    pub version: u32,
    pub league_id: String,
    pub season: String,
    /// SHA-256 of the secret seed, published so the draw can be checked
    /// once the seed is revealed.
    pub seed_sha256: String,
    pub draws: Vec<DrawnWeek>,
    pub locked: Vec<LockedWeek>,
    /// Draws and locks, oldest first.
    pub events: Vec<Event>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DrawnWeek {
    #[serde(flatten)]
    pub draw: WeekDraw,
    pub drawn_at: String,
    /// Every rostered player's details at the draw.
    pub players: BTreeMap<String, PlayerInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LockedWeek {
    pub week: i64,
    pub locked_at: String,
    pub rule: RuleDraw,
    pub format: Format,
    /// Counts toward the rule-week standings (regular season only).
    pub regular_season: bool,
    pub matchups: Vec<MatchupResult>,
    /// Teams with no opponent that week (and every team in a free-for-all).
    pub unpaired: Vec<TeamResult>,
    /// The free-for-all ranking (Chaos Bowl only).
    pub ffa: Vec<FfaRow>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Event {
    pub at: String,
    pub message: String,
}

impl SeasonState {
    pub fn new(league_id: &str, season: &str, seed_sha256: &str) -> Self {
        SeasonState {
            version: STATE_VERSION,
            league_id: league_id.to_string(),
            season: season.to_string(),
            seed_sha256: seed_sha256.to_string(),
            ..Default::default()
        }
    }

    pub fn draw_for(&self, week: i64) -> Option<&DrawnWeek> {
        self.draws.iter().find(|d| d.draw.week == week)
    }

    pub fn locked_week(&self, week: i64) -> Option<&LockedWeek> {
        self.locked.iter().find(|l| l.week == week)
    }

    pub fn draws_only(&self) -> Vec<WeekDraw> {
        self.draws.iter().map(|d| d.draw.clone()).collect()
    }
}

/// `<dir>/<season>-<league id>.json`.
pub fn state_path(dir: &Path, season: &str, league_id: &str) -> PathBuf {
    dir.join(format!("{season}-{league_id}.json"))
}

pub fn load(path: &Path) -> Result<Option<SeasonState>> {
    if !path.exists() {
        return Ok(None);
    }
    let text =
        fs::read_to_string(path).with_context(|| format!("cannot read {}", path.display()))?;
    let state: SeasonState =
        serde_json::from_str(&text).with_context(|| format!("invalid {}", path.display()))?;
    if state.version != STATE_VERSION {
        bail!(
            "{} is version {}, expected {STATE_VERSION}",
            path.display(),
            state.version
        );
    }
    Ok(Some(state))
}

pub fn save(path: &Path, state: &SeasonState) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut text = serde_json::to_string_pretty(state)?;
    text.push('\n');
    fs::write(path, text).with_context(|| format!("cannot write {}", path.display()))
}

/// The draw seed and its public commitment, from the secret seed text.
pub fn seed_from_secret(secret: &str) -> (u64, String) {
    let commit = hex(&Sha256::digest(secret.as_bytes()));
    let digest = Sha256::digest(format!("ffpr-weird:{secret}").as_bytes());
    let mut bytes = [0u8; 8];
    bytes.copy_from_slice(&digest[..8]);
    (u64::from_be_bytes(bytes), commit)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
