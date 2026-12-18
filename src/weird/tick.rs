//! `ffpr weird tick`: the Tuesday job. Locks every drawn week whose lock time
//! (12:00 PM ET the Tuesday after its last game) has passed and whose data is
//! complete, then draws every week whose draw time (12:00 PM ET the Tuesday
//! before its first game) has passed. Running it again changes nothing, and a
//! run that missed weeks catches up.

use anyhow::Result;

use super::clock::{draw_time, format_utc, lock_time};
use super::data::SeasonData;
use super::draw::{draw_week, DrawConfig, Format};
use super::engine::{rank_free_for_all, score_team, score_week};
use super::rules::info;
use super::state::{DrawnWeek, Event, LockedWeek, SeasonState};
use crate::raw::RawMatchup;

/// What the job needs besides the state.
pub struct TickInput<'a> {
    pub data: &'a mut SeasonData,
    pub cfg: &'a DrawConfig,
    /// Every rostered player, for the draw-time snapshot.
    pub rostered: Vec<String>,
    /// A week's Sleeper matchups, or `None` while nobody has scored.
    pub matchups: &'a dyn Fn(i64) -> Result<Option<Vec<RawMatchup>>>,
}

#[derive(Debug, Default)]
pub struct TickReport {
    /// Drew or locked something: the state changed.
    pub changed: Vec<String>,
    /// Due but waiting (scores not final, stats not published).
    pub waiting: Vec<String>,
}

pub fn last_week(cfg: &DrawConfig) -> i64 {
    cfg.chaos_week.unwrap_or(cfg.last_week).max(cfg.last_week)
}

pub fn tick(state: &mut SeasonState, input: TickInput, now: i64) -> Result<TickReport> {
    let mut report = TickReport::default();
    let stamp = format_utc(now);
    for d in &state.draws {
        input.data.snapshots.insert(d.draw.week, d.players.clone());
    }
    loop {
        let mut progressed = false;

        let due: Vec<i64> = state
            .draws
            .iter()
            .map(|d| d.draw.week)
            .filter(|w| state.locked_week(*w).is_none())
            .collect();
        for week in due {
            let Some((_, last)) = input.data.game_days(week) else {
                continue;
            };
            if now < lock_time(last) {
                continue;
            }
            let drawn = state
                .draw_for(week)
                .expect("due weeks are drawn")
                .draw
                .clone();
            if !input.data.week_final(week) {
                report.waiting.push(format!(
                    "week {week}: waiting for every NFL game to be final"
                ));
                continue;
            }
            if info(drawn.draw.rule).needs_raw_stats && !input.data.has_stats(week) {
                report
                    .waiting
                    .push(format!("week {week}: waiting for nflverse stats"));
                continue;
            }
            let Some(raw) = (input.matchups)(week)? else {
                report
                    .waiting
                    .push(format!("week {week}: Sleeper has no scores yet"));
                continue;
            };
            let lineups = input.data.lineups(&raw);
            let ctx = input.data.context(week, &lineups);
            let (matchups, unpaired, ffa) = if drawn.format == Format::FreeForAll {
                let teams: Vec<_> = lineups
                    .iter()
                    .map(|l| score_team(&drawn.draw, l, None, &ctx))
                    .collect();
                let ffa = rank_free_for_all(&drawn.draw, &teams);
                (Vec::new(), teams, ffa)
            } else {
                let (m, u) = score_week(&drawn.draw, &lineups, &ctx);
                (m, u, Vec::new())
            };
            state.locked.push(LockedWeek {
                week,
                locked_at: stamp.clone(),
                rule: drawn.draw.clone(),
                format: drawn.format,
                regular_season: week < input.cfg.playoff_week_start,
                matchups,
                unpaired,
                ffa,
            });
            state.locked.sort_by_key(|l| l.week);
            let msg = format!("locked week {week} ({})", info(drawn.draw.rule).name);
            state.events.push(Event {
                at: stamp.clone(),
                message: msg.clone(),
            });
            report.changed.push(msg);
            progressed = true;
        }

        let next = state.draws.iter().map(|d| d.draw.week).max().unwrap_or(0) + 1;
        if next <= last_week(input.cfg) {
            if let Some((first, _)) = input.data.game_days(next) {
                if now >= draw_time(first) {
                    let earlier = state.draws_only();
                    let d = draw_week(input.cfg, &earlier, next, input.data.byes(next));
                    let players = input.data.snapshot(input.rostered.iter().cloned());
                    input.data.snapshots.insert(next, players.clone());
                    let mut msg = format!("drew week {next}: {}", info(d.draw.rule).name);
                    if let Some(p) = &d.draw.spotlight {
                        msg.push_str(&format!(" ({p})"));
                    }
                    if let Some(p) = d.draw.parity {
                        msg.push_str(&format!(
                            " ({})",
                            if p == super::engine::Parity::Odd {
                                "odd"
                            } else {
                                "even"
                            }
                        ));
                    }
                    state.draws.push(DrawnWeek {
                        draw: d,
                        drawn_at: stamp.clone(),
                        players,
                    });
                    state.events.push(Event {
                        at: stamp.clone(),
                        message: msg.clone(),
                    });
                    report.changed.push(msg);
                    progressed = true;
                }
            }
        }
        if !progressed {
            break;
        }
    }
    report.waiting.sort();
    report.waiting.dedup();
    Ok(report)
}
