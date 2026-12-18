//! The Weird Rules tab: page contexts built from the locked state (results
//! never recomputed) plus the current draw's preview and live-scoreboard
//! payload.

use std::collections::{BTreeMap, HashMap};

use minijinja::Value;
use serde::Serialize;

use super::context::Ctx;
use crate::compute::playoffs::playoff_byes;
use crate::models::Team;
use crate::raw::RawRoster;
use crate::weird::data::Kickoff;
use crate::weird::draw::Format;
use crate::weird::engine::{
    preview, round2, DecidedBy, PlayerInfo, Scoring, TeamGame, NON_STARTER_SLOTS,
};
use crate::weird::rules::{info, RuleId, RuleInfo, RULES};
use crate::weird::state::{LockedWeek, SeasonState};

/// Everything the tab is built from.
pub struct WeirdSite {
    pub state: SeasonState,
    pub league_id: String,
    pub league_name: String,
    pub teams: BTreeMap<i64, Team>,
    pub rosters: Vec<RawRoster>,
    pub roster_positions: Vec<String>,
    pub playoff_week_start: i64,
    pub playoff_teams: i64,
    pub scoring: Scoring,
    pub last_round: i64,
    pub games: BTreeMap<i64, HashMap<String, TeamGame>>,
    pub kickoffs: BTreeMap<i64, Vec<Kickoff>>,
}

fn ser<T: Serialize>(value: &T) -> Value {
    Value::from_serialize(value)
}

pub fn week_path(week: i64) -> String {
    format!("weird/week-{week}.html")
}

/// Every page of the tab: (path, template, context).
pub fn pages(site: &WeirdSite) -> Vec<(String, &'static str, Ctx)> {
    let mut out = vec![
        (
            "weird/index.html".to_string(),
            "weird_index.html",
            this_week(site),
        ),
        (
            "weird/standings.html".to_string(),
            "weird_standings.html",
            standings(site),
        ),
        (
            "weird/history.html".to_string(),
            "weird_history.html",
            history(site),
        ),
        (
            "weird/commish.html".to_string(),
            "weird_commish.html",
            commish(site),
        ),
    ];
    for locked in &site.state.locked {
        out.push((
            week_path(locked.week),
            "weird_week.html",
            week_page(site, locked),
        ));
    }
    out
}

fn base(site: &WeirdSite, page: &str) -> Ctx {
    BTreeMap::from([
        ("weird_page", Value::from(page)),
        ("wteams", ser(&site.teams)),
        ("weird_league_name", Value::from(site.league_name.as_str())),
        ("rules", ser(&RULES.to_vec())),
    ])
}

#[derive(Serialize)]
struct PreviewPlayer {
    name: String,
    position: String,
    nfl_team: String,
    mult: Option<f64>,
    note: String,
    /// "good" (boosted), "bad" (cut or zeroed), "" (neither).
    tone: &'static str,
}

#[derive(Serialize)]
struct PreviewTeam {
    roster_id: i64,
    players: Vec<PreviewPlayer>,
}

fn position_order(pos: &str) -> usize {
    ["QB", "RB", "WR", "TE", "K", "DEF"]
        .iter()
        .position(|p| *p == pos)
        .unwrap_or(6)
}

#[derive(Serialize)]
struct LivePayload<'a> {
    league_id: &'a str,
    week: i64,
    draw: &'a crate::weird::engine::RuleDraw,
    format: Format,
    rule: &'a RuleInfo,
    locked: bool,
    slots: Vec<&'a String>,
    players: &'a BTreeMap<String, PlayerInfo>,
    games: HashMap<String, TeamGame>,
    scoring: &'a Scoring,
    last_round: i64,
    kickoffs: Vec<i64>,
    teams: BTreeMap<i64, &'a str>,
}

fn this_week(site: &WeirdSite) -> Ctx {
    let mut ctx = base(site, "index");
    let Some(cur) = site.state.draws.last() else {
        return ctx;
    };
    let week = cur.draw.week;
    let draw = &cur.draw.draw;
    let games = site.games.get(&week).cloned().unwrap_or_default();

    let mut preview_teams = Vec::new();
    let mut rosters: Vec<&RawRoster> = site.rosters.iter().collect();
    rosters.sort_by_key(|r| site.teams.get(&r.roster_id).map(|t| t.name.to_lowercase()));
    for r in rosters {
        let mut players: Vec<PreviewPlayer> = r
            .players
            .iter()
            .filter_map(|pid| cur.players.get(pid))
            .map(|p| {
                let game = p.nfl_team.as_ref().and_then(|t| games.get(t));
                let (mult, note) = preview(draw, p, game, site.last_round);
                let tone = match mult {
                    Some(m) if m > 1.0 => "good",
                    Some(m) if m < 1.0 => "bad",
                    _ => "",
                };
                PreviewPlayer {
                    name: p.name.clone(),
                    position: p.position.clone(),
                    nfl_team: p.nfl_team.clone().unwrap_or_else(|| "FA".into()),
                    mult,
                    note,
                    tone,
                }
            })
            .collect();
        players.sort_by(|a, b| {
            position_order(&a.position)
                .cmp(&position_order(&b.position))
                .then(b.mult.unwrap_or(1.0).total_cmp(&a.mult.unwrap_or(1.0)))
                .then(a.name.cmp(&b.name))
        });
        preview_teams.push(PreviewTeam {
            roster_id: r.roster_id,
            players,
        });
    }

    let payload = LivePayload {
        league_id: &site.league_id,
        week,
        draw,
        format: cur.draw.format,
        rule: info(draw.rule),
        locked: site.state.locked_week(week).is_some(),
        slots: site
            .roster_positions
            .iter()
            .filter(|p| !NON_STARTER_SLOTS.contains(&p.as_str()))
            .collect(),
        players: &cur.players,
        games,
        scoring: &site.scoring,
        last_round: site.last_round,
        kickoffs: site
            .kickoffs
            .get(&week)
            .map(|k| k.iter().map(|k| k.utc).collect())
            .unwrap_or_default(),
        teams: site
            .teams
            .iter()
            .map(|(rid, t)| (*rid, t.name.as_str()))
            .collect(),
    };
    // Inside a <script> element: "</" must not appear literally.
    let live_json = serde_json::to_string(&payload)
        .unwrap_or_default()
        .replace("</", "<\\/");

    ctx.insert("week", Value::from(week));
    ctx.insert("rule", ser(info(draw.rule)));
    ctx.insert("draw", ser(draw));
    ctx.insert("format", ser(&cur.draw.format));
    ctx.insert("drawn_at", Value::from(cur.drawn_at.as_str()));
    ctx.insert("is_playoffs", Value::from(week >= site.playoff_week_start));
    ctx.insert(
        "locked",
        Value::from(site.state.locked_week(week).is_some()),
    );
    ctx.insert("final_url", Value::from(week_path(week)));
    ctx.insert("preview", ser(&preview_teams));
    ctx.insert("live_json", Value::from_safe_string(live_json));
    ctx
}

#[derive(Serialize, Default, Clone)]
struct StandingRow {
    roster_id: i64,
    wins: i64,
    losses: i64,
    ties: i64,
    record: String,
    win_pct: f64,
    pf: f64,
    pa: f64,
    seed: Option<i64>,
    bye: bool,
}

fn standing_rows(site: &WeirdSite) -> Vec<StandingRow> {
    let mut rows: BTreeMap<i64, StandingRow> = site
        .teams
        .keys()
        .map(|rid| {
            (
                *rid,
                StandingRow {
                    roster_id: *rid,
                    ..Default::default()
                },
            )
        })
        .collect();
    for wk in site.state.locked.iter().filter(|l| l.regular_season) {
        for m in &wk.matchups {
            let [a, b] = &m.teams;
            for (me, them) in [(a, b), (b, a)] {
                let row = rows.entry(me.roster_id).or_insert_with(|| StandingRow {
                    roster_id: me.roster_id,
                    ..Default::default()
                });
                row.pf += me.normal;
                row.pa += them.normal;
                match m.winner {
                    Some(w) if w == me.roster_id => row.wins += 1,
                    Some(_) => row.losses += 1,
                    None => row.ties += 1,
                }
            }
        }
        for t in &wk.unpaired {
            if let Some(row) = rows.get_mut(&t.roster_id) {
                row.pf += t.normal;
            }
        }
    }
    let mut out: Vec<StandingRow> = rows.into_values().collect();
    for r in &mut out {
        let games = (r.wins + r.losses + r.ties) as f64;
        r.win_pct = if games > 0.0 {
            (r.wins as f64 + 0.5 * r.ties as f64) / games
        } else {
            0.0
        };
        r.pf = round2(r.pf);
        r.pa = round2(r.pa);
        r.record = if r.ties > 0 {
            format!("{}-{}-{}", r.wins, r.losses, r.ties)
        } else {
            format!("{}-{}", r.wins, r.losses)
        };
    }
    // Rule-week record, then normal-scoring points for.
    out.sort_by(|a, b| {
        b.win_pct
            .total_cmp(&a.win_pct)
            .then(b.pf.total_cmp(&a.pf))
            .then(a.roster_id.cmp(&b.roster_id))
    });
    let byes = playoff_byes(site.playoff_teams);
    for (i, r) in out.iter_mut().enumerate() {
        let seed = i as i64 + 1;
        if seed <= site.playoff_teams {
            r.seed = Some(seed);
            r.bye = seed <= byes;
        }
    }
    out
}

fn standings(site: &WeirdSite) -> Ctx {
    let mut ctx = base(site, "standings");
    let weeks = site
        .state
        .locked
        .iter()
        .filter(|l| l.regular_season)
        .count();
    ctx.insert("rows", ser(&standing_rows(site)));
    ctx.insert("weeks_played", Value::from(weeks));
    ctx.insert("regular_weeks", Value::from(site.playoff_week_start - 1));
    ctx.insert("playoff_teams", Value::from(site.playoff_teams));
    ctx.insert("byes", Value::from(playoff_byes(site.playoff_teams)));
    ctx
}

#[derive(Serialize)]
struct ResultLine {
    a: i64,
    b: i64,
    score_a: f64,
    score_b: f64,
    normal_a: f64,
    normal_b: f64,
    winner: Option<i64>,
    decided_by: DecidedBy,
    export_a: f64,
    export_b: f64,
}

fn result_lines(locked: &LockedWeek) -> Vec<ResultLine> {
    locked
        .matchups
        .iter()
        .map(|m| ResultLine {
            a: m.teams[0].roster_id,
            b: m.teams[1].roster_id,
            score_a: m.teams[0].score,
            score_b: m.teams[1].score,
            normal_a: m.teams[0].normal,
            normal_b: m.teams[1].normal,
            winner: m.winner,
            decided_by: m.decided_by,
            export_a: m.export[0],
            export_b: m.export[1],
        })
        .collect()
}

#[derive(Serialize)]
struct HistoryWeek<'a> {
    week: i64,
    rule: &'a RuleInfo,
    draw: &'a crate::weird::engine::RuleDraw,
    format: Format,
    drawn_at: &'a str,
    locked_at: Option<&'a str>,
    playoffs: bool,
    results: Vec<ResultLine>,
    ffa: Vec<crate::weird::engine::FfaRow>,
    log: &'a [crate::weird::draw::DrawLogEntry],
    url: Option<String>,
}

#[derive(Serialize)]
struct RuleStatus<'a> {
    rule: &'a RuleInfo,
    weeks: Vec<i64>,
}

fn history(site: &WeirdSite) -> Ctx {
    let mut ctx = base(site, "history");
    let weeks: Vec<HistoryWeek> = site
        .state
        .draws
        .iter()
        .rev()
        .map(|d| {
            let locked = site.state.locked_week(d.draw.week);
            HistoryWeek {
                week: d.draw.week,
                rule: info(d.draw.draw.rule),
                draw: &d.draw.draw,
                format: d.draw.format,
                drawn_at: &d.drawn_at,
                locked_at: locked.map(|l| l.locked_at.as_str()),
                playoffs: d.draw.week >= site.playoff_week_start,
                results: locked.map(result_lines).unwrap_or_default(),
                ffa: locked.map(|l| l.ffa.clone()).unwrap_or_default(),
                log: &d.draw.log,
                url: locked.map(|l| week_path(l.week)),
            }
        })
        .collect();
    let statuses: Vec<RuleStatus> = RULES
        .iter()
        .map(|r| RuleStatus {
            rule: r,
            weeks: site
                .state
                .draws
                .iter()
                .filter(|d| d.draw.draw.rule == r.id)
                .map(|d| d.draw.week)
                .collect(),
        })
        .collect();
    ctx.insert("weeks", ser(&weeks));
    ctx.insert("statuses", ser(&statuses));
    ctx.insert("seed_sha256", Value::from(site.state.seed_sha256.as_str()));
    ctx
}

fn commish(site: &WeirdSite) -> Ctx {
    let mut ctx = base(site, "commish");
    #[derive(Serialize)]
    struct ExportWeek<'a> {
        week: i64,
        rule: &'a RuleInfo,
        format: Format,
        results: Vec<ResultLine>,
        how: &'static str,
    }
    let weeks: Vec<ExportWeek> = site
        .state
        .locked
        .iter()
        .rev()
        .map(|l| ExportWeek {
            week: l.week,
            rule: info(l.rule.rule),
            format: l.format,
            results: result_lines(l),
            how: match l.rule.rule {
                RuleId::OppositeDay => "1000 minus the rule score, so the lower score wins in Sleeper",
                RuleId::SlotBattles => "slots won",
                RuleId::PriceIsRight => "1000 minus the distance under the target; teams over it get 500 minus how far over",
                _ => "the rule score",
            },
        })
        .collect();
    ctx.insert("weeks", ser(&weeks));
    ctx
}

fn week_page(site: &WeirdSite, locked: &LockedWeek) -> Ctx {
    let mut ctx = base(site, "week");
    let drawn = site.state.draw_for(locked.week);
    ctx.insert("week", Value::from(locked.week));
    ctx.insert("rule", ser(info(locked.rule.rule)));
    ctx.insert("draw", ser(&locked.rule));
    ctx.insert("format", ser(&locked.format));
    ctx.insert("locked_at", Value::from(locked.locked_at.as_str()));
    ctx.insert(
        "drawn_at",
        Value::from(drawn.map_or("", |d| d.drawn_at.as_str())),
    );
    ctx.insert("matchups", ser(&locked.matchups));
    ctx.insert("unpaired", ser(&locked.unpaired));
    ctx.insert("ffa", ser(&locked.ffa));
    let weeks: Vec<i64> = site.state.locked.iter().map(|l| l.week).collect();
    let i = weeks.iter().position(|w| *w == locked.week).unwrap_or(0);
    ctx.insert("prev_week", ser(&i.checked_sub(1).map(|j| weeks[j])));
    ctx.insert("next_week", ser(&weeks.get(i + 1)));
    ctx
}
