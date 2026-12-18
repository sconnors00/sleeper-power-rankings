//! Weird Rules engine and draw: every rule on one hand-checked matchup, plus
//! the edge cases (byes, empty slots, ties, negative scores, free-for-all,
//! commissioner export, draw constraints).

use std::collections::{BTreeMap, HashMap};

use ffpr::weird::data::{is_standalone, parse_games, parse_stats};
use ffpr::weird::draw::{draw_season, draw_week, DrawConfig, Format};
use ffpr::weird::engine::{
    rank_free_for_all, score_matchup, score_team, DecidedBy, Lineup, MatchupResult, Parity,
    PlayerInfo, RawStats, RuleDraw, Scoring, Slot, TeamGame, WeekContext,
};
use ffpr::weird::rules::{info, scrabble_name, scrabble_value, RuleId, RULES};

fn player(
    name: &str,
    pos: &str,
    team: &str,
    number: i64,
    exp: i64,
    round: Option<i64>,
) -> PlayerInfo {
    PlayerInfo {
        name: name.to_string(),
        last_name: name.split_whitespace().last().unwrap().to_string(),
        position: pos.to_string(),
        nfl_team: Some(team.to_string()),
        number: Some(number),
        years_exp: Some(exp),
        draft_round: round,
    }
}

fn game(opp: &str, home: bool, pf: i64, pa: i64, standalone: bool, division: bool) -> TeamGame {
    TeamGame {
        opponent: opp.to_string(),
        home,
        points_for: Some(pf),
        points_against: Some(pa),
        standalone,
        division,
    }
}

/// KC (home) beat BUF 27-20 in a standalone game; SF at DAL tied 24-24;
/// BAL (home) beat MIA 30-10; PHI won at NYG 21-17 in a division game; NYJ bye.
fn ctx() -> WeekContext {
    let mut players = HashMap::new();
    for (id, p) in [
        ("qb1", player("Patrick Mahomes", "QB", "KC", 15, 8, Some(1))),
        (
            "rb1",
            player("Christian McCaffrey", "RB", "SF", 23, 0, Some(3)),
        ),
        ("wr1", player("CeeDee Lamb", "WR", "DAL", 88, 5, None)),
        ("te1", player("Travis Kelce", "TE", "KC", 87, 11, Some(10))),
        ("k1", player("Justin Tucker", "K", "BAL", 9, 13, None)),
        (
            "PHI",
            player("Philadelphia Eagles", "DEF", "PHI", 0, 0, None),
        ),
        ("qb2", player("Josh Allen", "QB", "BUF", 17, 7, Some(1))),
        ("rb2", player("Isiah Pacheco", "RB", "KC", 10, 3, Some(6))),
        ("wr2", player("Tyreek Hill", "WR", "MIA", 10, 9, Some(2))),
        ("te2", player("Mark Andrews", "TE", "BAL", 89, 7, Some(8))),
        ("wr3", player("Garrett Wilson", "WR", "NYJ", 5, 3, Some(4))),
        ("k2", player("Tyler Bass", "K", "BUF", 2, 5, None)),
        ("DAL", player("Dallas Cowboys", "DEF", "DAL", 0, 0, None)),
    ] {
        players.insert(id.to_string(), p);
    }
    players.get_mut("PHI").unwrap().number = None;
    players.get_mut("DAL").unwrap().number = None;

    let mut games = HashMap::new();
    for (team, g) in [
        ("KC", game("BUF", true, 27, 20, true, false)),
        ("BUF", game("KC", false, 20, 27, true, false)),
        ("SF", game("DAL", false, 24, 24, false, false)),
        ("DAL", game("SF", true, 24, 24, false, false)),
        ("BAL", game("MIA", true, 30, 10, false, false)),
        ("MIA", game("BAL", false, 10, 30, false, false)),
        ("PHI", game("NYG", false, 21, 17, false, true)),
        ("NYG", game("PHI", true, 17, 21, false, true)),
    ] {
        games.insert(team.to_string(), g);
    }

    let mut stats = HashMap::new();
    stats.insert(
        "qb1".to_string(),
        RawStats {
            completions: 20.0,
            pass_yds: 250.0,
            pass_td: 2.0,
            pass_int: 1.0,
            pass_fd: 12.0,
            carries: 3.0,
            rush_yds: 15.0,
            rush_fd: 1.0,
            ..Default::default()
        },
    );
    stats.insert(
        "rb1".to_string(),
        RawStats {
            carries: 18.0,
            rush_yds: 90.0,
            rush_td: 1.0,
            rush_fd: 5.0,
            receptions: 3.0,
            rec_yds: 20.0,
            rec_fd: 1.0,
            ..Default::default()
        },
    );
    stats.insert(
        "te1".to_string(),
        RawStats {
            receptions: 5.0,
            rec_yds: 60.0,
            rec_td: 1.0,
            rec_fd: 3.0,
            ..Default::default()
        },
    );
    let scoring = Scoring(
        [
            ("pass_yd", 0.04),
            ("pass_td", 4.0),
            ("pass_int", -2.0),
            ("rec", 1.0),
            ("rec_yd", 0.1),
            ("rec_td", 6.0),
            ("rush_yd", 0.1),
            ("rush_td", 6.0),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v))
        .collect(),
    );
    WeekContext {
        week: 5,
        players,
        stats,
        games,
        scoring,
        last_round: 17,
    }
}

fn lineup(roster_id: i64, slots: &[(&str, Option<&str>, f64)]) -> Lineup {
    Lineup {
        roster_id,
        matchup_id: Some(1),
        slots: slots
            .iter()
            .map(|(slot, pid, base)| Slot {
                slot: slot.to_string(),
                player_id: pid.map(str::to_string),
                base: *base,
            })
            .collect(),
    }
}

/// Team A (normal 55): an empty FLEX and a WR who scored 0.
fn team_a() -> Lineup {
    lineup(
        1,
        &[
            ("QB", Some("qb1"), 20.0),
            ("RB", Some("rb1"), 15.0),
            ("WR", Some("wr1"), 0.0),
            ("TE", Some("te1"), 8.0),
            ("FLEX", None, 0.0),
            ("K", Some("k1"), 5.0),
            ("DEF", Some("PHI"), 7.0),
        ],
    )
}

/// Team B (normal 52): a FLEX on bye.
fn team_b() -> Lineup {
    lineup(
        2,
        &[
            ("QB", Some("qb2"), 25.0),
            ("RB", Some("rb2"), 6.0),
            ("WR", Some("wr2"), 12.0),
            ("TE", Some("te2"), 4.0),
            ("FLEX", Some("wr3"), 0.0),
            ("K", Some("k2"), 3.0),
            ("DEF", Some("DAL"), 2.0),
        ],
    )
}

fn play(draw: RuleDraw) -> MatchupResult {
    score_matchup(&draw, 1, &team_a(), &team_b(), &ctx())
}

fn scores(m: &MatchupResult) -> (f64, f64) {
    (m.teams[0].score, m.teams[1].score)
}

fn check(rule: RuleId, a: f64, b: f64, winner: i64) -> MatchupResult {
    let m = play(RuleDraw::new(rule));
    assert_eq!(scores(&m), (a, b), "{rule:?} scores");
    assert_eq!(m.winner, Some(winner), "{rule:?} winner");
    assert_export_matches(&m);
    m
}

fn assert_export_matches(m: &MatchupResult) {
    let [ea, eb] = m.export;
    let sleeper = if ea > eb {
        Some(m.teams[0].roster_id)
    } else if eb > ea {
        Some(m.teams[1].roster_id)
    } else {
        None
    };
    assert_eq!(
        sleeper, m.winner,
        "export {:?} must give Sleeper the same winner",
        m.export
    );
}

#[test]
fn every_rule_is_catalogued_once_with_its_flags() {
    assert_eq!(RULES.len(), 25);
    for (i, r) in RULES.iter().enumerate() {
        assert_eq!(r.number as usize, i + 1);
        assert!(!r.description.is_empty() && !r.strategy.is_empty());
    }
    let not_playoff: Vec<RuleId> = RULES
        .iter()
        .filter(|r| !r.playoff_safe)
        .map(|r| r.id)
        .collect();
    assert_eq!(
        not_playoff,
        [
            RuleId::OppositeDay,
            RuleId::PriceIsRight,
            RuleId::TeamSpirit,
            RuleId::JerseyRoulette,
            RuleId::ScrabbleWeek
        ]
    );
    let raw: Vec<u8> = RULES
        .iter()
        .filter(|r| r.needs_raw_stats)
        .map(|r| r.number)
        .collect();
    assert_eq!(raw, [7, 8, 9, 10, 11, 12]);
}

#[test]
fn opposite_day_counts_zeros_and_empty_slots_as_25_and_lowest_wins() {
    // A: 20+15+25+8+25+5+7; B: 25+6+12+4+25+3+2.
    let m = check(RuleId::OppositeDay, 105.0, 77.0, 2);
    assert_eq!(m.export, [895.0, 923.0]);
}

#[test]
fn highlander_counts_only_the_top_starter() {
    let m = check(RuleId::Highlander, 20.0, 25.0, 2);
    let counted: Vec<&str> = m.teams[0]
        .lines
        .iter()
        .filter(|l| l.counts)
        .map(|l| l.slot.as_str())
        .collect();
    assert_eq!(counted, ["QB"]);
}

#[test]
fn weakest_link_ties_at_zero_go_to_normal_scoring() {
    // Both have a 0 (A's WR scored 0, A's FLEX is empty; B's FLEX is on bye).
    let m = check(RuleId::WeakestLink, 0.0, 0.0, 1);
    assert_eq!(m.decided_by, DecidedBy::NormalScoring);
    assert_eq!(m.export, [0.01, 0.0]);
}

#[test]
fn weakest_link_ignores_kicker_and_defense() {
    let a = lineup(
        1,
        &[
            ("QB", Some("qb1"), 20.0),
            ("K", Some("k1"), -1.0),
            ("DEF", Some("PHI"), -4.0),
        ],
    );
    let t = score_team(&RuleDraw::new(RuleId::WeakestLink), &a, None, &ctx());
    assert_eq!(t.score, 20.0);
}

#[test]
fn robin_hood_swaps_each_teams_top_starter() {
    // A: 55 - 20 + 25; B: 52 - 25 + 20.
    check(RuleId::RobinHood, 60.0, 47.0, 1);
}

#[test]
fn slot_battles_count_slots_won() {
    // A wins RB, TE, K, DEF; B wins QB, WR; FLEX tied.
    let m = check(RuleId::SlotBattles, 4.0, 2.0, 1);
    assert_eq!(m.export, [4.0, 2.0]);
}

#[test]
fn slot_battles_equal_slots_go_to_total_points() {
    let a = lineup(1, &[("QB", Some("qb1"), 20.0), ("RB", Some("rb1"), 5.0)]);
    let b = lineup(2, &[("QB", Some("qb2"), 10.0), ("RB", Some("rb2"), 30.0)]);
    let m = score_matchup(&RuleDraw::new(RuleId::SlotBattles), 1, &a, &b, &ctx());
    assert_eq!(m.winner, Some(2));
    assert_eq!(m.decided_by, DecidedBy::SlotTotal);
    assert_export_matches(&m);
}

#[test]
fn price_is_right_closest_without_going_over() {
    let mut d = RuleDraw::new(RuleId::PriceIsRight);
    assert_eq!(play(d.clone()).winner, Some(1)); // 55 and 52, both under 100
    d.target = 54.0; // A busts
    let m = play(d.clone());
    assert_eq!(m.winner, Some(2));
    assert_export_matches(&m);
    d.target = 50.0; // both bust: the lower score wins
    let m = play(d);
    assert_eq!(m.winner, Some(2));
    assert_export_matches(&m);
}

#[test]
fn raw_stat_rules_use_nflverse_stats_and_kdef_score_normally() {
    // K 5 + DEF 7 = 12 on top of each; wr1 has no stats row (0).
    let a = team_a();
    let c = ctx();
    let score = |rule| score_team(&RuleDraw::new(rule), &a, None, &c).score;
    assert_eq!(score(RuleId::TdOrBust), 36.0); // 2 pass TD + 1 rush + 1 rec, x6
    assert_eq!(score(RuleId::YardsOnly), 40.5); // 11.5 + 11 + 6
    assert_eq!(score(RuleId::GroundAndPound), 28.5); // 1.5 + 15
    assert_eq!(score(RuleId::FirstDownMachine), 38.0); // 8 + 12 + 6
    assert_eq!(score(RuleId::AirRaid), 50.0); // 16 + 5 + 17
    assert_eq!(score(RuleId::VolumeWeek), 61.0); // 23 + 21 + 5
}

#[test]
fn spotlight_triples_the_drawn_position() {
    let mut d = RuleDraw::new(RuleId::Spotlight);
    d.spotlight = Some("QB".into());
    let m = play(d);
    assert_eq!(scores(&m), (95.0, 102.0));
    d = RuleDraw::new(RuleId::Spotlight);
    d.spotlight = Some("DEF".into());
    assert_eq!(scores(&play(d)), (69.0, 56.0));
}

#[test]
fn road_warriors_doubles_away_and_halves_home() {
    // qb1 10, rb1 30, wr1 0, te1 4, k1 2.5, PHI 14.
    let m = play(RuleDraw::new(RuleId::RoadWarriors));
    assert_eq!(m.teams[0].score, 60.5);
    // wr3 is on bye: 0, noted as such.
    assert!(m.teams[1].lines[4].note.contains("bye"));
}

#[test]
fn garbage_time_and_winners_only_follow_nfl_results_and_ties_count_for_neither() {
    check(RuleId::GarbageTime, 0.0, 40.0, 2);
    check(RuleId::WinnersOnly, 40.0, 10.0, 1);
}

#[test]
fn team_spirit_scores_the_nfl_teams_points() {
    // KC 27 + SF 24 + DAL 24 + KC 27 + empty 0 + BAL 30 + PHI 21.
    let m = play(RuleDraw::new(RuleId::TeamSpirit));
    assert_eq!(m.teams[0].score, 153.0);
}

#[test]
fn prime_time_triples_standalone_games() {
    // qb1 and te1 played the standalone KC game: 55 + 40 + 16.
    assert_eq!(play(RuleDraw::new(RuleId::PrimeTime)).teams[0].score, 111.0);
}

#[test]
fn late_round_heroes_scales_by_round_and_waiver_adds_count_as_the_last() {
    // 20x1 + 15x1.2 + 0 + 8x1.9 + 5x2.6 + 7x2.6.
    assert_eq!(
        play(RuleDraw::new(RuleId::LateRoundHeroes)).teams[0].score,
        84.4
    );
}

#[test]
fn rookie_week_and_division_rivals() {
    assert_eq!(play(RuleDraw::new(RuleId::RookieWeek)).teams[0].score, 85.0);
    assert_eq!(
        play(RuleDraw::new(RuleId::DivisionRivals)).teams[0].score,
        62.0
    );
}

#[test]
fn mutually_assured_destruction_zeroes_shared_nfl_teams_on_both_sides() {
    // Shared: KC (qb1, te1 / rb2), DAL (wr1 / the DAL DEF), BAL (k1 / te2).
    check(RuleId::MutuallyAssuredDestruction, 22.0, 40.0, 2);
}

#[test]
fn flex_captain_triples_the_flex_and_halves_the_rest() {
    let m = play(RuleDraw::new(RuleId::FlexCaptain));
    assert_eq!(m.teams[0].score, 27.5); // empty FLEX
    let a = lineup(
        1,
        &[
            ("QB", Some("qb1"), 20.0),
            ("FLEX", Some("rb1"), 15.0),
            ("SUPER_FLEX", Some("qb2"), 10.0),
        ],
    );
    let t = score_team(&RuleDraw::new(RuleId::FlexCaptain), &a, None, &ctx());
    assert_eq!(t.score, 10.0 + 45.0 + 5.0);
}

#[test]
fn jersey_roulette_scores_matching_numbers_and_always_the_defense() {
    let mut d = RuleDraw::new(RuleId::JerseyRoulette);
    d.parity = Some(Parity::Odd);
    assert_eq!(play(d.clone()).teams[0].score, 55.0); // #15, #23, #87, #9 + DEF
    d.parity = Some(Parity::Even);
    assert_eq!(play(d).teams[0].score, 7.0); // #88 scored 0, DEF 7
}

#[test]
fn scrabble_week_uses_last_name_and_team_nickname() {
    assert_eq!(scrabble_value("Mahomes"), 14);
    assert_eq!(scrabble_value("McCaffrey"), 24);
    assert_eq!(scrabble_name("Harrison Jr."), "Harrison");
    assert_eq!(scrabble_name("St. Brown"), "St. Brown");
    // 20x1.4 + 15x2.4 + 0 + 8x1.1 + 5x1.2 + 7x0.7.
    assert_eq!(
        play(RuleDraw::new(RuleId::ScrabbleWeek)).teams[0].score,
        83.7
    );
}

#[test]
fn a_full_tie_exports_equal_values() {
    let a = lineup(1, &[("QB", Some("qb1"), 10.0)]);
    let b = lineup(2, &[("QB", Some("qb2"), 10.0)]);
    let m = score_matchup(&RuleDraw::new(RuleId::Highlander), 1, &a, &b, &ctx());
    assert_eq!(m.winner, None);
    assert_eq!(m.decided_by, DecidedBy::Tie);
    assert_eq!(m.export[0], m.export[1]);
}

#[test]
fn negative_scores_are_kept() {
    let a = lineup(1, &[("QB", Some("qb1"), -3.0), ("DEF", Some("PHI"), -2.0)]);
    let b = lineup(2, &[("QB", Some("qb2"), -1.0)]);
    let d = RuleDraw::new(RuleId::Highlander);
    let m = score_matchup(&d, 1, &a, &b, &ctx());
    assert_eq!(scores(&m), (-2.0, -1.0));
    assert_eq!(m.winner, Some(2));
    let m = score_matchup(&RuleDraw::new(RuleId::OppositeDay), 1, &a, &b, &ctx());
    assert_eq!(m.winner, Some(1)); // -5 is lower
    assert_export_matches(&m);
}

#[test]
fn every_rule_exports_sleeper_winners_correctly() {
    for r in RULES.iter() {
        let mut d = RuleDraw::new(r.id);
        d.spotlight = Some("RB".into());
        d.parity = Some(Parity::Odd);
        let m = play(d);
        assert_export_matches(&m);
    }
}

#[test]
fn free_for_all_ranks_everyone_and_shares_tied_ranks() {
    let c = ctx();
    let d = RuleDraw::new(RuleId::Highlander);
    let teams: Vec<_> = [
        lineup(1, &[("QB", Some("qb1"), 20.0)]),
        lineup(2, &[("QB", Some("qb2"), 25.0)]),
        lineup(3, &[("QB", Some("qb1"), 20.0)]),
    ]
    .iter()
    .map(|l| score_team(&d, l, None, &c))
    .collect();
    let rows = rank_free_for_all(&d, &teams);
    let ranks: Vec<(i64, i64)> = rows.iter().map(|r| (r.roster_id, r.rank)).collect();
    assert_eq!(ranks, [(2, 1), (1, 2), (3, 2)]);
}

fn byes() -> BTreeMap<i64, usize> {
    (1..=18).map(|w| (w, if w == 9 { 6 } else { 2 })).collect()
}

#[test]
fn the_draw_is_reproducible_and_keeps_its_constraints() {
    let cfg = DrawConfig::new(42, 15);
    assert_eq!(cfg.last_week, 17);
    assert_eq!(cfg.chaos_week, Some(18));
    let one = draw_season(&cfg, &byes());
    let two = draw_season(&cfg, &byes());
    let rules =
        |s: &[ffpr::weird::draw::WeekDraw]| s.iter().map(|d| d.draw.rule).collect::<Vec<_>>();
    assert_eq!(rules(&one), rules(&two));
    assert_eq!(one.len(), 18);
    for seed in 0..500 {
        let season = draw_season(
            &DrawConfig {
                seed,
                ..cfg.clone()
            },
            &byes(),
        );
        let h2h: Vec<RuleId> = season
            .iter()
            .filter(|d| d.format == Format::HeadToHead)
            .map(|d| d.draw.rule)
            .collect();
        let mut unique = h2h.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(unique.len(), h2h.len(), "seed {seed}: no replacement");
        for d in &season {
            assert!(!d.log.is_empty());
            if (15..=17).contains(&d.week) {
                assert!(
                    info(d.draw.rule).playoff_safe,
                    "seed {seed} week {}",
                    d.week
                );
            }
            if d.week == 9 {
                assert_ne!(d.draw.rule, RuleId::JerseyRoulette, "seed {seed}: 6 byes");
            }
            if d.week == 18 {
                assert_eq!(d.format, Format::FreeForAll);
                assert!(!info(d.draw.rule).needs_opponent);
                assert!(
                    !h2h.contains(&d.draw.rule),
                    "seed {seed}: Chaos Bowl prefers unplayed rules"
                );
            }
            assert_eq!(d.draw.rule == RuleId::Spotlight, d.draw.spotlight.is_some());
            assert_eq!(
                d.draw.rule == RuleId::JerseyRoulette,
                d.draw.parity.is_some()
            );
        }
    }
}

#[test]
fn a_week_draws_the_same_from_the_same_history() {
    let cfg = DrawConfig::new(7, 15);
    let season = draw_season(&cfg, &byes());
    let again = draw_week(&cfg, &season[..9], 10, 2);
    assert_eq!(again.draw.rule, season[9].draw.rule);
}

#[test]
fn a_jersey_roulette_redraw_is_logged() {
    // Find a seed whose week-9 first pick is Jersey Roulette.
    let found = (0..5000).find_map(|seed| {
        let d = draw_week(&DrawConfig::new(seed, 15), &[], 9, 6);
        d.log.iter().any(|e| e.note.contains("redraw")).then_some(d)
    });
    let d = found.expect("some seed draws Jersey Roulette first");
    assert_ne!(d.draw.rule, RuleId::JerseyRoulette);
    assert_eq!(d.log[0].picked, "jersey_roulette");
    assert_eq!(d.log[1].step, "redraw");
}

#[test]
fn nflverse_files_parse() {
    let games = "season,game_type,week,gameday,weekday,gametime,away_team,away_score,home_team,home_score,div_game\n\
        2026,REG,1,2026-09-10,Thursday,20:20,LA,20,SEA,24,1\n\
        2026,REG,1,2026-09-13,Sunday,13:00,NYJ,,BUF,,1\n\
        2026,WC,19,2027-01-10,Sunday,13:00,KC,30,BUF,20,0\n";
    let schedule = parse_games(games, "2026").unwrap();
    let (weeks, teams) = (&schedule.games, &schedule.teams);
    // 20:20 EDT on 10 Sep 2026 = 00:20 UTC on the 11th.
    assert_eq!(schedule.kickoffs[&1][0].utc, 1_789_086_000);
    assert_eq!(teams.len(), 4);
    let w1 = &weeks[&1];
    assert!(w1["LAR"].standalone && !w1["LAR"].home && w1["LAR"].division);
    assert_eq!(w1["LAR"].points_for, Some(20));
    assert_eq!(w1["BUF"].points_for, None);
    assert!(!weeks.contains_key(&19));

    let stats =
        "player_id,season_type,week,team,carries,rushing_yards,rushing_tds,rushing_first_downs\n\
        00-1,REG,3,LA,10,55,1,3\n00-1,POST,19,LA,1,1,0,0\n";
    let s = parse_stats(stats).unwrap();
    let (row, team) = &s[&(3, "00-1".to_string())];
    assert_eq!(
        (row.carries, row.rush_yds, row.rush_td, row.rush_fd),
        (10.0, 55.0, 1.0, 3.0)
    );
    assert_eq!(team, "LAR");
    assert_eq!(s.len(), 1);
}

#[test]
fn standalone_games() {
    assert!(is_standalone("Monday", "2026-09-14", "20:15"));
    assert!(is_standalone("Sunday", "2026-09-13", "20:20"));
    assert!(is_standalone("Sunday", "2022-12-25", "13:00"));
    assert!(!is_standalone("Sunday", "2026-09-13", "16:25"));
    assert!(!is_standalone("Sunday", "2026-09-13", "09:30"));
}
