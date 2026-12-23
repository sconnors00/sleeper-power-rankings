//! The playoff matchups: Sleeper's bracket, and the pairings worked out
//! before Sleeper posts them. The bracket and scores are the league's 2026 ones.

use std::collections::BTreeMap;

use ffpr::compute::bracket::{build_playoffs, PlayoffScores};
use ffpr::compute::playoffs::Bracket;
use ffpr::models::{PlayoffGame, Playoffs};
use ffpr::raw::RawBracketGame;
use serde_json::json;

const SEEDS: [i64; 6] = [11, 12, 9, 4, 1, 10];

fn raw() -> Vec<RawBracketGame> {
    serde_json::from_value(json!([
        {"m":1,"r":1,"l":null,"w":null,"t1":4,"t2":1},
        {"m":2,"r":1,"l":null,"w":null,"t1":10,"t2":9},
        {"m":3,"r":2,"l":null,"w":null,"t1":11,"t2":null},
        {"m":4,"r":2,"l":null,"w":null,"t1":12,"t2":null},
        {"p":5,"m":5,"r":2,"l":null,"w":null,"t1":null,"t2":null},
        {"p":1,"m":6,"r":3,"w":null,"t1":null,"t2":null,"t2_from":{"w":4},"t1_from":{"w":3}},
        {"p":3,"m":7,"r":3,"w":null,"t1":null,"t2":null,"t2_from":{"l":4},"t1_from":{"l":3}}
    ]))
    .unwrap()
}

fn week15() -> BTreeMap<i64, f64> {
    BTreeMap::from([(1, 142.51), (4, 143.57), (9, 170.25), (10, 143.26)])
}

fn build(raw: &[RawBracketGame], scores: &PlayoffScores, now: Option<i64>) -> Playoffs {
    let bracket = Bracket::new(6, 15, Some(0), Some(1));
    build_playoffs(raw, &bracket, &SEEDS, scores, now).expect("a bracket")
}

fn pair(g: &PlayoffGame) -> [Option<i64>; 2] {
    [g.sides[0].roster_id, g.sides[1].roster_id]
}

#[test]
fn the_next_round_is_worked_out_before_sleeper_posts_it() {
    let p = build(&raw(), &BTreeMap::from([(15, week15())]), Some(16));
    assert_eq!(p.rounds[0].byes, [11, 12]);
    assert_eq!(p.rounds[0].games[0].winner, Some(4));
    assert_eq!(p.current, 1);
    let semis = &p.rounds[1];
    assert_eq!(semis.weeks, [16]);
    // Re-seeded: 1 plays 4, 2 plays 3; the losers play for 5th.
    assert_eq!(pair(&semis.games[0]), [Some(11), Some(4)]);
    assert_eq!(pair(&semis.games[1]), [Some(12), Some(9)]);
    assert_eq!(pair(&semis.games[2]), [Some(1), Some(10)]);
    assert!(semis.games.iter().all(|g| g.unconfirmed));
    let title = &p.rounds[2].games[0];
    assert_eq!(pair(title), [None, None]);
    assert_eq!(
        title.sides[0].waiting_for.as_deref(),
        Some("Semifinal winner")
    );
    assert_eq!(p.champion, None);
}

#[test]
fn an_upset_moves_the_top_seeds_opponent() {
    let mut scores = week15();
    scores.insert(10, 200.0);
    let p = build(&raw(), &BTreeMap::from([(15, scores)]), Some(16));
    assert_eq!(pair(&p.rounds[1].games[0]), [Some(11), Some(10)]);
    assert_eq!(pair(&p.rounds[1].games[1]), [Some(12), Some(4)]);
}

#[test]
fn a_week_in_progress_decides_nothing() {
    let p = build(&raw(), &BTreeMap::from([(15, week15())]), Some(15));
    assert_eq!(p.current, 0);
    assert_eq!(p.rounds[0].games[0].winner, None);
    assert_eq!(p.rounds[0].games[0].sides[0].points, Some(143.57));
    assert_eq!(pair(&p.rounds[1].games[0]), [Some(11), None]);
}

#[test]
fn a_tie_goes_to_the_better_seed() {
    let mut scores = week15();
    scores.insert(9, 143.26);
    let p = build(&raw(), &BTreeMap::from([(15, scores)]), Some(16));
    assert_eq!(p.rounds[0].games[1].winner, Some(9));
}

#[test]
fn a_finished_bracket_has_a_champion_and_sleepers_winner_stands() {
    let mut raw = raw();
    raw[0].w = Some(1); // Sleeper overrules the score
    let scores = BTreeMap::from([
        (15, week15()),
        (
            16,
            BTreeMap::from([(11, 150.0), (1, 90.0), (12, 100.0), (9, 120.0)]),
        ),
        (
            17,
            BTreeMap::from([(11, 99.0), (9, 101.0), (1, 80.0), (12, 85.0)]),
        ),
    ]);
    let p = build(&raw, &scores, None);
    assert_eq!(p.rounds[0].games[0].winner, Some(1));
    assert_eq!(pair(&p.rounds[2].games[0]), [Some(11), Some(9)]);
    assert_eq!(pair(&p.rounds[2].games[1]), [Some(1), Some(12)]);
    assert_eq!(p.champion, Some(9));
}

#[test]
fn seeds_that_dont_match_the_bracket_are_left_out() {
    let bracket = Bracket::new(6, 15, Some(0), Some(1));
    let scores = BTreeMap::from([(15, week15())]);
    let p = build_playoffs(&raw(), &bracket, &[11, 12, 9, 4, 1, 7], &scores, Some(16)).unwrap();
    assert_eq!(p.rounds[0].games[0].sides[0].seed, None);
    assert_eq!(pair(&p.rounds[1].games[0]), [Some(11), None]);
}
