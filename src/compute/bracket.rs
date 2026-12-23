//! The playoff matchups as they stand: Sleeper's bracket with scores, and the
//! pairings Sleeper hasn't filled in yet worked out from finished games.

use std::collections::BTreeMap;

use super::playoffs::Bracket;
use crate::models::{PlayoffGame, PlayoffRound, PlayoffSide, Playoffs};
use crate::raw::{RawBracketGame, RawBracketSource};

/// Playoff scores: week -> roster -> points.
pub type PlayoffScores = BTreeMap<i64, BTreeMap<i64, f64>>;

fn round_name(round: i64, rounds: i64) -> String {
    match rounds - round {
        0 => "Championship".to_string(),
        1 => "Semifinals".to_string(),
        2 => "Quarterfinals".to_string(),
        _ => format!("Round {round}"),
    }
}

/// What a still-empty side is waiting for ("Semifinal winner").
fn waiting_for(source: Option<&RawBracketSource>, games: &[PlayoffGame], rounds: i64) -> String {
    let (id, outcome) = match source {
        Some(RawBracketSource { w: Some(id), .. }) => (*id, "winner"),
        Some(RawBracketSource { l: Some(id), .. }) => (*id, "loser"),
        _ => return "To be decided".to_string(),
    };
    match games.iter().find(|g| g.id == id) {
        Some(g) => {
            let name = round_name(g.round, rounds);
            format!("{} {outcome}", name.trim_end_matches('s'))
        }
        None => "To be decided".to_string(),
    }
}

/// `seeds` are the playoff teams, best first; `current_week` is the NFL week
/// in progress (`None` once the season is over), so earlier weeks are final.
/// `None` when Sleeper has no bracket.
pub fn build_playoffs(
    raw: &[RawBracketGame],
    bracket: &Bracket,
    seeds: &[i64],
    scores: &PlayoffScores,
    current_week: Option<i64>,
) -> Option<Playoffs> {
    let mut raw: Vec<&RawBracketGame> = raw.iter().collect();
    raw.sort_by_key(|g| (g.r, g.m));
    let rounds = bracket.rounds.len() as i64;
    raw.retain(|g| (1..=rounds).contains(&g.r));
    if raw.is_empty() {
        return None;
    }
    // Standings seeds that don't match the teams Sleeper put in the bracket
    // (say, a commissioner changed it) can't be shown or re-seeded from.
    let in_bracket = |rid: &i64| raw.iter().any(|g| g.t1 == Some(*rid) || g.t2 == Some(*rid));
    let entrants = raw
        .iter()
        .flat_map(|g| [g.t1, g.t2])
        .flatten()
        .collect::<std::collections::BTreeSet<i64>>();
    let seeds = if entrants.len() == seeds.len() && seeds.iter().all(in_bracket) {
        seeds
    } else {
        &[]
    };
    let seed_of = |rid: i64| seeds.iter().position(|s| *s == rid).map(|i| i as i64 + 1);

    let mut games: Vec<PlayoffGame> = Vec::new();
    // Teams still playing for the title, best seed first.
    let mut alive: Vec<i64> = seeds.to_vec();
    for round in 1..=rounds {
        let in_round: Vec<&RawBracketGame> = raw.iter().filter(|g| g.r == round).copied().collect();
        let weeks = &bracket.rounds[round as usize - 1];
        let last_week = weeks.last().copied().unwrap_or(0);
        let previous_done = games.iter().all(|g| g.winner.is_some());
        let previous: Vec<PlayoffGame> = games.clone();

        for g in in_round {
            let title_game = g.p.is_none_or(|p| p == 1);
            let resolve = |team: Option<i64>, from: Option<&RawBracketSource>| {
                team.or_else(|| {
                    let from = from?;
                    let source = previous.iter().find(|p| Some(p.id) == from.w.or(from.l))?;
                    if from.w.is_some() {
                        source.winner
                    } else {
                        source.loser()
                    }
                })
            };
            let mut a = resolve(g.t1, g.t1_from.as_ref());
            let mut b = resolve(g.t2, g.t2_from.as_ref());
            if round > 1 && previous_done {
                if title_game && bracket.reseed {
                    // Best seed left plays the worst, and so on inwards.
                    let across = |rid: i64| {
                        let i = alive.iter().position(|r| *r == rid)?;
                        alive.get(alive.len() - 1 - i).copied()
                    };
                    match (a, b) {
                        (Some(x), None) => b = across(x),
                        (None, Some(x)) => a = across(x),
                        _ => {}
                    }
                } else if g.p.is_some() && a.is_none() && b.is_none() {
                    // A placement game whose teams Sleeper hasn't said yet is
                    // between the last round's two losers.
                    let losers: Vec<i64> = previous
                        .iter()
                        .filter(|p| p.round == round - 1 && p.place.is_none_or(|n| n == 1))
                        .filter_map(PlayoffGame::loser)
                        .collect();
                    if let [x, y] = losers[..] {
                        (a, b) = (Some(x), Some(y));
                    }
                }
            }

            let points = |rid: Option<i64>| -> Option<f64> {
                let rid = rid?;
                let week_points: Vec<f64> = weeks
                    .iter()
                    .filter_map(|w| scores.get(w)?.get(&rid).copied())
                    .collect();
                week_points
                    .iter()
                    .any(|p| *p > 0.0)
                    .then(|| week_points.iter().sum())
            };
            let (pa, pb) = (points(a), points(b));
            let over = current_week.is_none_or(|now| last_week < now);
            // Sleeper names the winner late (days after the games), so a
            // finished game is decided here; a tie goes to the better seed.
            let winner = g.w.or_else(|| match (a, b, pa, pb) {
                (Some(x), Some(y), Some(px), Some(py)) if over => {
                    let x_wins = px > py
                        || (px == py
                            && seed_of(x).unwrap_or(i64::MAX) <= seed_of(y).unwrap_or(i64::MAX));
                    Some(if x_wins { x } else { y })
                }
                _ => None,
            });
            let side = |rid: Option<i64>, points, from: Option<&RawBracketSource>| PlayoffSide {
                roster_id: rid,
                seed: rid.and_then(seed_of),
                points,
                waiting_for: match rid {
                    Some(_) => None,
                    None => Some(waiting_for(from, &previous, rounds)),
                },
            };
            games.push(PlayoffGame {
                id: g.m,
                round,
                place: g.p,
                sides: [
                    side(a, pa, g.t1_from.as_ref()),
                    side(b, pb, g.t2_from.as_ref()),
                ],
                winner,
                unconfirmed: a.is_some() && b.is_some() && (g.t1.is_none() || g.t2.is_none()),
            });
        }
        alive.retain(|rid| {
            !games
                .iter()
                .any(|g| g.round == round && g.place.is_none() && g.loser() == Some(*rid))
        });
    }

    let champion = games
        .iter()
        .find(|g| g.round == rounds && g.place.is_none_or(|p| p == 1))
        .and_then(|g| g.winner);
    let first_round: Vec<i64> = games
        .iter()
        .filter(|g| g.round == 1)
        .flat_map(|g| g.sides.iter().filter_map(|s| s.roster_id))
        .collect();
    let out: Vec<PlayoffRound> = (1..=rounds)
        .map(|round| PlayoffRound {
            name: round_name(round, rounds),
            weeks: bracket.rounds[round as usize - 1].clone(),
            byes: if round == 1 {
                let no_game = |rid: &&i64| !first_round.contains(rid);
                seeds.iter().filter(no_game).copied().collect()
            } else {
                Vec::new()
            },
            games: games.iter().filter(|g| g.round == round).cloned().collect(),
        })
        .collect();
    let current = out
        .iter()
        .position(|r| r.games.iter().any(|g| g.winner.is_none()))
        .unwrap_or(out.len() - 1);
    Some(Playoffs {
        rounds: out,
        current,
        champion,
    })
}
