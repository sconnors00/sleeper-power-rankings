//! The Eastern-time clock and the Tuesday tick: when weeks draw and lock,
//! what waits, and that running it again changes nothing.

use std::collections::HashMap;

use anyhow::Result;
use ffpr::raw::RawMatchup;
use ffpr::weird::clock::{days_from_civil, draw_time, et_to_utc, format_utc, lock_time, parse_utc};
use ffpr::weird::data::{Kickoff, SeasonData};
use ffpr::weird::draw::DrawConfig;
use ffpr::weird::engine::{RawStats, TeamGame};
use ffpr::weird::rules::{RuleId, RULES};
use ffpr::weird::state::{seed_from_secret, SeasonState};
use ffpr::weird::tick::{tick, TickInput};

fn at(text: &str) -> i64 {
    parse_utc(text).unwrap()
}

#[test]
fn eastern_time_follows_us_daylight_saving() {
    // Noon EDT in September is 16:00 UTC; noon EST in December is 17:00 UTC.
    assert_eq!(
        format_utc(et_to_utc(days_from_civil(2026, 9, 8), 12, 0)),
        "2026-09-08T16:00:00Z"
    );
    assert_eq!(
        format_utc(et_to_utc(days_from_civil(2026, 12, 15), 12, 0)),
        "2026-12-15T17:00:00Z"
    );
    // DST ends on the first Sunday of November (1 Nov 2026).
    assert_eq!(
        format_utc(et_to_utc(days_from_civil(2026, 10, 31), 12, 0)),
        "2026-10-31T16:00:00Z"
    );
    assert_eq!(
        format_utc(et_to_utc(days_from_civil(2026, 11, 2), 12, 0)),
        "2026-11-02T17:00:00Z"
    );
}

#[test]
fn draws_are_the_tuesday_before_and_locks_the_tuesday_after() {
    // Week 1 opens Thursday 10 Sep 2026 and ends Monday 14 Sep.
    let thu = days_from_civil(2026, 9, 10);
    let mon = days_from_civil(2026, 9, 14);
    assert_eq!(format_utc(draw_time(thu)), "2026-09-08T16:00:00Z");
    assert_eq!(format_utc(lock_time(mon)), "2026-09-15T16:00:00Z");
    // A week that ends on a Tuesday locks a week later, not the same day.
    let tue = days_from_civil(2026, 9, 15);
    assert_eq!(format_utc(lock_time(tue)), "2026-09-22T16:00:00Z");
    // A week that opens on a Tuesday draws at noon that day.
    assert_eq!(format_utc(draw_time(tue)), "2026-09-15T16:00:00Z");
}

/// Two weeks: KC beats BUF each week, Thursday night and Monday night.
fn data(final_week_1: bool) -> SeasonData {
    let mut d = SeasonData {
        roster_positions: vec!["QB".into(), "BN".into()],
        last_round: 15,
        ..Default::default()
    };
    for (week, thu, mon) in [
        (1, "2026-09-11T00:20", "2026-09-15T00:15"),
        (2, "2026-09-18T00:15", "2026-09-22T00:15"),
    ] {
        let scored = week == 1 && final_week_1;
        let game = |opp: &str, home: bool, pf: i64, pa: i64| TeamGame {
            opponent: opp.into(),
            home,
            points_for: scored.then_some(pf),
            points_against: scored.then_some(pa),
            standalone: true,
            division: true,
        };
        d.games.insert(
            week,
            HashMap::from([
                ("KC".to_string(), game("BUF", true, 27, 20)),
                ("BUF".to_string(), game("KC", false, 20, 27)),
            ]),
        );
        d.kickoffs.insert(
            week,
            vec![
                Kickoff {
                    away: "BUF".into(),
                    home: "KC".into(),
                    utc: at(thu),
                },
                Kickoff {
                    away: "NYJ".into(),
                    home: "NE".into(),
                    utc: at(mon),
                },
            ],
        );
    }
    d.nfl_teams = ["KC", "BUF", "NE", "NYJ"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    d.players = serde_json::from_value(serde_json::json!({
        "p1": {"full_name": "A One", "last_name": "One", "position": "QB", "team": "KC", "number": 15, "years_exp": 3},
        "p2": {"full_name": "B Two", "last_name": "Two", "position": "QB", "team": "BUF", "number": 17, "years_exp": 0}
    }))
    .unwrap();
    d.gsis = HashMap::from([("p1".into(), "00-1".into()), ("p2".into(), "00-2".into())]);
    d
}

fn matchups(week: i64) -> Result<Option<Vec<RawMatchup>>> {
    if week != 1 {
        return Ok(None);
    }
    Ok(Some(serde_json::from_value(serde_json::json!([
        {"roster_id": 1, "matchup_id": 1, "points": 20.0, "starters": ["p1"], "starters_points": [20.0], "players": ["p1"], "players_points": {"p1": 20.0}},
        {"roster_id": 2, "matchup_id": 1, "points": 25.0, "starters": ["p2"], "starters_points": [25.0], "players": ["p2"], "players_points": {"p2": 25.0}}
    ]))?))
}

/// A config whose only drawable rule is `rule` (in a regular-season week).
fn only(rule: RuleId) -> DrawConfig {
    let mut cfg = DrawConfig::new(seed_from_secret("test").0, 15);
    cfg.reserved = RULES
        .iter()
        .map(|r| r.id)
        .filter(|id| *id != rule)
        .collect();
    cfg
}

fn run(
    state: &mut SeasonState,
    d: &mut SeasonData,
    cfg: &DrawConfig,
    now: &str,
) -> ffpr::weird::tick::TickReport {
    tick(
        state,
        TickInput {
            data: d,
            cfg,
            rostered: vec!["p1".into(), "p2".into()],
            matchups: &matchups,
        },
        at(now),
    )
    .unwrap()
}

#[test]
fn the_tick_draws_on_tuesday_noon_and_locks_the_next_tuesday() {
    let cfg = only(RuleId::Highlander);
    let mut d = data(true);
    let mut st = SeasonState::new("L", "2026", "x");

    // Monday before week 1: nothing yet.
    assert!(run(&mut st, &mut d, &cfg, "2026-09-07T20:00:00Z")
        .changed
        .is_empty());
    // Tuesday 11:59 ET: still nothing; 12:00 ET draws week 1 only.
    assert!(run(&mut st, &mut d, &cfg, "2026-09-08T15:59:00Z")
        .changed
        .is_empty());
    let r = run(&mut st, &mut d, &cfg, "2026-09-08T16:00:00Z");
    assert_eq!(r.changed, ["drew week 1: Highlander"]);
    assert_eq!(
        st.draws[0].players.len(),
        2,
        "player details are fixed at the draw"
    );
    assert_eq!(st.draws[0].players["p2"].years_exp, Some(0));

    // The next Tuesday at noon: week 1 locks, week 2 draws.
    let mut cfg2 = cfg.clone();
    cfg2.reserved.retain(|id| *id != RuleId::RookieWeek);
    let r = run(&mut st, &mut d, &cfg2, "2026-09-15T16:00:00Z");
    assert_eq!(
        r.changed,
        ["locked week 1 (Highlander)", "drew week 2: Rookie Week"]
    );
    let locked = &st.locked[0];
    assert!(locked.regular_season);
    assert_eq!(locked.matchups[0].winner, Some(2));
    assert_eq!(locked.locked_at, "2026-09-15T16:00:00Z");

    // Running again changes nothing.
    let before = serde_json::to_string(&st).unwrap();
    let r = run(&mut st, &mut d, &cfg2, "2026-09-15T17:41:00Z");
    assert!(r.changed.is_empty());
    assert_eq!(serde_json::to_string(&st).unwrap(), before);
}

#[test]
fn a_locked_week_keeps_its_draw_time_player_details() {
    let cfg = only(RuleId::RookieWeek);
    let mut d = data(true);
    let mut st = SeasonState::new("L", "2026", "x");
    run(&mut st, &mut d, &cfg, "2026-09-08T16:00:00Z");
    // After the draw Sleeper bumps p2's experience: the lock must still see a rookie.
    d.players.get_mut("p2").unwrap().years_exp = Some(1);
    run(&mut st, &mut d, &cfg, "2026-09-15T16:00:00Z");
    let m = &st.locked[0].matchups[0];
    assert_eq!(m.teams[1].score, 75.0);
}

#[test]
fn locking_waits_for_final_scores_and_for_stats_when_the_rule_needs_them() {
    let cfg = only(RuleId::TdOrBust);
    let mut d = data(false);
    let mut st = SeasonState::new("L", "2026", "x");
    run(&mut st, &mut d, &cfg, "2026-09-08T16:00:00Z");
    let r = run(&mut st, &mut d, &cfg, "2026-09-15T16:00:00Z");
    assert!(st.locked.is_empty());
    assert!(r.waiting.iter().any(|w| w.contains("final")), "{r:?}");

    let mut d = data(true);
    let r = run(&mut st, &mut d, &cfg, "2026-09-15T16:00:00Z");
    assert!(st.locked.is_empty());
    assert!(r.waiting.iter().any(|w| w.contains("nflverse")), "{r:?}");

    d.stats.insert(
        (1, "00-1".into()),
        (
            RawStats {
                pass_td: 2.0,
                ..Default::default()
            },
            "KC".into(),
        ),
    );
    let r = run(&mut st, &mut d, &cfg, "2026-09-15T18:00:00Z");
    assert_eq!(r.changed, ["locked week 1 (TD or Bust)"]);
    assert_eq!(st.locked[0].matchups[0].teams[0].score, 12.0);
    assert_eq!(st.locked[0].matchups[0].winner, Some(1));
}

#[test]
fn a_late_job_catches_up_every_missed_week() {
    let mut cfg = only(RuleId::Highlander);
    cfg.reserved.retain(|id| *id != RuleId::RookieWeek);
    let mut d = data(true);
    let mut st = SeasonState::new("L", "2026", "x");
    let r = run(&mut st, &mut d, &cfg, "2026-09-16T12:00:00Z");
    // Week 1 drew and locked, week 2 drew; week 2 can't lock (no lock time yet).
    assert_eq!(st.draws.len(), 2);
    assert_eq!(st.locked.len(), 1);
    assert_eq!(r.changed.len(), 3);
}

#[test]
fn the_seed_commitment_is_the_sha256_of_the_secret() {
    let (seed, commit) = seed_from_secret("abc");
    assert_eq!(
        commit,
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert_eq!(seed, seed_from_secret("abc").0);
    assert_ne!(seed, seed_from_secret("abd").0);
}
