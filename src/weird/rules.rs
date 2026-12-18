//! The weird-rule catalogue: every rule as data. The scoring itself lives in
//! `engine.rs`; this file is what the pages show and what the draw picks from.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuleId {
    OppositeDay,
    Highlander,
    WeakestLink,
    RobinHood,
    SlotBattles,
    PriceIsRight,
    TdOrBust,
    YardsOnly,
    GroundAndPound,
    FirstDownMachine,
    AirRaid,
    VolumeWeek,
    Spotlight,
    RoadWarriors,
    GarbageTime,
    WinnersOnly,
    TeamSpirit,
    PrimeTime,
    LateRoundHeroes,
    RookieWeek,
    DivisionRivals,
    MutuallyAssuredDestruction,
    FlexCaptain,
    JerseyRoulette,
    ScrabbleWeek,
}

/// What a rule needs before its score is final.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Liveness {
    /// Computable from Sleeper's live base points (plus metadata fixed at the draw).
    Live,
    /// Needs NFL game results (who won, final scores): final after games.
    GameResults,
    /// Needs nflverse raw stats: final after games.
    RawStats,
}

#[derive(Debug, Clone, Serialize)]
pub struct RuleInfo {
    pub id: RuleId,
    pub number: u8,
    pub name: &'static str,
    pub description: &'static str,
    pub strategy: &'static str,
    pub playoff_safe: bool,
    pub needs_raw_stats: bool,
    pub liveness: Liveness,
    /// True when the lower score wins (the export inverts it).
    pub lower_wins: bool,
    /// Scored against the opponent's lineup, so it has no meaning in a
    /// free-for-all.
    pub needs_opponent: bool,
}

const fn rule(
    id: RuleId,
    number: u8,
    name: &'static str,
    description: &'static str,
    strategy: &'static str,
    playoff_safe: bool,
    liveness: Liveness,
) -> RuleInfo {
    RuleInfo {
        id,
        number,
        name,
        description,
        strategy,
        playoff_safe,
        needs_raw_stats: matches!(liveness, Liveness::RawStats),
        liveness,
        lower_wins: matches!(id, RuleId::OppositeDay),
        needs_opponent: matches!(
            id,
            RuleId::RobinHood | RuleId::SlotBattles | RuleId::MutuallyAssuredDestruction
        ),
    }
}

use Liveness::{GameResults, Live, RawStats};
use RuleId::*;

pub const RULES: [RuleInfo; 25] = [
    rule(OppositeDay, 1, "Opposite Day",
        "Lowest total wins. Any starting slot at exactly 0 (bye, inactive, empty) counts as 25.",
        "Start players likely to score little but not zero; a dud is good, a bye is a disaster.",
        false, Live),
    rule(Highlander, 2, "Highlander",
        "Only your highest-scoring starter counts.",
        "Ceiling over floor: start boom-or-bust players everywhere.",
        true, Live),
    rule(WeakestLink, 3, "Weakest Link",
        "Your score is your lowest-scoring starter, ignoring K and DEF. An empty slot counts as 0.",
        "Floor over ceiling: no byes, no injury risks, steady volume players.",
        true, Live),
    rule(RobinHood, 4, "Robin Hood",
        "Each team's top-scoring starter's points go to the opponent instead.",
        "A spread-out lineup beats one superstar, who will probably score for the other side.",
        true, Live),
    rule(SlotBattles, 5, "Slot Battles",
        "Lineups are compared slot by slot in order (QB vs QB, RB1 vs RB1...). Most slots won wins; total points break a tie.",
        "Depth matters: a strong RB2 or TE wins a slot as surely as a superstar does.",
        true, Live),
    rule(PriceIsRight, 6, "The Price Is Right",
        "Closest to the target (100) without going over wins. If both teams go over, the lower score wins.",
        "Bench a stud or two if your lineup projects well over the target.",
        false, Live),
    rule(TdOrBust, 7, "TD or Bust",
        "Every touchdown is worth 6. Nothing else scores. K and DEF score normally.",
        "Goal-line backs and red-zone targets; yardage is worthless.",
        true, RawStats),
    rule(YardsOnly, 8, "Yards Only",
        "1 point per 10 rushing or receiving yards and 1 per 25 passing yards. Nothing else scores. K and DEF score normally.",
        "Volume and big plays; touchdown vultures are useless.",
        true, RawStats),
    rule(GroundAndPound, 9, "Ground and Pound",
        "Only rushing counts: 1 point per 10 rushing yards and 6 per rushing TD. K and DEF score normally.",
        "Start running QBs and every-down backs; pure receivers score nothing.",
        true, RawStats),
    rule(FirstDownMachine, 10, "First Down Machine",
        "2 points per rushing or receiving first down, 0.5 per passing first down. Nothing else scores. K and DEF score normally.",
        "Chain-movers: slot receivers, possession tight ends and short-yardage backs.",
        true, RawStats),
    rule(AirRaid, 11, "Air Raid",
        "Only passing and receiving stats count, at league scoring. K and DEF score normally.",
        "Pass-catching backs over early-down grinders.",
        true, RawStats),
    rule(VolumeWeek, 12, "Volume Week",
        "1 point per carry, catch or completion. Nothing else scores. K and DEF score normally.",
        "Workhorse backs and high-volume passers; efficiency doesn't matter.",
        true, RawStats),
    rule(Spotlight, 13, "Spotlight",
        "A second draw picks one position (QB, RB, WR, TE, K or DEF). Starters at that position score x3.",
        "Squeeze as many of the spotlit position into your flex slots as you can.",
        true, Live),
    rule(RoadWarriors, 14, "Road Warriors",
        "Players on the road score x2; players at home score x0.5. At neutral sites the NFL-designated home team is home.",
        "Check the schedule: road games double, home games halve.",
        true, Live),
    rule(GarbageTime, 15, "Garbage Time",
        "Only players whose NFL team loses score. A tied NFL game counts as neither.",
        "Start players from underdogs; trailing teams throw a lot.",
        true, GameResults),
    rule(WinnersOnly, 16, "Winners Only",
        "Only players whose NFL team wins score. A tied NFL game counts as neither.",
        "Start players from favourites.",
        true, GameResults),
    rule(TeamSpirit, 17, "Team Spirit",
        "Every starter scores his NFL team's final score.",
        "Stack players from teams likely to put up a lot of points.",
        false, GameResults),
    rule(PrimeTime, 18, "Prime Time",
        "Players in standalone games (Thursday, Friday, Saturday, Christmas, Sunday night, Monday night) score x3.",
        "Find the night games.",
        true, Live),
    rule(LateRoundHeroes, 19, "Late-Round Heroes",
        "Each player scores x (1 + 0.1 x (draft round - 1)). Waiver adds count as the last round.",
        "Your waiver pickups and late picks are worth the most.",
        true, Live),
    rule(RookieWeek, 20, "Rookie Week",
        "Rookies (no prior NFL seasons) score x3.",
        "Start every rookie you can justify.",
        true, Live),
    rule(DivisionRivals, 21, "Division Rivals",
        "Players in NFL division games score x2.",
        "Check which games are divisional.",
        true, Live),
    rule(MutuallyAssuredDestruction, 22, "Mutually Assured Destruction",
        "If both lineups start players from the same NFL team, every one of those players scores 0, on both sides. A DEF counts as its team.",
        "Avoid your opponent's teams, or deliberately start a player from their best player's team to cancel him.",
        true, Live),
    rule(FlexCaptain, 23, "FLEX Captain",
        "The FLEX slot scores x3. Every other starter scores x0.5 (SUPER_FLEX included).",
        "Put your best non-QB in the FLEX.",
        true, Live),
    rule(JerseyRoulette, 24, "Jersey Roulette",
        "A second draw picks odd or even. Only players with a matching jersey number score; DEF always counts.",
        "Check jersey numbers before you set your lineup.",
        false, Live),
    rule(ScrabbleWeek, 25, "Scrabble Week",
        "Each player's points are multiplied by his last name's Scrabble value / 10. DEF uses the team nickname.",
        "Long names with Q, Z, X and J are worth more.",
        false, Live),
];

pub fn info(id: RuleId) -> &'static RuleInfo {
    RULES
        .iter()
        .find(|r| r.id == id)
        .expect("every rule id is in RULES")
}

/// Tile values of standard English Scrabble.
pub fn scrabble_value(word: &str) -> u32 {
    word.chars()
        .filter(char::is_ascii_alphabetic)
        .map(|c| match c.to_ascii_uppercase() {
            'A' | 'E' | 'I' | 'O' | 'U' | 'L' | 'N' | 'S' | 'T' | 'R' => 1,
            'D' | 'G' => 2,
            'B' | 'C' | 'M' | 'P' => 3,
            'F' | 'H' | 'V' | 'W' | 'Y' => 4,
            'K' => 5,
            'J' | 'X' => 8,
            'Q' | 'Z' => 10,
            _ => 0,
        })
        .sum()
}

/// The word Scrabble Week scores: the last name without a generational suffix.
pub fn scrabble_name(last_name: &str) -> String {
    const SUFFIXES: [&str; 7] = ["jr", "jr.", "sr", "sr.", "ii", "iii", "iv"];
    last_name
        .split_whitespace()
        .filter(|w| !SUFFIXES.contains(&w.to_ascii_lowercase().as_str()))
        .collect::<Vec<_>>()
        .join(" ")
}
