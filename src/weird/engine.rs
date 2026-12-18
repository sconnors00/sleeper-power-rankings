//! The weird-rule scoring engine: pure functions. Lineups, base points, raw
//! stats, the NFL schedule and player metadata go in; rule-adjusted scores,
//! a per-player breakdown, winners and commissioner export values come out.
//!
//! Conventions (shared by every rule):
//! * Base points are the league's normal Sleeper scoring.
//! * K and DEF score their base points in stat-only weeks (rules that need raw
//!   stats); every other rule applies to them.
//! * When a rule can't separate two teams, whoever has more normal points wins;
//!   if that's level too, it's a tie.

use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap, HashSet};

use serde::{Deserialize, Serialize};

use super::rules::{info as rule_info, scrabble_name, scrabble_value, RuleId};

/// Lineup slots that are not starters.
pub const NON_STARTER_SLOTS: [&str; 3] = ["BN", "IR", "TAXI"];

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PlayerInfo {
    pub name: String,
    pub last_name: String,
    /// QB, RB, WR, TE, K or DEF.
    pub position: String,
    /// The player's NFL team that week (Sleeper abbreviations, `LAR` for the Rams).
    pub nfl_team: Option<String>,
    pub number: Option<i64>,
    pub years_exp: Option<i64>,
    /// Draft round, or `None` for an undrafted (waiver) player.
    pub draft_round: Option<i64>,
}

impl PlayerInfo {
    pub fn is_kdef(&self) -> bool {
        matches!(self.position.as_str(), "K" | "DEF")
    }
}

/// One starting slot, in lineup order.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Slot {
    /// Sleeper's slot name: QB, RB, WR, TE, FLEX, SUPER_FLEX, K, DEF...
    pub slot: String,
    /// `None` for an empty slot.
    pub player_id: Option<String>,
    /// Normal league scoring for this slot (0 when empty).
    pub base: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Lineup {
    pub roster_id: i64,
    pub matchup_id: Option<i64>,
    pub slots: Vec<Slot>,
}

impl Lineup {
    pub fn normal_total(&self) -> f64 {
        self.slots.iter().map(|s| s.base).sum()
    }
}

/// One player's raw counting stats for the week (nflverse).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RawStats {
    pub completions: f64,
    pub pass_yds: f64,
    pub pass_td: f64,
    pub pass_int: f64,
    pub pass_fd: f64,
    pub pass_2pt: f64,
    pub carries: f64,
    pub rush_yds: f64,
    pub rush_td: f64,
    pub rush_fd: f64,
    pub rush_2pt: f64,
    pub receptions: f64,
    pub rec_yds: f64,
    pub rec_td: f64,
    pub rec_fd: f64,
    pub rec_2pt: f64,
    pub fumbles_lost: f64,
    /// Return and other special-teams touchdowns.
    pub st_td: f64,
    /// Fumble-recovery touchdowns.
    pub fum_rec_td: f64,
}

impl RawStats {
    pub fn touchdowns(&self) -> f64 {
        self.pass_td + self.rush_td + self.rec_td + self.st_td + self.fum_rec_td
    }
}

/// A team's game that week. Absent from the map = bye.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TeamGame {
    pub opponent: String,
    /// The NFL-designated home team (also at neutral sites).
    pub home: bool,
    pub points_for: Option<i64>,
    pub points_against: Option<i64>,
    /// Thursday/Friday/Saturday/Christmas, Sunday night or Monday night.
    pub standalone: bool,
    pub division: bool,
}

impl TeamGame {
    /// `Some(Ordering::Greater)` for a win; `None` until there's a final score.
    pub fn result(&self) -> Option<Ordering> {
        Some(self.points_for?.cmp(&self.points_against?))
    }
}

/// League scoring settings (`scoring_settings`), by Sleeper key.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Scoring(pub HashMap<String, f64>);

impl Scoring {
    pub fn get(&self, key: &str) -> f64 {
        self.0.get(key).copied().unwrap_or(0.0)
    }
}

/// Everything about the week that isn't a lineup.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct WeekContext {
    pub week: i64,
    pub players: HashMap<String, PlayerInfo>,
    /// Sleeper player id -> raw stats. Missing = didn't play (counts as 0).
    pub stats: HashMap<String, RawStats>,
    /// NFL team -> its game. Missing = bye.
    pub games: HashMap<String, TeamGame>,
    pub scoring: Scoring,
    /// The round undrafted players count as (the draft's last round).
    pub last_round: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Parity {
    Odd,
    Even,
}

/// The rule in force, with its second draw and settings.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RuleDraw {
    pub rule: RuleId,
    /// Spotlight: the position that scores x3.
    pub spotlight: Option<String>,
    /// Jersey Roulette: which numbers score.
    pub parity: Option<Parity>,
    /// The Price Is Right target.
    pub target: f64,
}

impl RuleDraw {
    pub fn new(rule: RuleId) -> Self {
        RuleDraw {
            rule,
            spotlight: None,
            parity: None,
            target: 100.0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlayerLine {
    pub slot: String,
    pub player_id: Option<String>,
    pub name: String,
    pub position: String,
    pub nfl_team: Option<String>,
    pub base: f64,
    /// This slot's contribution under the rule, before any team-level step
    /// (Highlander, Weakest Link, Robin Hood) picks which lines count.
    pub points: f64,
    /// How `points` was worked out, for the breakdown.
    pub note: String,
    /// False when a team-level step left this line out of the score.
    pub counts: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TeamResult {
    pub roster_id: i64,
    pub lines: Vec<PlayerLine>,
    /// The rule score (Slot Battles: slots won).
    pub score: f64,
    /// Normal scoring, the universal tiebreaker.
    pub normal: f64,
    /// One-line explanation of the team score.
    pub summary: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DecidedBy {
    Rule,
    /// Slot Battles: equal slots, more total points.
    SlotTotal,
    /// The rule tied; normal scoring decided it.
    NormalScoring,
    Tie,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MatchupResult {
    pub matchup_id: i64,
    pub teams: [TeamResult; 2],
    /// `None` for a tie.
    pub winner: Option<i64>,
    pub decided_by: DecidedBy,
    /// What to enter in Sleeper's commissioner score editor, per team, so
    /// Sleeper's winner matches.
    pub export: [f64; 2],
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FfaRow {
    pub roster_id: i64,
    pub rank: i64,
    pub score: f64,
    pub normal: f64,
}

/// Score every matchup in a week. Lineups without a matchup id or opponent
/// are scored alone (no winner).
pub fn score_week(
    draw: &RuleDraw,
    lineups: &[Lineup],
    ctx: &WeekContext,
) -> (Vec<MatchupResult>, Vec<TeamResult>) {
    let mut by_matchup: BTreeMap<i64, Vec<&Lineup>> = BTreeMap::new();
    let mut alone = Vec::new();
    for lineup in lineups {
        match lineup.matchup_id {
            Some(id) => by_matchup.entry(id).or_default().push(lineup),
            None => alone.push(score_team(draw, lineup, None, ctx)),
        }
    }
    let mut matchups = Vec::new();
    for (id, pair) in by_matchup {
        if let [a, b] = pair[..] {
            matchups.push(score_matchup(draw, id, a, b, ctx));
        } else {
            alone.extend(pair.into_iter().map(|l| score_team(draw, l, None, ctx)));
        }
    }
    (matchups, alone)
}

pub fn score_matchup(
    draw: &RuleDraw,
    matchup_id: i64,
    a: &Lineup,
    b: &Lineup,
    ctx: &WeekContext,
) -> MatchupResult {
    let ta = score_team(draw, a, Some(b), ctx);
    let tb = score_team(draw, b, Some(a), ctx);
    let (ord, decided_by) = compare(draw, &ta, &tb);
    let winner = match ord {
        Ordering::Greater => Some(ta.roster_id),
        Ordering::Less => Some(tb.roster_id),
        Ordering::Equal => None,
    };
    let export = export_values(draw, &ta, &tb, ord);
    MatchupResult {
        matchup_id,
        teams: [ta, tb],
        winner,
        decided_by,
        export,
    }
}

/// Rank every team against every other (the Chaos Bowl free-for-all). Ties
/// (after the normal-scoring tiebreaker) share a rank.
pub fn rank_free_for_all(draw: &RuleDraw, teams: &[TeamResult]) -> Vec<FfaRow> {
    let mut order: Vec<&TeamResult> = teams.iter().collect();
    order.sort_by(|x, y| compare(draw, y, x).0.then(x.roster_id.cmp(&y.roster_id)));
    let mut rows: Vec<FfaRow> = Vec::new();
    for (i, team) in order.iter().enumerate() {
        let rank = match rows.last() {
            Some(prev) if compare(draw, order[i - 1], team).0 == Ordering::Equal => prev.rank,
            _ => i as i64 + 1,
        };
        rows.push(FfaRow {
            roster_id: team.roster_id,
            rank,
            score: team.score,
            normal: team.normal,
        });
    }
    rows
}

/// Who wins: `Greater` means `a`.
pub fn compare(draw: &RuleDraw, a: &TeamResult, b: &TeamResult) -> (Ordering, DecidedBy) {
    let rule = match draw.rule {
        RuleId::OppositeDay => cmp_f(b.score, a.score),
        RuleId::PriceIsRight => {
            let (ba, bb) = (a.score > draw.target, b.score > draw.target);
            match (ba, bb) {
                (false, true) => Ordering::Greater,
                (true, false) => Ordering::Less,
                (false, false) => cmp_f(a.score, b.score),
                (true, true) => cmp_f(b.score, a.score),
            }
        }
        _ => cmp_f(a.score, b.score),
    };
    if rule != Ordering::Equal {
        return (rule, DecidedBy::Rule);
    }
    let normal = cmp_f(a.normal, b.normal);
    let by = match (normal, draw.rule) {
        (Ordering::Equal, _) => DecidedBy::Tie,
        (_, RuleId::SlotBattles) => DecidedBy::SlotTotal,
        _ => DecidedBy::NormalScoring,
    };
    (normal, by)
}

/// Scores compare at Sleeper's precision (2 decimals), so float noise never
/// decides a game.
fn cmp_f(a: f64, b: f64) -> Ordering {
    round2(a).total_cmp(&round2(b))
}

pub fn round2(x: f64) -> f64 {
    let r = (x * 100.0).round() / 100.0;
    if r == 0.0 {
        0.0
    } else {
        r
    }
}

/// Values for Sleeper's commissioner score editor. Sleeper's winner is the
/// higher value, so rules where lower wins are inverted and Slot Battles uses
/// slots won. When the rule's own numbers can't show who won (a tie broken by
/// normal scoring), the winner gets 0.01 more than the loser.
fn export_values(draw: &RuleDraw, a: &TeamResult, b: &TeamResult, ord: Ordering) -> [f64; 2] {
    let raw = |t: &TeamResult| match draw.rule {
        RuleId::OppositeDay => 1000.0 - t.score,
        RuleId::PriceIsRight if t.score <= draw.target => 1000.0 - (draw.target - t.score),
        RuleId::PriceIsRight => 500.0 - (t.score - draw.target),
        _ => t.score,
    };
    let (mut va, mut vb) = (round2(raw(a)), round2(raw(b)));
    match ord {
        Ordering::Greater if va <= vb => va = round2(vb + 0.01),
        Ordering::Less if vb <= va => vb = round2(va + 0.01),
        Ordering::Equal => vb = va,
        _ => {}
    }
    [va, vb]
}

/// Score one team. `opponent` is needed by Robin Hood, Slot Battles and
/// Mutually Assured Destruction; without one those rules score the team alone.
pub fn score_team(
    draw: &RuleDraw,
    lineup: &Lineup,
    opponent: Option<&Lineup>,
    ctx: &WeekContext,
) -> TeamResult {
    let normal = lineup.normal_total();
    let mad_teams = match (draw.rule, opponent) {
        (RuleId::MutuallyAssuredDestruction, Some(opp)) => shared_nfl_teams(lineup, opp, ctx),
        _ => HashSet::new(),
    };
    let mut lines: Vec<PlayerLine> = lineup
        .slots
        .iter()
        .map(|slot| player_line(draw, slot, ctx, &mad_teams))
        .collect();
    let total =
        |lines: &[PlayerLine]| -> f64 { lines.iter().filter(|l| l.counts).map(|l| l.points).sum() };

    let (score, summary) = match draw.rule {
        RuleId::Highlander => {
            let best = top_index(&lines, |l| l.player_id.is_some());
            for (i, line) in lines.iter_mut().enumerate() {
                line.counts = Some(i) == best;
            }
            let score = best.map_or(0.0, |i| lines[i].points);
            let who = best.map_or("no starters".to_string(), |i| lines[i].name.clone());
            (score, format!("Top starter only: {who}"))
        }
        RuleId::WeakestLink => {
            let worst = lines
                .iter()
                .enumerate()
                .filter(|(_, l)| !is_kdef_line(l))
                .min_by(|(_, x), (_, y)| x.points.total_cmp(&y.points))
                .map(|(i, _)| i);
            for (i, line) in lines.iter_mut().enumerate() {
                line.counts = Some(i) == worst;
            }
            let score = worst.map_or(0.0, |i| lines[i].points);
            let who = worst.map_or("no starters".to_string(), |i| {
                let l = &lines[i];
                if l.player_id.is_some() {
                    l.name.clone()
                } else {
                    format!("empty {} slot", l.slot)
                }
            });
            (score, format!("Lowest non-K/DEF starter: {who}"))
        }
        RuleId::RobinHood => {
            let own_top = top_index(&lines, |l| l.player_id.is_some());
            if let Some(i) = own_top {
                lines[i].counts = false;
                lines[i].note = format!("{:.2} given to the opponent", lines[i].base);
            }
            let given = own_top.map_or(0.0, |i| lines[i].points);
            let received = opponent.map_or(0.0, |opp| {
                let opp_lines: Vec<PlayerLine> = opp
                    .slots
                    .iter()
                    .map(|s| player_line(draw, s, ctx, &HashSet::new()))
                    .collect();
                top_index(&opp_lines, |l| l.player_id.is_some())
                    .map_or(0.0, |i| opp_lines[i].points)
            });
            let score = total(&lines) + received;
            (
                score,
                format!("{:.2} without own top starter ({given:.2}) + {received:.2} from the opponent's", score - received),
            )
        }
        RuleId::SlotBattles => match opponent {
            Some(opp) => {
                let mut won = 0.0;
                for (line, theirs) in lines.iter_mut().zip(&opp.slots) {
                    let ord = cmp_f(line.base, theirs.base);
                    line.note = match ord {
                        Ordering::Greater => {
                            won += 1.0;
                            format!(
                                "won the {} slot ({:.2} vs {:.2})",
                                line.slot, line.base, theirs.base
                            )
                        }
                        Ordering::Less => format!(
                            "lost the {} slot ({:.2} vs {:.2})",
                            line.slot, line.base, theirs.base
                        ),
                        Ordering::Equal => {
                            format!("tied the {} slot ({:.2})", line.slot, line.base)
                        }
                    };
                }
                (
                    won,
                    format!("{won} slots won; {normal:.2} total points break a tie"),
                )
            }
            None => (0.0, "No opponent".to_string()),
        },
        RuleId::PriceIsRight => {
            let score = total(&lines);
            let note = if score > draw.target {
                format!("Over {} by {:.2}", draw.target, score - draw.target)
            } else {
                format!("{:.2} under {}", draw.target - score, draw.target)
            };
            (score, note)
        }
        _ => (total(&lines), String::new()),
    };
    TeamResult {
        roster_id: lineup.roster_id,
        lines,
        score: round2(score),
        normal: round2(normal),
        summary,
    }
}

fn is_kdef_line(line: &PlayerLine) -> bool {
    matches!(line.position.as_str(), "K" | "DEF") || matches!(line.slot.as_str(), "K" | "DEF")
}

/// The highest-scoring line among those `keep` accepts (first one on a tie).
fn top_index(lines: &[PlayerLine], keep: impl Fn(&PlayerLine) -> bool) -> Option<usize> {
    let mut best: Option<usize> = None;
    for (i, line) in lines.iter().enumerate().filter(|(_, l)| keep(l)) {
        if best.is_none_or(|b| line.points > lines[b].points) {
            best = Some(i);
        }
    }
    best
}

/// NFL teams with at least one starter in both lineups.
pub fn shared_nfl_teams(a: &Lineup, b: &Lineup, ctx: &WeekContext) -> HashSet<String> {
    let teams = |l: &Lineup| -> HashSet<String> {
        l.slots
            .iter()
            .filter_map(|s| s.player_id.as_ref())
            .filter_map(|pid| ctx.players.get(pid)?.nfl_team.clone())
            .collect()
    };
    teams(a).intersection(&teams(b)).cloned().collect()
}

fn player_line(
    draw: &RuleDraw,
    slot: &Slot,
    ctx: &WeekContext,
    mad_teams: &HashSet<String>,
) -> PlayerLine {
    let unknown = PlayerInfo::default();
    let info = slot
        .player_id
        .as_ref()
        .and_then(|pid| ctx.players.get(pid))
        .unwrap_or(&unknown);
    let mut line = PlayerLine {
        slot: slot.slot.clone(),
        player_id: slot.player_id.clone(),
        name: match &slot.player_id {
            Some(pid) if info.name.is_empty() => pid.clone(),
            Some(_) => info.name.clone(),
            None => "Empty".to_string(),
        },
        position: info.position.clone(),
        nfl_team: info.nfl_team.clone(),
        base: slot.base,
        points: 0.0,
        note: String::new(),
        counts: true,
    };
    let (points, note) = match slot.player_id {
        None => empty_slot(draw),
        Some(ref pid) => rule_points(draw, slot, pid, info, ctx, mad_teams),
    };
    line.points = round2(points);
    line.note = note;
    line
}

fn empty_slot(draw: &RuleDraw) -> (f64, String) {
    match draw.rule {
        RuleId::OppositeDay => (25.0, "empty slot counts as 25".to_string()),
        _ => (0.0, "empty slot".to_string()),
    }
}

fn times(base: f64, mult: f64, why: &str) -> (f64, String) {
    (base * mult, format!("{base:.2} x {} ({why})", round2(mult)))
}

fn rule_points(
    draw: &RuleDraw,
    slot: &Slot,
    pid: &str,
    info: &PlayerInfo,
    ctx: &WeekContext,
    mad_teams: &HashSet<String>,
) -> (f64, String) {
    let base = slot.base;
    let game = info.nfl_team.as_ref().and_then(|t| ctx.games.get(t));
    let bye = || (0.0, "no game (bye)".to_string());

    if rule_info(draw.rule).needs_raw_stats {
        if info.is_kdef() {
            return (base, format!("{base:.2} (K/DEF score normally)"));
        }
        let Some(s) = ctx.stats.get(pid) else {
            return (0.0, "no stats (didn't play)".to_string());
        };
        return raw_stat_points(draw.rule, s, info, &ctx.scoring);
    }

    match draw.rule {
        RuleId::OppositeDay if base == 0.0 => (25.0, "scored exactly 0, counts as 25".to_string()),
        RuleId::Spotlight => match &draw.spotlight {
            Some(pos) if *pos == info.position => {
                times(base, 3.0, &format!("{pos} in the spotlight"))
            }
            _ => (base, format!("{base:.2}")),
        },
        RuleId::RoadWarriors => match game {
            None => bye(),
            Some(g) if g.home => times(base, 0.5, &format!("home vs {}", g.opponent)),
            Some(g) => times(base, 2.0, &format!("away at {}", g.opponent)),
        },
        RuleId::GarbageTime | RuleId::WinnersOnly => {
            let want = if draw.rule == RuleId::GarbageTime {
                Ordering::Less
            } else {
                Ordering::Greater
            };
            match game.map(|g| (g, g.result())) {
                None => bye(),
                Some((_, None)) => (0.0, "game not final".to_string()),
                Some((g, Some(r))) => {
                    let score = format!(
                        "{}-{}",
                        g.points_for.unwrap_or(0),
                        g.points_against.unwrap_or(0)
                    );
                    let word = match r {
                        Ordering::Greater => "won",
                        Ordering::Less => "lost",
                        Ordering::Equal => "tied",
                    };
                    if r == want {
                        (base, format!("{base:.2} (team {word} {score})"))
                    } else {
                        (0.0, format!("0 (team {word} {score})"))
                    }
                }
            }
        }
        RuleId::TeamSpirit => match game {
            None => bye(),
            Some(TeamGame {
                points_for: Some(pf),
                opponent,
                ..
            }) => (*pf as f64, format!("team scored {pf} vs {opponent}")),
            Some(_) => (0.0, "game not final".to_string()),
        },
        RuleId::PrimeTime => match game {
            Some(g) if g.standalone => times(base, 3.0, "standalone game"),
            _ => (base, format!("{base:.2}")),
        },
        RuleId::LateRoundHeroes => {
            let (round, why) = match info.draft_round {
                Some(r) => (r, format!("drafted round {r}")),
                None => (
                    ctx.last_round,
                    format!("waiver add, counts as round {}", ctx.last_round),
                ),
            };
            times(base, 1.0 + 0.1 * (round - 1) as f64, &why)
        }
        RuleId::RookieWeek if info.years_exp == Some(0) && info.position != "DEF" => {
            times(base, 3.0, "rookie")
        }
        RuleId::DivisionRivals => match game {
            Some(g) if g.division => times(base, 2.0, &format!("division game vs {}", g.opponent)),
            _ => (base, format!("{base:.2}")),
        },
        RuleId::MutuallyAssuredDestruction => match &info.nfl_team {
            Some(t) if mad_teams.contains(t) => (0.0, format!("0 (both teams start {t})")),
            _ => (base, format!("{base:.2}")),
        },
        RuleId::FlexCaptain if slot.slot == "FLEX" => times(base, 3.0, "FLEX captain"),
        RuleId::FlexCaptain => times(base, 0.5, "not the FLEX"),
        RuleId::JerseyRoulette => {
            if info.position == "DEF" {
                return (base, format!("{base:.2} (DEF always counts)"));
            }
            let want = draw.parity.unwrap_or(Parity::Odd);
            match info.number {
                Some(n) if (n % 2 == 0) == (want == Parity::Even) => {
                    (base, format!("{base:.2} (#{n})"))
                }
                Some(n) => (0.0, format!("0 (#{n})")),
                None => (0.0, "0 (no jersey number)".to_string()),
            }
        }
        RuleId::ScrabbleWeek => {
            let word = scrabble_name(&info.last_name);
            let value = scrabble_value(&word);
            times(base, value as f64 / 10.0, &format!("{word} = {value}"))
        }
        _ => (base, format!("{base:.2}")),
    }
}

fn raw_stat_points(
    rule: RuleId,
    s: &RawStats,
    info: &PlayerInfo,
    scoring: &Scoring,
) -> (f64, String) {
    match rule {
        RuleId::TdOrBust => {
            let tds = s.touchdowns();
            (tds * 6.0, format!("{tds} TD x 6"))
        }
        RuleId::YardsOnly => {
            let pts = (s.rush_yds + s.rec_yds) / 10.0 + s.pass_yds / 25.0;
            (
                pts,
                format!(
                    "{} rush/rec yds / 10 + {} pass yds / 25",
                    s.rush_yds + s.rec_yds,
                    s.pass_yds
                ),
            )
        }
        RuleId::GroundAndPound => {
            let pts = s.rush_yds / 10.0 + 6.0 * s.rush_td;
            (
                pts,
                format!("{} rush yds / 10 + {} rush TD x 6", s.rush_yds, s.rush_td),
            )
        }
        RuleId::FirstDownMachine => {
            let pts = 2.0 * (s.rush_fd + s.rec_fd) + 0.5 * s.pass_fd;
            (
                pts,
                format!(
                    "{} rush/rec 1st downs x 2 + {} passing x 0.5",
                    s.rush_fd + s.rec_fd,
                    s.pass_fd
                ),
            )
        }
        RuleId::AirRaid => {
            let passing = s.pass_yds * scoring.get("pass_yd")
                + s.pass_td * scoring.get("pass_td")
                + s.pass_int * scoring.get("pass_int")
                + s.pass_2pt * scoring.get("pass_2pt");
            let bonus = match info.position.as_str() {
                "TE" => scoring.get("bonus_rec_te"),
                "RB" => scoring.get("bonus_rec_rb"),
                "WR" => scoring.get("bonus_rec_wr"),
                _ => 0.0,
            };
            let receiving = s.receptions * (scoring.get("rec") + bonus)
                + s.rec_yds * scoring.get("rec_yd")
                + s.rec_td * scoring.get("rec_td")
                + s.rec_2pt * scoring.get("rec_2pt");
            (
                passing + receiving,
                format!("passing {passing:.2} + receiving {receiving:.2}"),
            )
        }
        RuleId::VolumeWeek => {
            let pts = s.carries + s.receptions + s.completions;
            (
                pts,
                format!(
                    "{} carries + {} catches + {} completions",
                    s.carries, s.receptions, s.completions
                ),
            )
        }
        _ => (0.0, String::new()),
    }
}

/// Normal league points from raw stats, for offensive players. Used only to
/// check the nflverse data against Sleeper's own scoring.
pub fn normal_points_from_stats(s: &RawStats, info: &PlayerInfo, scoring: &Scoring) -> f64 {
    let (air, _) = raw_stat_points(RuleId::AirRaid, s, info, scoring);
    air + s.rush_yds * scoring.get("rush_yd")
        + s.rush_td * scoring.get("rush_td")
        + s.rush_2pt * scoring.get("rush_2pt")
        + s.fumbles_lost * scoring.get("fum_lost")
        + s.st_td * scoring.get("st_td")
        + s.fum_rec_td * scoring.get("fum_rec_td")
}

/// What a player is worth under the rule, before games: the multiplier when
/// the rule has one, and a short note ("x2, away at KC"). For the rule
/// preview, so managers can set lineups.
pub fn preview(
    draw: &RuleDraw,
    info: &PlayerInfo,
    game: Option<&TeamGame>,
    last_round: i64,
) -> (Option<f64>, String) {
    let team = info.nfl_team.clone().unwrap_or_else(|| "FA".to_string());
    let vs = |g: &TeamGame| {
        if g.home {
            format!("vs {}", g.opponent)
        } else {
            format!("at {}", g.opponent)
        }
    };
    let one = |note: String| (Some(1.0), note);
    if rule_info(draw.rule).needs_raw_stats {
        if info.is_kdef() {
            return one("normal scoring".into());
        }
        let how = match draw.rule {
            RuleId::TdOrBust => "6 per TD, nothing else",
            RuleId::YardsOnly => "1 per 10 rush/rec yds, 1 per 25 pass yds",
            RuleId::GroundAndPound => "rushing only: 1 per 10 yds, 6 per TD",
            RuleId::FirstDownMachine => "2 per rush/rec 1st down, 0.5 per passing",
            RuleId::AirRaid => "passing and receiving only",
            _ => "1 per carry, catch or completion",
        };
        return (None, how.into());
    }
    if game.is_none()
        && !matches!(
            draw.rule,
            RuleId::LateRoundHeroes
                | RuleId::RookieWeek
                | RuleId::ScrabbleWeek
                | RuleId::JerseyRoulette
                | RuleId::FlexCaptain
        )
    {
        return match draw.rule {
            RuleId::OppositeDay => (None, "bye: counts as 25 if started".into()),
            _ => (Some(0.0), "bye".into()),
        };
    }
    match draw.rule {
        RuleId::OppositeDay => (None, "lower is better; a 0 counts as 25".into()),
        RuleId::Highlander => (None, "counts only if he's your top scorer".into()),
        RuleId::WeakestLink if info.is_kdef() => (Some(0.0), "ignored".into()),
        RuleId::WeakestLink => (None, "your score, if he's your lowest starter".into()),
        RuleId::RobinHood => (
            None,
            "if he's your top scorer, his points go to the opponent".into(),
        ),
        RuleId::SlotBattles => (
            None,
            "compared with the opponent's player in the same slot".into(),
        ),
        RuleId::PriceIsRight => (None, format!("counts toward the {} target", draw.target)),
        RuleId::Spotlight if draw.spotlight.as_deref() == Some(info.position.as_str()) => {
            (Some(3.0), format!("x3, {} in the spotlight", info.position))
        }
        RuleId::Spotlight => one("x1".into()),
        RuleId::RoadWarriors => match game {
            Some(g) if g.home => (Some(0.5), format!("x0.5, home {}", vs(g))),
            Some(g) => (Some(2.0), format!("x2, away {}", vs(g))),
            None => (Some(0.0), "bye".into()),
        },
        RuleId::GarbageTime => (
            None,
            format!(
                "scores only if {team} loses ({})",
                game.map(vs).unwrap_or_default()
            ),
        ),
        RuleId::WinnersOnly => (
            None,
            format!(
                "scores only if {team} wins ({})",
                game.map(vs).unwrap_or_default()
            ),
        ),
        RuleId::TeamSpirit => (
            None,
            format!(
                "scores {team}'s points ({})",
                game.map(vs).unwrap_or_default()
            ),
        ),
        RuleId::PrimeTime => match game {
            Some(g) if g.standalone => (Some(3.0), format!("x3, standalone game {}", vs(g))),
            _ => one("x1".into()),
        },
        RuleId::LateRoundHeroes => {
            let (round, why) = match info.draft_round {
                Some(r) => (r, format!("round {r}")),
                None => (last_round, "waiver add".to_string()),
            };
            let m = round2(1.0 + 0.1 * (round - 1) as f64);
            (Some(m), format!("x{m}, {why}"))
        }
        RuleId::RookieWeek if info.years_exp == Some(0) && info.position != "DEF" => {
            (Some(3.0), "x3, rookie".into())
        }
        RuleId::RookieWeek => one("x1".into()),
        RuleId::DivisionRivals => match game {
            Some(g) if g.division => (Some(2.0), format!("x2, division game {}", vs(g))),
            _ => one("x1".into()),
        },
        RuleId::MutuallyAssuredDestruction => (
            None,
            format!("0 if your opponent also starts a {team} player"),
        ),
        RuleId::FlexCaptain => (None, "x3 in the FLEX, x0.5 anywhere else".into()),
        RuleId::JerseyRoulette => {
            if info.position == "DEF" {
                return one("DEF always counts".into());
            }
            let want = draw.parity.unwrap_or(Parity::Odd);
            match info.number {
                Some(n) if (n % 2 == 0) == (want == Parity::Even) => one(format!("#{n} scores")),
                Some(n) => (Some(0.0), format!("#{n}: 0")),
                None => (Some(0.0), "no number: 0".into()),
            }
        }
        RuleId::ScrabbleWeek => {
            let word = scrabble_name(&info.last_name);
            let v = scrabble_value(&word);
            (
                Some(v as f64 / 10.0),
                format!("x{}, {word} = {v}", v as f64 / 10.0),
            )
        }
        _ => one(String::new()),
    }
}
