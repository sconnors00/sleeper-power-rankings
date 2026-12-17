//! Assembling a season from the fixture-backed API: which weeks are ranked and
//! which records they show.

mod common;

use std::collections::BTreeMap;
use std::path::Path;

use ffpr::config::Settings;
use ffpr::models::{SeasonSummary, Weights};
use ffpr::pipeline;
use ffpr::sleeper::{ProxySettings, SleeperClient};
use serde_json::Value;

use common::{fixture, season_2025_routes, serve_routes, LEAGUE_2025};

fn settings() -> Settings {
    Settings {
        weights: Weights::default(),
        form_window: 3,
        site_url: String::new(),
    }
}

/// The 2025 fixture season with weeks after `played` scheduled but unplayed:
/// every roster on 0.0, the way Sleeper serves a week before kickoff.
fn routes_played_through(played: i64) -> BTreeMap<String, Value> {
    let mut routes = season_2025_routes();
    let mut unplayed = fixture("matchups_week5.json");
    for m in unplayed.as_array_mut().unwrap() {
        m["points"] = 0.0.into();
        m["custom_points"] = Value::Null;
        if let Some(starters) = m["starters_points"].as_array_mut() {
            starters.iter_mut().for_each(|p| *p = 0.0.into());
        }
        if let Some(players) = m["players_points"].as_object_mut() {
            players.values_mut().for_each(|p| *p = 0.0.into());
        }
    }
    for week in (played + 1)..=18 {
        routes.insert(
            format!("/v1/league/{LEAGUE_2025}/matchups/{week}"),
            unplayed.clone(),
        );
    }
    routes
}

fn season(routes: BTreeMap<String, Value>, data: &Path, through: Option<i64>) -> SeasonSummary {
    let api = serve_routes(routes);
    let client = SleeperClient::with_base_urls(
        data,
        &api.base,
        &api.schedule_base,
        ProxySettings::default(),
    );
    pipeline::build_season(&client, LEAGUE_2025, None, through, false, &settings())
        .expect("fixture season builds")
}

fn official_records() -> BTreeMap<i64, String> {
    fixture("rosters.json")
        .as_array()
        .unwrap()
        .iter()
        .map(|r| {
            let s = &r["settings"];
            (
                r["roster_id"].as_i64().unwrap(),
                format!("{}-{}", s["wins"], s["losses"]),
            )
        })
        .collect()
}

#[test]
fn a_full_build_shows_the_official_record() {
    let data = tempfile::tempdir().unwrap();
    let summary = season(routes_played_through(3), data.path(), None);
    assert_eq!(summary.through_week, 3);
    let official = official_records();
    for row in &summary.weeks.last().unwrap().power_rankings {
        assert_eq!(row.record, official[&row.roster_id]);
    }
}

#[test]
fn through_keeps_the_record_as_of_that_week() {
    // rosters.settings holds today's record; a build cut short at week 1
    // must not show it next to week 1's rankings.
    let data = tempfile::tempdir().unwrap();
    let summary = season(routes_played_through(3), data.path(), Some(1));
    assert_eq!(summary.through_week, 1);
    let records: std::collections::BTreeSet<&str> = summary.weeks[0]
        .power_rankings
        .iter()
        .map(|row| row.record.as_str())
        .collect();
    assert_eq!(records, ["0-1", "1-0"].into_iter().collect());
}

#[test]
fn through_past_the_last_played_week_stops_at_it() {
    // Week 4 is scheduled but unplayed; --through 6 must not rank it (or
    // weeks 5 and 6) as a league-wide 0-0 tie.
    let data = tempfile::tempdir().unwrap();
    let summary = season(routes_played_through(3), data.path(), Some(6));
    assert_eq!(summary.through_week, 3);
    let weeks: Vec<i64> = summary.weeks.iter().map(|w| w.week).collect();
    assert_eq!(weeks, [1, 2, 3]);
}

#[test]
fn through_at_the_last_played_week_still_shows_the_official_record() {
    // --through 3 ranks exactly what a normal build ranks (week 4 is unplayed),
    // so the build isn't cut short and Sleeper's official record applies.
    let data = tempfile::tempdir().unwrap();
    let summary = season(routes_played_through(3), data.path(), Some(3));
    assert_eq!(summary.through_week, 3);
    let official = official_records();
    for row in &summary.weeks.last().unwrap().power_rankings {
        assert_eq!(row.record, official[&row.roster_id]);
    }
}
