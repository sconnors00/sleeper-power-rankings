//! Rendering: which pages a build writes, what's in them, and how text is
//! escaped, checked against a season built from the committed fixtures.

mod common;

use std::fs;
use std::path::Path;

use ffpr::build::{build_data_js, render_site, SiteOptions};
use ffpr::config::Settings;
use ffpr::models::{SeasonSummary, Weights};
use ffpr::pipeline;
use ffpr::sleeper::{ProxySettings, SleeperClient};
use serde_json::Value;

use common::{season_2025_routes, serve_routes, LEAGUE_2025};

const SITE_URL: &str = "https://example.test/league/";

fn settings() -> Settings {
    Settings {
        weights: Weights::default(),
        form_window: 3,
        site_url: SITE_URL.into(),
    }
}

/// The 2025 fixture season, built through the same pipeline the CLI uses.
fn fixture_season(data: &Path) -> SeasonSummary {
    let api = serve_routes(season_2025_routes());
    let client = SleeperClient::with_base_urls(
        data,
        &api.base,
        &api.schedule_base,
        ProxySettings::default(),
    );
    let mut seasons = pipeline::build_all(&client, LEAGUE_2025, None, None, false, &settings())
        .expect("fixture season builds");
    seasons.remove(0)
}

fn render(season: &SeasonSummary, out: &Path) {
    let all = vec![season.season.clone()];
    let rivalries = ffpr::compute::rivalries::build_rivalries(std::slice::from_ref(season));
    let opts = SiteOptions {
        all_seasons: &all,
        site_root_prefix: "",
        rivalries: &rivalries,
        weird: None,
    };
    render_site(season, out, &opts).expect("site renders");
}

fn read(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn payload(data_js: &str) -> Value {
    assert!(
        data_js.starts_with("window.FFPR = "),
        "data.js sets window.FFPR"
    );
    assert!(data_js.ends_with(";\n"));
    serde_json::from_str(&data_js["window.FFPR = ".len()..data_js.len() - 2])
        .expect("payload is JSON")
}

#[test]
fn a_completed_season_writes_every_page() {
    let data = tempfile::tempdir().unwrap();
    let out = tempfile::tempdir().unwrap();
    let season = fixture_season(data.path());
    render(&season, out.path());

    for page in [
        "index.html",
        "season.html",
        "rivalries.html",
        "rosters.html",
        "how-it-works.html",
        "weeks/week-5.html",
        "data.js",
        "rosters.json",
        "static/style.css",
        "static/app.js",
    ] {
        assert!(out.path().join(page).exists(), "{page} is written");
    }
    // The regular season isn't over, so there's no recap page yet.
    assert!(!out.path().join("weeks/week-15.html").exists());
    let week = read(&out.path().join("weeks/week-5.html"));
    assert!(week.contains("Week 5"));
    assert!(
        week.contains("href=\"../static/style.css?v="),
        "assets are relative"
    );
}

#[test]
fn data_js_is_a_pure_ascii_payload_with_the_week_series() {
    let data = tempfile::tempdir().unwrap();
    let season = fixture_season(data.path());
    let js = build_data_js(&season);
    assert!(
        js.is_ascii(),
        "non-ASCII is escaped the way Python's json.dumps does"
    );
    let parsed = payload(&js);
    assert_eq!(parsed["teams"].as_object().unwrap().len(), 12);
    // The fixture season is weeks 1-5 (the fixture week stands in for each).
    assert_eq!(
        parsed["rankTrajectory"]["weeks"],
        serde_json::json!([1, 2, 3, 4, 5])
    );
    assert_eq!(parsed["scoringSpread"].as_array().unwrap().len(), 5);
    assert!(
        parsed.get("trade").is_none(),
        "past seasons have no trade calculator"
    );
    assert_eq!(parsed["teams"]["1"]["colorDark"], "#3987e5");
    // Five regular-season weeks, no median games.
    assert_eq!(parsed["luck"][0]["games"], 5);
    assert!(parsed.get("benchPoints").is_none());
}

#[test]
fn a_season_with_no_completed_weeks_gets_the_landing_page() {
    let data = tempfile::tempdir().unwrap();
    let out = tempfile::tempdir().unwrap();
    let api = serve_routes(season_2025_routes());
    let client = SleeperClient::with_base_urls(
        data.path(),
        &api.base,
        &api.schedule_base,
        ProxySettings::default(),
    );
    let season = pipeline::build_season(&client, LEAGUE_2025, None, Some(0), false, &settings())
        .expect("season builds through week 0");
    render(&season, out.path());

    let index = read(&out.path().join("index.html"));
    assert!(index.contains("Week 1 rankings land Tuesday morning"));
    assert!(
        !index.contains("Pre-season power rankings"),
        "no preseason data, no table"
    );
    assert!(!out.path().join("season.html").exists());
}

#[test]
fn text_is_escaped_the_way_jinja2_escapes_it() {
    let data = tempfile::tempdir().unwrap();
    let out = tempfile::tempdir().unwrap();
    let mut season = fixture_season(data.path());
    season.teams.get_mut(&1).unwrap().name = "Ann & Bob's <Crew> \"x\"".into();
    render(&season, out.path());

    let week = read(&out.path().join("weeks/week-5.html"));
    assert!(week.contains("Ann &amp; Bob&#39;s &lt;Crew&gt; &#34;x&#34;"));
    assert!(
        !week.contains("Bob's"),
        "no raw apostrophe from a team name"
    );
}

#[test]
fn data_js_escapes_non_ascii_names_like_python() {
    let data = tempfile::tempdir().unwrap();
    let mut season = fixture_season(data.path());
    season.teams.get_mut(&2).unwrap().name = "Café ☕".into();
    let js = build_data_js(&season);
    // Python's json.dumps writes these characters as backslash-u escapes, so the
    // payload stays ASCII. The escapes are spelled out from a backslash on purpose.
    let backslash = '\\';
    let expected = format!("\"name\": \"Caf{backslash}u00e9 {backslash}u2615\"");
    assert!(js.contains(&expected), "{js:.200}");
}

#[test]
fn rosters_json_is_pretty_printed_with_a_trailing_newline() {
    let data = tempfile::tempdir().unwrap();
    let out = tempfile::tempdir().unwrap();
    render(&fixture_season(data.path()), out.path());
    let text = read(&out.path().join("rosters.json"));
    assert!(text.starts_with("{\n  \"season\": \"2025\""));
    assert!(text.ends_with("}\n"));
    let parsed: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(parsed["teams"].as_array().unwrap().len(), 12);
}

#[test]
fn the_trade_worked_example_rounds_its_share_like_python() {
    // Four regular-season weeks and four playoff weeks weighted 1/3, with one
    // bye: Python's compensated sums give exactly 81.25%, shown as "81.2%".
    // Plain left-to-right sums land a hair above and print "81.3%".
    use ffpr::models::{PlayerScore, PlayerValue, TradeValues};
    use std::collections::BTreeMap;

    let data = tempfile::tempdir().unwrap();
    let out = tempfile::tempdir().unwrap();
    let mut season = fixture_season(data.path());
    let third = 1.0 / 3.0;
    let player = PlayerValue {
        player: PlayerScore {
            player_id: "p1".into(),
            name: "Example Receiver".into(),
            position: "WR".into(),
            nfl_team: Some("KC".into()),
            points: 20.0,
        },
        roster_id: Some(1),
        games: 4,
        ppg: 21.0,
        prior: 18.0,
        value: 11.85,
        injury: None,
        active: true,
        surplus: 14.58,
        availability: vec![1.0, 0.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0],
        projection: 20.0,
        weeks_available: 7.0,
    };
    season.trade_values = Some(TradeValues {
        players: BTreeMap::from([("p1".to_string(), player)]),
        replacement: BTreeMap::from([("WR".to_string(), 5.42)]),
        rosters: vec![(1, vec!["p1".to_string()])],
        strength: vec![],
        prior_games: 5,
        weeks_left: 4,
        roster_limit: 17,
        trade_deadline: None,
        horizon: vec![11, 12, 13, 14, 15, 16, 17, 18],
        weights: vec![1.0, 1.0, 1.0, 1.0, third, third, third, third],
        playoff_from: Some(15),
    });
    render(&season, out.path());

    let page = read(&out.path().join("how-it-works.html"));
    assert!(
        page.contains("7 of 8, or 81.2% once playoff weeks are weighted"),
        "{page:.0}"
    );
    assert!(!page.contains("81.3%"));
}

/// The `--custom-property: value` pairs declared in `selector { ... }`.
fn css_tokens(css: &str, selector: &str) -> std::collections::BTreeMap<String, String> {
    let mut body = css
        .split_once(&format!("{selector} {{"))
        .map(|(_, rest)| rest.split('}').next().unwrap_or("").to_string())
        .unwrap_or_else(|| panic!("style.css has a {selector} block"));
    while let Some(start) = body.find("/*") {
        let end = body[start..]
            .find("*/")
            .map_or(body.len(), |i| start + i + 2);
        body.replace_range(start..end, "");
    }
    body.split(';')
        .filter_map(|decl| decl.trim().split_once(':'))
        .filter(|(name, _)| name.starts_with("--"))
        .map(|(name, value)| (name.to_string(), value.trim().to_string()))
        .collect()
}

#[test]
fn the_dark_theme_tokens_stay_in_sync() {
    // style.css writes the dark theme twice (follow-the-OS, and the theme
    // button's explicit choice); a token added to one block must be in both.
    let css = read(&Path::new(env!("CARGO_MANIFEST_DIR")).join("static/style.css"));
    let light = css_tokens(&css, ":root");
    let os_dark = css_tokens(&css, ":root:not([data-theme=\"light\"])");
    let picked_dark = css_tokens(&css, ":root[data-theme=\"dark\"]");
    assert!(!os_dark.is_empty());
    assert_eq!(os_dark, picked_dark);
    assert!(os_dark.keys().all(|token| light.contains_key(token)));
}

#[test]
fn the_week_pager_shows_only_when_there_is_another_week() {
    let data = tempfile::tempdir().unwrap();
    let season = fixture_season(data.path());

    // A season with one week page has nowhere to page to: no empty <nav>.
    let mut single = season.clone();
    single.weeks.drain(..single.weeks.len() - 1);
    let out = tempfile::tempdir().unwrap();
    render(&single, out.path());
    assert!(!read(&out.path().join("index.html")).contains("<nav class=\"pager\""));

    // With the regular season over, the recap is the page after the last week.
    let mut complete = season;
    complete.playoff_week_start = 6;
    let out = tempfile::tempdir().unwrap();
    render(&complete, out.path());
    let week5 = read(&out.path().join("weeks/week-5.html"));
    assert_eq!(week5.matches("<nav class=\"pager\"").count(), 2);
    assert!(week5.contains("href=\"../weeks/week-6.html\" rel=\"next\">Season recap"));
}

#[test]
fn the_playoffs_page_follows_the_last_week() {
    use ffpr::compute::{bracket::build_playoffs, playoffs::Bracket};
    let data = tempfile::tempdir().unwrap();
    let mut season = fixture_season(data.path());
    let out = tempfile::tempdir().unwrap();
    render(&season, out.path());
    assert!(!out.path().join("playoffs.html").exists());

    let raw = serde_json::from_value::<Vec<ffpr::raw::RawBracketGame>>(serde_json::json!([
        {"r": 1, "m": 1, "t1": 1, "t2": 4}, {"r": 1, "m": 2, "t1": 2, "t2": 3},
        {"r": 2, "m": 3, "p": 1, "t1_from": {"w": 1}, "t2_from": {"w": 2}}
    ]))
    .unwrap();
    let scores = [(6, [(1, 120.0), (4, 100.5), (2, 90.0), (3, 95.0)].into())].into();
    let bracket = Bracket::new(4, 6, None, None);
    season.playoff_week_start = 6;
    season.playoffs = build_playoffs(&raw, &bracket, &[1, 2, 3, 4], &scores, Some(7));
    let out = tempfile::tempdir().unwrap();
    render(&season, out.path());

    let week5 = read(&out.path().join("weeks/week-5.html"));
    assert!(week5.contains("href=\"../playoffs.html\" rel=\"next\">Playoffs"));
    assert!(
        !week5.contains("id=\"playoffs\""),
        "only on the latest page"
    );
    let page = read(&out.path().join("playoffs.html"));
    assert!(page.contains("by 19.50"));
    assert!(page.contains("weeks/week-6.html\" rel=\"next\">Season recap"));
    let index = read(&out.path().join("index.html"));
    assert!(index.contains("id=\"playoffs\""));
    assert!(index.contains("Championship, Week 7."));
}

#[test]
fn the_season_charts_jump_link_hides_with_the_charts() {
    let data = tempfile::tempdir().unwrap();
    let out = tempfile::tempdir().unwrap();
    render(&fixture_season(data.path()), out.path());
    let html = read(&out.path().join("season.html"));
    assert!(html.contains("<a href=\"#charts\" class=\"chart-only\">Charts</a>"));
    assert!(html.contains("<section id=\"charts\" class=\"chart-only\">"));
}

/// The `<section id="results">` of a rendered week page.
fn results_section(html: &str) -> &str {
    let start = html
        .find("<section id=\"results\">")
        .expect("results section");
    let end = start + html[start..].find("</section>").expect("section ends");
    &html[start..end]
}

#[test]
fn results_call_a_tie_a_tie_and_an_unfinished_game_a_lead() {
    let data = tempfile::tempdir().unwrap();
    let mut season = fixture_season(data.path());
    let games = season.weeks.last().unwrap().matchups.len() / 2;

    // The in-progress week: week 5's scores, still being played.
    let mut live = season.weeks.last().unwrap().clone();
    live.week = 6;
    live.power_rankings.clear();
    season.provisional_week = Some(6);
    season.provisional_week_summary = Some(live);

    // One of week 5's games ends level.
    let week5 = season.weeks.last_mut().unwrap();
    let tied: Vec<i64> = week5
        .matchups
        .iter_mut()
        .filter(|m| m.matchup_id == 4)
        .map(|m| {
            m.team_points = 150.0;
            m.roster_id
        })
        .collect();
    assert_eq!(tied.len(), 2);

    let out = tempfile::tempdir().unwrap();
    render(&season, out.path());

    let html = read(&out.path().join("weeks/week-5.html"));
    let results = results_section(&html);
    assert_eq!(
        results
            .matches("<span class=\"matchup-margin\">tied</span>")
            .count(),
        1
    );
    assert_eq!(results.matches("matchup-margin\">by ").count(), games - 1);
    assert_eq!(results.matches("matchup-winner").count(), games - 1);
    assert!(!results.contains("by 0.00"));

    let html = read(&out.path().join("weeks/week-6.html"));
    let results = results_section(&html);
    assert_eq!(results.matches("matchup-margin\">leads by ").count(), games);
    assert!(!results.contains("matchup-margin\">by "));
}

/// The roster ids of every `<tr data-roster="...">` in `html`.
fn tagged_rows(html: &str) -> Vec<String> {
    html.split("<tr data-roster=\"")
        .skip(1)
        .map(|rest| rest[..rest.find('"').unwrap()].to_string())
        .collect()
}

#[test]
fn team_rows_are_tagged_for_the_my_team_highlight() {
    let data = tempfile::tempdir().unwrap();
    let out = tempfile::tempdir().unwrap();
    let season = fixture_season(data.path());
    render(&season, out.path());
    let roster_ids: std::collections::BTreeSet<String> =
        season.teams.keys().map(|rid| rid.to_string()).collect();

    let week = read(&out.path().join("weeks/week-5.html"));
    let start = week.find("<section id=\"power\">").unwrap();
    let rankings = &week[start..start + week[start..].find("</table>").unwrap()];
    let tagged: std::collections::BTreeSet<String> = tagged_rows(rankings).into_iter().collect();
    assert_eq!(tagged, roster_ids);

    let season_html = read(&out.path().join("season.html"));
    let tagged = tagged_rows(&season_html);
    assert!(tagged.iter().all(|rid| roster_ids.contains(rid)));
    // the points-for leaderboard alone has a row per team
    assert!(tagged.len() >= roster_ids.len());

    // The picker is in every page's nav, hidden until app.js shows it.
    for html in [&week, &season_html] {
        let picker = &html[html
            .find("<select class=\"picker my-team-picker\"")
            .unwrap()..];
        let picker = &picker[..picker.find("</select>").unwrap()];
        assert!(picker.contains(" hidden>"));
        assert_eq!(
            picker.matches("<option value=\"").count(),
            roster_ids.len() + 1
        );
    }
}

#[test]
fn tables_opt_into_column_sorting() {
    let data = tempfile::tempdir().unwrap();
    let out = tempfile::tempdir().unwrap();
    let mut season = fixture_season(data.path());
    // A team new this week has no movement: its cell sorts blank, i.e. last.
    season.weeks.last_mut().unwrap().power_rankings[0].movement = None;
    render(&season, out.path());

    let week = read(&out.path().join("weeks/week-5.html"));
    let start = week.find("<section id=\"power\">").unwrap();
    let rankings = &week[start..start + week[start..].find("</table>").unwrap()];
    assert!(rankings.contains("<table class=\"data-table sortable\">"));
    // rank movement sorts by number, not by the arrows it displays
    let movement: Vec<&str> = rankings
        .split("<td class=\"num\" data-sort=\"")
        .skip(1)
        .step_by(3)
        .map(|rest| &rest[..rest.find('"').unwrap()])
        .collect();
    assert_eq!(movement.len(), season.teams.len());
    assert_eq!(movement[0], "");
    assert!(movement[1..].iter().all(|m| m.parse::<i64>().is_ok()));
    // record columns sort by the record they show (ties count half)
    let mut records = 0;
    for cell in rankings.split("<td class=\"num\" data-sort=\"").skip(1) {
        let (key, rest) = cell.split_once("\">").unwrap();
        let shown = &rest[..rest.find("</td>").unwrap()];
        let wlt: Vec<f64> = match shown.split('-').map(str::parse).collect() {
            Ok(v) => v,
            Err(_) => continue,
        };
        if wlt.len() < 2 || shown.starts_with('-') {
            continue;
        }
        let ties = wlt.get(2).copied().unwrap_or(0.0);
        let expected = (wlt[0] + ties / 2.0) / wlt.iter().sum::<f64>();
        let key: f64 = key.parse().unwrap();
        assert!((key - expected).abs() < 1e-3, "{shown} sorted as {key}");
        records += 1;
    }
    // Record and All-play record, one each per team
    assert_eq!(records, 2 * season.teams.len());
    // missed lineup points sort by number, not "Perfect"
    assert!(week.contains("<table class=\"data-table table-stack sortable\">"));
    assert!(week.contains("data-label=\"Missed\" data-sort=\""));
    // roster moves are a list of names per team, not something to sort
    let moves = &week[week.find("<h2>Roster moves</h2>").unwrap()..];
    assert!(!moves[..moves.find("</table>").unwrap()].contains("sortable"));

    let season_html = read(&out.path().join("season.html"));
    assert!(
        season_html
            .matches("<table class=\"data-table sortable\">")
            .count()
            >= 3
    );
    assert!(season_html.contains("<td class=\"num\" data-sort=\""));
}
