//! The playoff bracket and championship odds.

use std::collections::BTreeMap;

use ffpr::compute::playoffs::{play_bracket, Bracket};

/// Seeds 1..=n as roster ids 101.., so a team's seed is easy to read.
fn seeds(n: i64) -> Vec<i64> {
    (101..=100 + n).collect()
}

/// Higher seeds always score more: the better seed wins every game.
fn chalk(rid: i64, _week: i64) -> (f64, bool) {
    (1000.0 - rid as f64, false)
}

#[test]
fn round_weeks_follow_sleepers_round_types() {
    assert_eq!(
        Bracket::new(6, 15, Some(0), None).rounds,
        vec![vec![15], vec![16], vec![17]]
    );
    assert_eq!(
        Bracket::new(6, 15, Some(1), None).rounds,
        vec![vec![15], vec![16], vec![17, 18]]
    );
    assert_eq!(
        Bracket::new(4, 14, Some(2), None).rounds,
        vec![vec![14, 15], vec![16, 17]]
    );
    assert!(Bracket::new(6, 15, None, Some(1)).reseed);
    assert!(!Bracket::new(6, 15, None, Some(0)).reseed);
}

#[test]
fn a_fixed_six_team_bracket_sends_the_top_seed_against_the_4_5_winner() {
    let b = Bracket::new(6, 15, None, None);
    // Upset: 5 beats 4, 6 beats 3. Then 1 v 5 and 2 v 6 in a fixed bracket.
    let mut met: Vec<(i64, i64)> = Vec::new();
    let run = play_bracket(&b, &seeds(6), |rid, week| {
        met.push((week, rid));
        let upset = week == 15 && (rid == 105 || rid == 106);
        (if upset { 2000.0 } else { 1000.0 - rid as f64 }, false)
    });
    let week16: Vec<i64> = met
        .iter()
        .filter(|(w, _)| *w == 16)
        .map(|(_, r)| *r)
        .collect();
    assert_eq!(week16, [101, 105, 102, 106]);
    assert_eq!(run.finalists, [101, 102]);
    assert_eq!(run.champion, Some(101));
}

#[test]
fn a_reseeded_bracket_sends_the_top_seed_against_the_worst_seed_left() {
    let b = Bracket::new(6, 15, None, Some(1));
    let mut met: Vec<(i64, i64)> = Vec::new();
    play_bracket(&b, &seeds(6), |rid, week| {
        met.push((week, rid));
        // 6 upsets 3; 4 beats 5. Re-seeded: 1 v 6, 2 v 4.
        let upset = week == 15 && rid == 106;
        (if upset { 2000.0 } else { 1000.0 - rid as f64 }, false)
    });
    let week16: Vec<i64> = met
        .iter()
        .filter(|(w, _)| *w == 16)
        .map(|(_, r)| *r)
        .collect();
    assert_eq!(week16, [101, 106, 102, 104]);
}

#[test]
fn finished_games_knock_teams_out_and_ties_go_to_the_better_seed() {
    let b = Bracket::new(4, 15, None, None);
    let run = play_bracket(&b, &seeds(4), |rid, week| match week {
        15 => (100.0, true), // every first-round game tied, and final
        _ => chalk(rid, week),
    });
    assert_eq!(run.knocked_out, [104, 103]);
    assert_eq!(run.finalists, [101, 102]);
    assert_eq!(run.champion, Some(101));
}

#[test]
fn eight_and_twelve_team_brackets_play_the_standard_first_round() {
    let mut met = Vec::new();
    play_bracket(&Bracket::new(8, 15, None, None), &seeds(8), |rid, week| {
        if week == 15 {
            met.push(rid);
        }
        chalk(rid, week)
    });
    assert_eq!(met, [101, 108, 104, 105, 102, 107, 103, 106]);

    // Twelve teams: four byes, then 5 v 12, 8 v 9, 6 v 11, 7 v 10.
    let mut met = Vec::new();
    let run = play_bracket(
        &Bracket::new(12, 14, None, None),
        &seeds(12),
        |rid, week| {
            if week == 14 {
                met.push(rid);
            }
            chalk(rid, week)
        },
    );
    assert_eq!(met, [108, 109, 105, 112, 107, 110, 106, 111]);
    assert_eq!(run.champion, Some(101));
}

/// Four teams, three regular-season weeks: 1 v 2 and 3 v 4 each week, and
/// team 1 the best scorer by far.
fn three_weeks() -> Vec<ffpr::models::WeekSummary> {
    use ffpr::raw::RawMatchup;
    let raw: BTreeMap<i64, Vec<RawMatchup>> = (1..=3)
        .map(|w| {
            let week: Vec<RawMatchup> = (1..=4)
                .map(|rid| {
                    serde_json::from_value(serde_json::json!({
                        "roster_id": rid,
                        "matchup_id": (rid + 1) / 2,
                        "points": 160.0 - 15.0 * rid as f64 + w as f64,
                        "starters": [], "players": []
                    }))
                    .unwrap()
                })
                .collect();
            (w, week)
        })
        .collect();
    ffpr::compute::matchups::build_week_summaries(
        &[1, 2, 3, 4],
        &raw,
        &BTreeMap::new(),
        &Default::default(),
        &Default::default(),
        false,
        &Default::default(),
        3,
        None,
    )
}

#[test]
fn championship_odds_add_up_and_respect_played_games() {
    use ffpr::compute::playoffs::simulate_playoff_odds;

    let weeks = three_weeks();
    let bracket = Bracket::new(4, 4, None, None);
    let none = BTreeMap::new();
    let rows = simulate_playoff_odds(
        &weeks,
        &BTreeMap::new(),
        false,
        &bracket,
        &none,
        None,
        2000,
        7,
    );
    let total: f64 = rows.iter().map(|r| r.title_pct).sum();
    assert!((total - 1.0).abs() < 1e-9, "{total}");
    let finals: f64 = rows.iter().map(|r| r.final_pct).sum();
    assert!((finals - 2.0).abs() < 1e-9, "{finals}");
    let best = rows
        .iter()
        .max_by(|a, b| a.title_pct.total_cmp(&b.title_pct))
        .unwrap();
    assert_eq!(best.roster_id, 1);
    assert_eq!(best.seed, Some(1));
    assert!(rows.iter().all(|r| !r.eliminated));

    // Week 4 is played: 4 upsets 1, 2 beats 3. Only 2 and 4 can win it.
    let results = BTreeMap::from([(
        4,
        BTreeMap::from([(1, 50.0), (4, 60.0), (2, 120.0), (3, 90.0)]),
    )]);
    let rows = simulate_playoff_odds(
        &weeks,
        &BTreeMap::new(),
        false,
        &bracket,
        &results,
        None,
        2000,
        7,
    );
    for r in &rows {
        let alive = r.roster_id == 2 || r.roster_id == 4;
        assert_eq!(r.eliminated, !alive, "{r:?}");
        assert_eq!(r.final_pct, if alive { 1.0 } else { 0.0 }, "{r:?}");
        if !alive {
            assert_eq!(r.title_pct, 0.0);
        }
    }
}
