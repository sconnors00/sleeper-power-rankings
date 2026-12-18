//! The weekly rule draw: seeded, reproducible, without replacement, and logged.
//!
//! Each week has its own random stream (the season seed mixed with the week
//! number), and the pool is whatever earlier weeks haven't used. So a week's
//! draw depends only on the seed and on the rules already drawn, which is
//! what the locked history records: drawing week 9 again, from the same
//! history, always gives the same rule.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::engine::{Parity, RuleDraw};
use super::rules::{info, RuleId, RULES};
use crate::pyrand::PyRandom;

pub const SPOTLIGHT_POSITIONS: [&str; 6] = ["QB", "RB", "WR", "TE", "K", "DEF"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Format {
    HeadToHead,
    /// Every team against every other; ranked, no matchups.
    FreeForAll,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChaosRule {
    /// Drawn from the rules that work without an opponent, preferring ones
    /// not yet played this season.
    FreshDraw,
    Fixed(RuleId),
}

#[derive(Debug, Clone)]
pub struct DrawConfig {
    pub seed: u64,
    /// First playoff week (playoff weeks exclude rules that aren't playoff-safe).
    pub playoff_week_start: i64,
    /// Last week of the normal schedule (regular season plus playoffs).
    pub last_week: i64,
    /// The Chaos Bowl week, played as a free-for-all, if any.
    pub chaos_week: Option<i64>,
    pub chaos_rule: ChaosRule,
    /// Rules held back from the normal draw.
    pub reserved: Vec<RuleId>,
    /// Jersey Roulette is redrawn on weeks with at least this many NFL teams on bye.
    pub jersey_bye_limit: usize,
    pub price_target: f64,
}

impl DrawConfig {
    pub fn new(seed: u64, playoff_week_start: i64) -> Self {
        DrawConfig {
            seed,
            playoff_week_start,
            last_week: playoff_week_start + 2,
            chaos_week: Some(playoff_week_start + 3),
            chaos_rule: ChaosRule::FreshDraw,
            reserved: Vec::new(),
            jersey_bye_limit: 6,
            price_target: 100.0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DrawLogEntry {
    pub week: i64,
    /// "rule", "redraw", "spotlight" or "parity".
    pub step: String,
    pub candidates: Vec<String>,
    /// The random number in [0, 1) that picked it.
    pub roll: f64,
    pub picked: String,
    pub note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WeekDraw {
    pub week: i64,
    pub draw: RuleDraw,
    pub format: Format,
    pub log: Vec<DrawLogEntry>,
}

/// The random stream for one week: the seed mixed with the week (splitmix64),
/// so weeks don't depend on how many numbers earlier weeks consumed.
fn week_rng(seed: u64, week: i64) -> PyRandom {
    let mut z = seed ^ (week as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    PyRandom::new(z ^ (z >> 31))
}

fn pick<T: Clone>(rng: &mut PyRandom, items: &[T]) -> (T, f64) {
    let roll = rng.random();
    let idx = ((roll * items.len() as f64) as usize).min(items.len() - 1);
    (items[idx].clone(), roll)
}

fn slug(id: RuleId) -> String {
    serde_json::to_value(id)
        .ok()
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_default()
}

/// Draw one week's rule. `earlier` is every draw before it (locked history);
/// `byes` is the number of NFL teams on bye that week.
pub fn draw_week(cfg: &DrawConfig, earlier: &[WeekDraw], week: i64, byes: usize) -> WeekDraw {
    let mut rng = week_rng(cfg.seed, week);
    let mut log = Vec::new();
    let is_chaos = cfg.chaos_week == Some(week);
    let format = if is_chaos {
        Format::FreeForAll
    } else {
        Format::HeadToHead
    };

    let rule = if let (true, ChaosRule::Fixed(id)) = (is_chaos, &cfg.chaos_rule) {
        log.push(DrawLogEntry {
            week,
            step: "rule".into(),
            candidates: vec![slug(*id)],
            roll: 0.0,
            picked: slug(*id),
            note: "fixed Chaos Bowl rule".into(),
        });
        *id
    } else {
        let used: Vec<RuleId> = earlier.iter().map(|d| d.draw.rule).collect();
        let playoff = week >= cfg.playoff_week_start && !is_chaos;
        let mut candidates: Vec<RuleId> = if is_chaos {
            // A free-for-all has no opponent, so head-to-head rules are out.
            // Rules nobody has played yet this season come first.
            let eligible: Vec<RuleId> = RULES
                .iter()
                .filter(|r| !r.needs_opponent)
                .map(|r| r.id)
                .collect();
            let unused: Vec<RuleId> = eligible
                .iter()
                .copied()
                .filter(|id| !used.contains(id))
                .collect();
            if unused.is_empty() {
                eligible
            } else {
                unused
            }
        } else {
            RULES
                .iter()
                .map(|r| r.id)
                .filter(|id| !used.contains(id))
                .filter(|id| !cfg.reserved.contains(id))
                .filter(|id| !playoff || info(*id).playoff_safe)
                .collect()
        };
        let mut note = if is_chaos {
            "Chaos Bowl: free-for-all rules not yet played this season".to_string()
        } else if playoff {
            "playoff week: playoff-safe rules only".to_string()
        } else {
            String::new()
        };
        loop {
            if candidates.is_empty() {
                // Only if a config reserves or excludes everything.
                break RuleId::Highlander;
            }
            let (id, roll) = pick(&mut rng, &candidates);
            let names = candidates.iter().map(|c| slug(*c)).collect();
            if id == RuleId::JerseyRoulette && byes >= cfg.jersey_bye_limit {
                log.push(DrawLogEntry {
                    week,
                    step: "rule".into(),
                    candidates: names,
                    roll,
                    picked: slug(id),
                    note: format!("{byes} NFL teams on bye: redraw"),
                });
                candidates.retain(|c| *c != id);
                note = "redraw after Jersey Roulette".into();
                continue;
            }
            log.push(DrawLogEntry {
                week,
                step: if note.starts_with("redraw") {
                    "redraw"
                } else {
                    "rule"
                }
                .into(),
                candidates: names,
                roll,
                picked: slug(id),
                note: std::mem::take(&mut note),
            });
            break id;
        }
    };

    let mut draw = RuleDraw::new(rule);
    draw.target = cfg.price_target;
    match rule {
        RuleId::Spotlight => {
            let positions: Vec<String> =
                SPOTLIGHT_POSITIONS.iter().map(|s| s.to_string()).collect();
            let (pos, roll) = pick(&mut rng, &positions);
            log.push(DrawLogEntry {
                week,
                step: "spotlight".into(),
                candidates: positions,
                roll,
                picked: pos.clone(),
                note: String::new(),
            });
            draw.spotlight = Some(pos);
        }
        RuleId::JerseyRoulette => {
            let options = vec!["odd".to_string(), "even".to_string()];
            let (which, roll) = pick(&mut rng, &options);
            log.push(DrawLogEntry {
                week,
                step: "parity".into(),
                candidates: options,
                roll,
                picked: which.clone(),
                note: String::new(),
            });
            draw.parity = Some(if which == "odd" {
                Parity::Odd
            } else {
                Parity::Even
            });
        }
        _ => {}
    }
    WeekDraw {
        week,
        draw,
        format,
        log,
    }
}

/// Every week's draw from week 1, as if drawn one Tuesday at a time.
pub fn draw_season(cfg: &DrawConfig, byes: &BTreeMap<i64, usize>) -> Vec<WeekDraw> {
    let last = cfg.chaos_week.unwrap_or(cfg.last_week).max(cfg.last_week);
    let mut draws: Vec<WeekDraw> = Vec::new();
    for week in 1..=last {
        if week > cfg.last_week && cfg.chaos_week != Some(week) {
            continue;
        }
        let d = draw_week(cfg, &draws, week, byes.get(&week).copied().unwrap_or(0));
        draws.push(d);
    }
    draws
}
