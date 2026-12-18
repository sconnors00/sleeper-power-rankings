//! Shared test vectors for the Weird Rules engine: every live rule on the
//! hand-checked fixture from `tests/weird.rs`, plus edge-case lineups (empty
//! slots, negative scores, full ties, FLEX and SUPER_FLEX, slot-battle ties,
//! rounding, unknown players, uneven lineups).
//!
//! The vectors live in `tests/fixtures/weird_vectors.json`; the browser port
//! (`static/weird.js`) is checked against the same file by
//! `tests/js/weird.test.mjs`. Regenerate with
//! `UPDATE_WEIRD_VECTORS=1 cargo test --test weird_vectors`.

use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;

use ffpr::weird::engine::{
    score_matchup, Lineup, MatchupResult, Parity, PlayerInfo, RawStats, RuleDraw, Scoring, Slot,
    TeamGame, WeekContext,
};
use ffpr::weird::rules::{Liveness, RuleId, RULES};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

// ---- The fixture, copied from tests/weird.rs ------------------------------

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

// ---- Edge-case lineups -----------------------------------------------------

/// (name, team A, team B). Each pair is played under every live rule.
fn edge_pairs() -> Vec<(&'static str, Lineup, Lineup)> {
    vec![
        ("fixture", team_a(), team_b()),
        (
            "negative",
            lineup(
                1,
                &[
                    ("QB", Some("qb1"), -3.0),
                    ("RB", Some("rb1"), -0.5),
                    ("WR", Some("wr1"), -2.37),
                    ("TE", Some("te1"), 0.0),
                    ("FLEX", None, 0.0),
                    ("K", Some("k1"), -1.0),
                    ("DEF", Some("PHI"), -4.0),
                ],
            ),
            lineup(
                2,
                &[
                    ("QB", Some("qb2"), -1.0),
                    ("RB", Some("rb2"), -0.5),
                    ("WR", Some("wr2"), 2.0),
                    ("TE", Some("te2"), -6.12),
                    ("FLEX", Some("wr3"), 0.0),
                    ("K", Some("k2"), -2.0),
                    ("DEF", Some("DAL"), -3.0),
                ],
            ),
        ),
        (
            // The same starters on both sides: every rule ties, and so does
            // normal scoring.
            "mirror_full_tie",
            lineup(
                1,
                &[
                    ("QB", Some("qb1"), 18.2),
                    ("RB", Some("rb1"), 11.4),
                    ("FLEX", Some("te1"), 6.6),
                    ("DEF", Some("PHI"), 3.0),
                ],
            ),
            lineup(
                2,
                &[
                    ("QB", Some("qb1"), 18.2),
                    ("RB", Some("rb1"), 11.4),
                    ("FLEX", Some("te1"), 6.6),
                    ("DEF", Some("PHI"), 3.0),
                ],
            ),
        ),
        (
            // Different starters, same normal total.
            "equal_normal",
            lineup(1, &[("QB", Some("qb1"), 10.0), ("RB", Some("rb1"), 10.0)]),
            lineup(2, &[("QB", Some("qb2"), 10.0), ("RB", Some("rb2"), 10.0)]),
        ),
        (
            "flex_and_superflex",
            lineup(
                1,
                &[
                    ("QB", Some("qb1"), 18.5),
                    ("RB", Some("rb1"), 12.3),
                    ("WR", Some("wr1"), 7.7),
                    ("TE", Some("te1"), 4.4),
                    ("FLEX", Some("rb2"), 9.9),
                    ("SUPER_FLEX", Some("qb2"), 21.06),
                    ("K", Some("k1"), 8.0),
                    ("DEF", Some("PHI"), 5.0),
                ],
            ),
            lineup(
                2,
                &[
                    ("QB", Some("qb2"), 16.2),
                    ("RB", Some("rb2"), 11.0),
                    ("WR", Some("wr2"), 14.45),
                    ("TE", Some("te2"), 6.6),
                    ("FLEX", Some("wr3"), 0.0),
                    ("SUPER_FLEX", Some("qb1"), 19.94),
                    ("K", Some("k2"), 7.0),
                    ("DEF", Some("DAL"), -1.0),
                ],
            ),
        ),
        (
            // One slot each: slot battles go to total points.
            "slot_tie_total",
            lineup(1, &[("QB", Some("qb1"), 20.0), ("RB", Some("rb1"), 5.0)]),
            lineup(2, &[("QB", Some("qb2"), 10.0), ("RB", Some("rb2"), 30.0)]),
        ),
        (
            // One slot each and one tied, with equal totals: a full tie.
            "slot_full_tie",
            lineup(
                1,
                &[
                    ("QB", Some("qb1"), 20.0),
                    ("RB", Some("rb1"), 5.0),
                    ("WR", Some("wr1"), 7.0),
                ],
            ),
            lineup(
                2,
                &[
                    ("QB", Some("qb2"), 10.0),
                    ("RB", Some("rb2"), 15.0),
                    ("WR", Some("wr2"), 7.0),
                ],
            ),
        ),
        (
            "all_empty",
            lineup(
                1,
                &[("QB", None, 0.0), ("RB", None, 0.0), ("FLEX", None, 0.0)],
            ),
            lineup(
                2,
                &[
                    ("QB", Some("qb2"), 3.0),
                    ("RB", None, 0.0),
                    ("FLEX", Some("wr3"), 0.0),
                ],
            ),
        ),
        (
            // Equal top and bottom scorers: the first one in lineup order is picked.
            "equal_top_and_bottom",
            lineup(
                1,
                &[
                    ("QB", Some("qb1"), 15.0),
                    ("RB", Some("rb1"), 15.0),
                    ("WR", Some("wr1"), 3.0),
                    ("TE", Some("te1"), 3.0),
                    ("K", Some("k1"), 15.0),
                ],
            ),
            lineup(
                2,
                &[
                    ("QB", Some("qb2"), 15.0),
                    ("RB", Some("rb2"), 3.0),
                    ("WR", Some("wr2"), 15.0),
                    ("TE", Some("te2"), 3.0),
                ],
            ),
        ),
        (
            // Three-decimal bases, to pin down the 2-decimal rounding.
            "rounding",
            lineup(
                1,
                &[
                    ("QB", Some("qb1"), 12.345),
                    ("RB", Some("rb1"), 0.005),
                    ("WR", Some("wr1"), -0.005),
                    ("TE", Some("te1"), 1.115),
                    ("FLEX", Some("rb2"), 33.335),
                    ("DEF", Some("PHI"), -2.675),
                ],
            ),
            lineup(
                2,
                &[
                    ("QB", Some("qb2"), 12.355),
                    ("RB", Some("rb2"), 0.015),
                    ("WR", Some("wr2"), -0.015),
                    ("TE", Some("te2"), 1.125),
                    ("FLEX", Some("wr3"), 0.0),
                    ("DEF", Some("DAL"), -2.665),
                ],
            ),
        ),
        (
            // A player id the context doesn't know.
            "unknown_player",
            lineup(1, &[("QB", Some("ghost"), 7.5), ("RB", Some("rb1"), 4.0)]),
            lineup(2, &[("QB", Some("qb2"), 6.0), ("RB", Some("rb2"), 5.0)]),
        ),
        (
            // Slot Battles compares only the slots both lineups have.
            "uneven_lengths",
            lineup(
                1,
                &[
                    ("QB", Some("qb1"), 9.0),
                    ("RB", Some("rb1"), 9.0),
                    ("WR", Some("wr1"), 9.0),
                ],
            ),
            lineup(2, &[("QB", Some("qb2"), 10.0), ("RB", Some("rb2"), 10.0)]),
        ),
    ]
}

// ---- Vectors ---------------------------------------------------------------

#[derive(Debug, Serialize, Deserialize)]
struct Vector {
    name: String,
    draw: RuleDraw,
    a: Lineup,
    b: Lineup,
    ctx: WeekContext,
    expected: MatchupResult,
}

fn live_rules() -> Vec<RuleId> {
    RULES
        .iter()
        .filter(|r| r.liveness == Liveness::Live)
        .map(|r| r.id)
        .collect()
}

fn rule_name(rule: RuleId) -> String {
    serde_json::to_value(rule)
        .unwrap()
        .as_str()
        .unwrap()
        .to_string()
}

/// The default draw for a rule in the edge-case sweep.
fn default_draw(rule: RuleId) -> RuleDraw {
    let mut d = RuleDraw::new(rule);
    match rule {
        RuleId::Spotlight => d.spotlight = Some("QB".into()),
        RuleId::JerseyRoulette => d.parity = Some(Parity::Odd),
        _ => {}
    }
    d
}

/// Only what the two lineups reference: their players and those players'
/// games (and their opponents'). Raw stats are dropped: no live rule reads them.
fn trimmed_ctx(full: &WeekContext, a: &Lineup, b: &Lineup) -> WeekContext {
    let ids: BTreeSet<&String> = a
        .slots
        .iter()
        .chain(&b.slots)
        .filter_map(|s| s.player_id.as_ref())
        .collect();
    let players: HashMap<String, PlayerInfo> = ids
        .iter()
        .filter_map(|id| Some(((*id).clone(), full.players.get(*id)?.clone())))
        .collect();
    let games = players
        .values()
        .filter_map(|p| p.nfl_team.as_ref())
        .filter_map(|t| Some((t.clone(), full.games.get(t)?.clone())))
        .collect();
    WeekContext {
        week: full.week,
        players,
        stats: HashMap::new(),
        games,
        scoring: full.scoring.clone(),
        last_round: full.last_round,
    }
}

fn vector(name: String, draw: RuleDraw, a: &Lineup, b: &Lineup, full: &WeekContext) -> Vector {
    let ctx = trimmed_ctx(full, a, b);
    let expected = score_matchup(&draw, 1, a, b, &ctx);
    // Trimming must not change anything.
    assert_eq!(
        strip(serde_json::to_value(&expected).unwrap()),
        strip(serde_json::to_value(score_matchup(&draw, 1, a, b, full)).unwrap()),
        "{name}: the trimmed context scores differently"
    );
    Vector {
        name,
        draw,
        a: a.clone(),
        b: b.clone(),
        ctx,
        expected,
    }
}

fn build_vectors() -> Vec<Vector> {
    let full = ctx();
    let (a, b) = (team_a(), team_b());
    let mut out = Vec::new();

    for pos in ["QB", "RB", "WR", "TE", "K", "DEF"] {
        let mut d = RuleDraw::new(RuleId::Spotlight);
        d.spotlight = Some(pos.into());
        out.push(vector(format!("fixture/spotlight_{pos}"), d, &a, &b, &full));
    }
    for parity in [Parity::Odd, Parity::Even] {
        let mut d = RuleDraw::new(RuleId::JerseyRoulette);
        d.parity = Some(parity);
        let name = format!("fixture/jersey_roulette_{parity:?}").to_lowercase();
        out.push(vector(name, d, &a, &b, &full));
    }
    // 100: both under. 54: A busts. 50: both bust. 55: A exactly on target.
    for target in [100.0, 54.0, 50.0, 55.0] {
        let mut d = RuleDraw::new(RuleId::PriceIsRight);
        d.target = target;
        out.push(vector(
            format!("fixture/price_is_right_{target}"),
            d,
            &a,
            &b,
            &full,
        ));
    }
    // Spotlight without a second draw, and Jersey Roulette without one (odd).
    for rule in [RuleId::Spotlight, RuleId::JerseyRoulette] {
        out.push(vector(
            format!("fixture/{}_undrawn", rule_name(rule)),
            RuleDraw::new(rule),
            &a,
            &b,
            &full,
        ));
    }

    for (pair, a, b) in edge_pairs() {
        for rule in live_rules() {
            let name = format!("{pair}/{}", rule_name(rule));
            out.push(vector(name, default_draw(rule), &a, &b, &full));
        }
    }
    out
}

fn path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/weird_vectors.json")
}

/// Object keys sorted, so the committed file doesn't churn with HashMap order.
fn sorted(v: Value) -> Value {
    match v {
        Value::Object(map) => {
            let mut entries: Vec<(String, Value)> = map.into_iter().collect();
            entries.sort_by(|x, y| x.0.cmp(&y.0));
            Value::Object(
                entries
                    .into_iter()
                    .map(|(k, v)| (k, sorted(v)))
                    .collect::<Map<_, _>>(),
            )
        }
        Value::Array(items) => Value::Array(items.into_iter().map(sorted).collect()),
        other => other,
    }
}

/// Drop the free-text `note` and `summary` fields.
fn strip(v: Value) -> Value {
    match v {
        Value::Object(map) => Value::Object(
            map.into_iter()
                .filter(|(k, _)| k != "note" && k != "summary")
                .map(|(k, v)| (k, strip(v)))
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.into_iter().map(strip).collect()),
        other => other,
    }
}

#[test]
fn vectors_cover_every_live_rule_and_its_draws() {
    let vectors = build_vectors();
    let names: BTreeSet<&str> = vectors.iter().map(|v| v.name.as_str()).collect();
    assert_eq!(names.len(), vectors.len(), "vector names are unique");
    for rule in live_rules() {
        assert!(
            vectors.iter().any(|v| v.draw.rule == rule),
            "{rule:?} has no vector"
        );
    }
    for pos in ["QB", "RB", "WR", "TE", "K", "DEF"] {
        assert!(vectors
            .iter()
            .any(|v| v.draw.spotlight.as_deref() == Some(pos)));
    }
    for target in [100.0, 54.0, 50.0] {
        assert!(vectors
            .iter()
            .any(|v| v.draw.rule == RuleId::PriceIsRight && v.draw.target == target));
    }
    use ffpr::weird::engine::DecidedBy::*;
    for by in [Rule, SlotTotal, NormalScoring, Tie] {
        assert!(
            vectors.iter().any(|v| v.expected.decided_by == by),
            "no vector decided by {by:?}"
        );
    }
}

#[test]
fn engine_matches_the_committed_vectors() {
    let vectors = build_vectors();
    if std::env::var_os("UPDATE_WEIRD_VECTORS").is_some() {
        // One vector per line: compact, but still a readable diff.
        let lines: Vec<String> = vectors
            .iter()
            .map(|v| sorted(serde_json::to_value(v).unwrap()).to_string())
            .collect();
        std::fs::write(path(), format!("[\n{}\n]\n", lines.join(",\n"))).unwrap();
        return;
    }
    let text = std::fs::read_to_string(path())
        .expect("tests/fixtures/weird_vectors.json exists (UPDATE_WEIRD_VECTORS=1 writes it)");
    let committed: Vec<Vector> = serde_json::from_str(&text).expect("vectors parse");
    let built: BTreeSet<&str> = vectors.iter().map(|v| v.name.as_str()).collect();
    let stored: BTreeSet<&str> = committed.iter().map(|v| v.name.as_str()).collect();
    assert_eq!(
        built, stored,
        "the vector set changed; regenerate with UPDATE_WEIRD_VECTORS=1"
    );
    for v in &committed {
        let got = score_matchup(&v.draw, 1, &v.a, &v.b, &v.ctx);
        assert_eq!(
            strip(serde_json::to_value(&got).unwrap()),
            strip(serde_json::to_value(&v.expected).unwrap()),
            "{}: engine output differs from the committed vector",
            v.name
        );
    }
}
