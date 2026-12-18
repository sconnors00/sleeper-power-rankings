//! `ffpr weird backtest`: score every rule against a finished stretch of real
//! lineups and report anything that looks broken or lopsided, plus checks on
//! the data itself (id mapping, nflverse vs Sleeper scoring, byes) and on the
//! draw (constraints over many seeds).

use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;

use anyhow::{Context, Result};
use serde::de::DeserializeOwned;
use serde_json::Value;

use super::data::{load_season, SeasonData};
use super::draw::{draw_season, DrawConfig, Format, SPOTLIGHT_POSITIONS};
use super::engine::{
    normal_points_from_stats, round2, score_week, DecidedBy, Lineup, Parity, RuleDraw, Scoring,
    WeekContext,
};
use super::rules::{info, RuleId, RULES};
use crate::raw::{League, PlayerMap, RawMatchup, RawPick};
use crate::sleeper::{week_has_scores, SleeperClient};

fn parse<T: DeserializeOwned>(v: Value) -> Result<T> {
    serde_json::from_value(v).map_err(Into::into)
}

/// One finished week: lineups and their context.
pub struct BacktestWeek {
    pub week: i64,
    pub lineups: Vec<Lineup>,
    pub ctx: WeekContext,
}

pub struct Loaded {
    pub league_name: String,
    pub season: String,
    pub data: SeasonData,
    pub weeks: Vec<BacktestWeek>,
    pub playoff_week_start: i64,
}

/// Load a league's regular-season weeks (through `through`, if given) that
/// have scores.
pub fn load(client: &SleeperClient, league_id: &str, through: Option<i64>) -> Result<Loaded> {
    let state: crate::raw::State = parse(client.get_state()?)?;
    let league: League = parse(client.get_league(league_id)?)?;
    let season = league.season.clone();
    let current = season == state.season;
    let players: PlayerMap = parse(client.get_players()?)?;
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
        current,
        players,
        Scoring(league.scoring_settings.clone()),
        league.roster_positions.clone(),
        &picks,
    )?;
    let last = league.settings.playoff_week_start - 1;
    let last = through.map_or(last, |t| t.min(last));
    let mut weeks = Vec::new();
    for week in 1..=last {
        let value = client
            .get_matchups(league_id, &season, week, !current)
            .with_context(|| format!("week {week} matchups"))?;
        if !week_has_scores(&value) {
            continue;
        }
        let raw: Vec<RawMatchup> = parse(value)?;
        let lineups = data.lineups(&raw);
        let ctx = data.context(week, &lineups);
        weeks.push(BacktestWeek { week, lineups, ctx });
    }
    Ok(Loaded {
        league_name: league.name,
        season,
        data,
        weeks,
        playoff_week_start: league.settings.playoff_week_start,
    })
}

/// Every rule, with every second-draw variant.
pub fn variants() -> Vec<(String, RuleDraw)> {
    let mut out = Vec::new();
    for r in RULES.iter() {
        match r.id {
            RuleId::Spotlight => {
                for pos in SPOTLIGHT_POSITIONS {
                    let mut d = RuleDraw::new(r.id);
                    d.spotlight = Some(pos.to_string());
                    out.push((format!("{} ({pos})", r.name), d));
                }
            }
            RuleId::JerseyRoulette => {
                for (label, p) in [("odd", Parity::Odd), ("even", Parity::Even)] {
                    let mut d = RuleDraw::new(r.id);
                    d.parity = Some(p);
                    out.push((format!("{} ({label})", r.name), d));
                }
            }
            RuleId::PriceIsRight => {
                for target in [100.0, 130.0, 145.0, 160.0] {
                    let mut d = RuleDraw::new(r.id);
                    d.target = target;
                    out.push((format!("{} (target {target})", r.name), d));
                }
            }
            _ => out.push((r.name.to_string(), RuleDraw::new(r.id))),
        }
    }
    out
}

#[derive(Default)]
struct Tally {
    games: usize,
    flips: usize,
    by_normal: usize,
    by_slot_total: usize,
    ties: usize,
    export_bad: usize,
    scores: Vec<f64>,
    margins: Vec<f64>,
    /// roster -> (rule wins, normal wins, games)
    teams: BTreeMap<i64, (f64, f64, f64)>,
}

fn mean(v: &[f64]) -> f64 {
    if v.is_empty() {
        0.0
    } else {
        v.iter().sum::<f64>() / v.len() as f64
    }
}

fn median(v: &[f64]) -> f64 {
    let mut s = v.to_vec();
    s.sort_by(f64::total_cmp);
    if s.is_empty() {
        0.0
    } else {
        s[s.len() / 2]
    }
}

fn stdev(v: &[f64]) -> f64 {
    let m = mean(v);
    (v.iter().map(|x| (x - m).powi(2)).sum::<f64>() / v.len().max(1) as f64).sqrt()
}

fn pearson(xs: &[f64], ys: &[f64]) -> Option<f64> {
    let (mx, my) = (mean(xs), mean(ys));
    let cov: f64 = xs.iter().zip(ys).map(|(x, y)| (x - mx) * (y - my)).sum();
    let vx: f64 = xs.iter().map(|x| (x - mx).powi(2)).sum();
    let vy: f64 = ys.iter().map(|y| (y - my).powi(2)).sum();
    (vx > 0.0 && vy > 0.0).then(|| cov / (vx * vy).sqrt())
}

fn tally(draw: &RuleDraw, weeks: &[BacktestWeek]) -> Tally {
    let mut t = Tally::default();
    for wk in weeks {
        let (matchups, _) = score_week(draw, &wk.lineups, &wk.ctx);
        for m in &matchups {
            t.games += 1;
            let [a, b] = &m.teams;
            let normal_winner = match round2(a.normal).total_cmp(&round2(b.normal)) {
                std::cmp::Ordering::Greater => Some(a.roster_id),
                std::cmp::Ordering::Less => Some(b.roster_id),
                std::cmp::Ordering::Equal => None,
            };
            if normal_winner.is_some() && m.winner != normal_winner {
                t.flips += 1;
            }
            match m.decided_by {
                DecidedBy::NormalScoring => t.by_normal += 1,
                DecidedBy::SlotTotal => t.by_slot_total += 1,
                DecidedBy::Tie => t.ties += 1,
                DecidedBy::Rule => {}
            }
            let sleeper_winner = match m.export[0].total_cmp(&m.export[1]) {
                std::cmp::Ordering::Greater => Some(a.roster_id),
                std::cmp::Ordering::Less => Some(b.roster_id),
                std::cmp::Ordering::Equal => None,
            };
            if sleeper_winner != m.winner {
                t.export_bad += 1;
            }
            t.margins.push((a.score - b.score).abs());
            for team in [a, b] {
                t.scores.push(team.score);
                let e = t.teams.entry(team.roster_id).or_default();
                e.2 += 1.0;
                match m.winner {
                    Some(w) if w == team.roster_id => e.0 += 1.0,
                    None => e.0 += 0.5,
                    _ => {}
                }
                match normal_winner {
                    Some(w) if w == team.roster_id => e.1 += 1.0,
                    None => e.1 += 0.5,
                    _ => {}
                }
            }
        }
    }
    t
}

fn pct(n: usize, d: usize) -> f64 {
    if d == 0 {
        0.0
    } else {
        100.0 * n as f64 / d as f64
    }
}

/// The whole report, as Markdown.
pub fn report(loaded: &[Loaded], draw_seeds: u64) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "# Weird Rules backtest\n");
    for l in loaded {
        let weeks: Vec<i64> = l.weeks.iter().map(|w| w.week).collect();
        let _ = writeln!(
            out,
            "- {} {}: weeks {} ({} weeks, {} matchups)",
            l.league_name,
            l.season,
            match (weeks.first(), weeks.last()) {
                (Some(a), Some(b)) => format!("{a}-{b}"),
                _ => "none".into(),
            },
            weeks.len(),
            l.weeks.iter().map(|w| w.lineups.len() / 2).sum::<usize>()
        );
    }
    let _ = writeln!(
        out,
        "\nEvery rule is scored on every week (not just the week it would be drawn), so each row is a whole season's worth of evidence.\n"
    );
    let _ = writeln!(out, "## Rules\n");
    let _ = writeln!(
        out,
        "Flip = winner differs from normal scoring. Tiebreak = the rule tied and normal scoring decided it (Slot Battles: equal slots). Flags compare each rule with the normal-scoring baseline over the same games. r = correlation, across teams, between rule win% and normal win% (1 = the rule changes nothing about who is good, below 0 = it rewards the bad teams).\n"
    );
    let _ = writeln!(
        out,
        "| Rule | Games | Flip | Tiebreak | Ties | Avg score | Min | Max | Zero scores | Median margin | Best / worst record | r | Export ok | Flags |"
    );
    let _ = writeln!(
        out,
        "|---|---|---|---|---|---|---|---|---|---|---|---|---|---|"
    );
    let all_weeks: Vec<&BacktestWeek> = loaded.iter().flat_map(|l| &l.weeks).collect();
    let mut baseline: Option<()> = None;
    for (label, draw) in variants() {
        // Teams are per season: key them by (season index, roster).
        let mut total = Tally::default();
        let mut records: Vec<(f64, f64, f64)> = Vec::new();
        for l in loaded {
            let t = tally(&draw, &l.weeks);
            total.games += t.games;
            total.flips += t.flips;
            total.by_normal += t.by_normal;
            total.by_slot_total += t.by_slot_total;
            total.ties += t.ties;
            total.export_bad += t.export_bad;
            total.scores.extend(t.scores);
            total.margins.extend(t.margins);
            records.extend(t.teams.values().copied());
        }
        let t = total;
        let zero = t.scores.iter().filter(|s| **s == 0.0).count();
        let min = t.scores.iter().copied().fold(f64::INFINITY, f64::min);
        let max = t.scores.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        let rule_pct: Vec<f64> = records.iter().map(|r| r.0 / r.2.max(1.0)).collect();
        let normal_pct: Vec<f64> = records.iter().map(|r| r.1 / r.2.max(1.0)).collect();
        let best = records
            .iter()
            .max_by(|a, b| (a.0 / a.2).total_cmp(&(b.0 / b.2)));
        let worst = records
            .iter()
            .min_by(|a, b| (a.0 / a.2).total_cmp(&(b.0 / b.2)));
        let rec = |r: Option<&(f64, f64, f64)>| {
            r.map_or("-".into(), |r| format!("{}-{}", r.0, r.2 - r.0))
        };
        let r = pearson(&rule_pct, &normal_pct);
        let tiebreak = t.by_normal + t.by_slot_total;
        let mut flags = Vec::new();
        if t.export_bad > 0 {
            flags.push(format!(
                "BROKEN: export disagrees in {} games",
                t.export_bad
            ));
        }
        if pct(tiebreak + t.ties, t.games) > 15.0 {
            flags.push("often can't separate teams".to_string());
        }
        if pct(t.flips, t.games) < 8.0 {
            flags.push("barely changes results".to_string());
        }
        if pct(zero, t.scores.len()) > 10.0 {
            flags.push(format!(
                "{:.0}% of teams score 0",
                pct(zero, t.scores.len())
            ));
        }
        if let Some(r) = r {
            if r > 0.9 {
                flags.push("same teams win as normal".to_string());
            }
        }
        // Spread of team win% under the rule vs under normal scoring (over
        // the same games): well above 1 means a few teams run away with it.
        let spread = stdev(&rule_pct) / stdev(&normal_pct).max(1e-9);
        if spread > 1.25 {
            flags.push(format!("more lopsided than normal (spread x{spread:.2})"));
        }
        if !t.scores.is_empty() && max > 0.0 && median(&t.margins) / max.abs() < 0.01 {
            flags.push("margins tiny".to_string());
        }
        if baseline.is_none() {
            let nbest = records
                .iter()
                .max_by(|a, b| (a.1 / a.2).total_cmp(&(b.1 / b.2)));
            let nworst = records
                .iter()
                .min_by(|a, b| (a.1 / a.2).total_cmp(&(b.1 / b.2)));
            let nrec = |r: Option<&(f64, f64, f64)>| {
                r.map_or("-".into(), |r| format!("{}-{}", r.1, r.2 - r.1))
            };
            let normal_scores: Vec<f64> = all_weeks
                .iter()
                .flat_map(|w| w.lineups.iter().map(|l| l.normal_total()))
                .collect();
            let _ = writeln!(
                out,
                "| *Normal scoring (baseline)* | {} | - | - | - | {:.1} | {:.1} | {:.1} | - | - | {} / {} | 1.00 | - | |",
                t.games,
                mean(&normal_scores),
                normal_scores.iter().copied().fold(f64::INFINITY, f64::min),
                normal_scores.iter().copied().fold(f64::NEG_INFINITY, f64::max),
                nrec(nbest),
                nrec(nworst),
            );
            baseline = Some(());
        }
        let _ = writeln!(
            out,
            "| {label} | {} | {:.0}% | {:.0}% | {} | {:.1} | {:.1} | {:.1} | {:.0}% | {:.1} | {} / {} | {} | {} | {} |",
            t.games,
            pct(t.flips, t.games),
            pct(tiebreak, t.games),
            t.ties,
            mean(&t.scores),
            min,
            max,
            pct(zero, t.scores.len()),
            median(&t.margins),
            rec(best),
            rec(worst),
            r.map_or("-".into(), |r| format!("{r:.2}")),
            if t.export_bad == 0 { "yes".to_string() } else { format!("NO ({})", t.export_bad) },
            flags.join("; ")
        );
    }

    out.push_str(&data_checks(loaded, &all_weeks));
    out.push_str(&draw_checks(loaded, draw_seeds));
    out
}

fn data_checks(loaded: &[Loaded], weeks: &[&BacktestWeek]) -> String {
    let mut out = String::from("\n## Data checks\n\n");
    let mut starters = 0;
    let mut no_player = Vec::new();
    let mut unmapped: BTreeMap<String, usize> = BTreeMap::new();
    let mut no_stats_but_points: Vec<String> = Vec::new();
    let mut mismatches: Vec<(f64, String)> = Vec::new();
    let mut no_team = 0;
    for (wk, data) in loaded
        .iter()
        .flat_map(|l| l.weeks.iter().map(move |w| (w, &l.data)))
    {
        for slot in wk.lineups.iter().flat_map(|l| &l.slots) {
            let Some(pid) = &slot.player_id else { continue };
            starters += 1;
            let Some(p) = wk.ctx.players.get(pid) else {
                no_player.push(pid.clone());
                continue;
            };
            if p.nfl_team.is_none() {
                no_team += 1;
            }
            if p.is_kdef() {
                continue;
            }
            if !data.gsis.contains_key(pid) {
                *unmapped.entry(p.name.clone()).or_default() += 1;
                continue;
            }
            match wk.ctx.stats.get(pid) {
                None if slot.base != 0.0 => {
                    no_stats_but_points.push(format!("{} wk{} ({:.2})", p.name, wk.week, slot.base))
                }
                None => {}
                Some(s) => {
                    let ours = normal_points_from_stats(s, p, &wk.ctx.scoring);
                    let diff = ours - slot.base;
                    if diff.abs() > 0.5 {
                        mismatches.push((
                            diff,
                            format!(
                                "{} wk{}: Sleeper {:.2}, nflverse {:.2}",
                                p.name, wk.week, slot.base, ours
                            ),
                        ));
                    }
                }
            }
        }
    }
    let _ = writeln!(
        out,
        "- Starters checked: {starters} across {} weeks",
        weeks.len()
    );
    let _ = writeln!(out, "- Not in Sleeper's player map: {}", no_player.len());
    let _ = writeln!(out, "- No NFL team: {no_team}");
    let _ = writeln!(
        out,
        "- Offensive starters with no nflverse id: {} {}",
        unmapped.values().sum::<usize>(),
        if unmapped.is_empty() {
            String::new()
        } else {
            format!(
                "({})",
                unmapped.keys().cloned().collect::<Vec<_>>().join(", ")
            )
        }
    );
    let _ = writeln!(
        out,
        "- Scored in Sleeper but no nflverse row: {} {}",
        no_stats_but_points.len(),
        no_stats_but_points
            .iter()
            .take(10)
            .cloned()
            .collect::<Vec<_>>()
            .join(", ")
    );
    mismatches.sort_by(|a, b| b.0.abs().total_cmp(&a.0.abs()));
    let _ = writeln!(
        out,
        "- Sleeper points vs points rebuilt from nflverse stats, off by more than 0.5: {} of {starters}",
        mismatches.len()
    );
    for (_, m) in mismatches.iter().take(15) {
        let _ = writeln!(out, "  - {m}");
    }
    for l in loaded {
        let byes = l.data.byes_by_week();
        let heavy: Vec<String> = byes
            .iter()
            .filter(|(_, n)| **n >= 6)
            .map(|(w, n)| format!("wk{w} ({n})"))
            .collect();
        let unfinished: Vec<i64> = l
            .weeks
            .iter()
            .filter(|w| w.ctx.games.values().any(|g| g.points_for.is_none()))
            .map(|w| w.week)
            .collect();
        let _ = writeln!(
            out,
            "- {}: NFL weeks with 6+ teams on bye (Jersey Roulette redraws): {}; backtested weeks with games lacking a final score: {:?}",
            l.season,
            if heavy.is_empty() { "none".into() } else { heavy.join(", ") },
            unfinished
        );
    }
    out
}

fn draw_checks(loaded: &[Loaded], seeds: u64) -> String {
    let mut out = String::from("\n## Draw checks\n\n");
    let Some(l) = loaded.first() else { return out };
    let byes = l.data.byes_by_week();
    let cfg0 = DrawConfig::new(0, l.playoff_week_start);
    let mut problems = Vec::new();
    let mut redraws = 0;
    let mut chaos: HashMap<RuleId, usize> = HashMap::new();
    for seed in 0..seeds {
        let cfg = DrawConfig {
            seed,
            ..cfg0.clone()
        };
        let season = draw_season(&cfg, &byes);
        let mut seen = Vec::new();
        for d in &season {
            let rule = d.draw.rule;
            redraws += d.log.iter().filter(|e| e.note.contains("redraw")).count();
            if d.format == Format::FreeForAll {
                *chaos.entry(rule).or_default() += 1;
                continue;
            }
            if seen.contains(&rule) {
                problems.push(format!("seed {seed}: {rule:?} drawn twice"));
            }
            seen.push(rule);
            if d.week >= cfg.playoff_week_start && !info(rule).playoff_safe {
                problems.push(format!("seed {seed}: {rule:?} in playoff week {}", d.week));
            }
            if rule == RuleId::JerseyRoulette
                && byes.get(&d.week).copied().unwrap_or(0) >= cfg.jersey_bye_limit
            {
                problems.push(format!(
                    "seed {seed}: Jersey Roulette on a heavy bye week {}",
                    d.week
                ));
            }
            if rule == RuleId::Spotlight && d.draw.spotlight.is_none() {
                problems.push(format!("seed {seed}: Spotlight without a position"));
            }
        }
    }
    let _ = writeln!(
        out,
        "- {seeds} seeded seasons drawn ({} season, weeks 1-{}, playoffs from week {}, Chaos Bowl week {}): {} constraint violations; {} Jersey Roulette redraws in total",
        l.season,
        cfg0.last_week,
        cfg0.playoff_week_start,
        cfg0.chaos_week.unwrap_or(0),
        problems.len(),
        redraws
    );
    for p in problems.iter().take(10) {
        let _ = writeln!(out, "  - {p}");
    }
    let example = draw_season(&DrawConfig::new(2026, l.playoff_week_start), &byes);
    let _ = writeln!(out, "\nExample season (seed 2026):\n");
    for d in &example {
        let extra = match (&d.draw.spotlight, d.draw.parity) {
            (Some(p), _) => format!(" ({p})"),
            (_, Some(p)) => format!(" ({p:?})"),
            _ => String::new(),
        };
        let fmt = if d.format == Format::FreeForAll {
            ", free-for-all"
        } else {
            ""
        };
        let _ = writeln!(
            out,
            "- Week {}: {}{extra}{fmt}",
            d.week,
            info(d.draw.rule).name
        );
    }
    out
}
