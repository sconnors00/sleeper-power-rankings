"""Typer CLI: build, serve, blurb."""

from __future__ import annotations

import contextlib
import errno
import functools
import http.server
import os
import tomllib
import webbrowser
from collections.abc import Iterator
from pathlib import Path

import httpx
import typer

from ffpr.build import render_site
from ffpr.compute import (
    DEFAULT_FORM_WINDOW,
    DEFAULT_WEIGHTS,
    PLAYOFF_SIMS,
    apply_official_records,
    build_preseason_rankings,
    build_provisional_week_summary,
    build_rivalries,
    build_roster_report,
    build_season_board,
    build_teams,
    build_trade_values,
    build_week_summaries,
    grade_acquisitions,
    grade_draft,
    playoff_byes,
    schedule_pairs,
    simulate_playoff_odds,
)
from ffpr.models import PreseasonRow, SeasonSummary
from ffpr.sleeper import LeagueNotFoundError, SleeperClient, SleeperError

app = typer.Typer(help="Sleeper fantasy football power rankings static site generator.")

CONFIG_PATH = Path("config.toml")
DATA_DIR = Path("data")
SITE_DIR = Path("site")


def load_config() -> dict:
    if CONFIG_PATH.exists():
        return tomllib.loads(CONFIG_PATH.read_text())
    return {}


def resolve_league_id(league_override: str | None, config: dict) -> str:
    league_id = league_override or os.environ.get("SLEEPER_LEAGUE_ID") or config.get("league_id")
    if not league_id:
        raise typer.BadParameter(
            "No league id. Pass --league, set SLEEPER_LEAGUE_ID, or set league_id in config.toml."
        )
    return league_id


@contextlib.contextmanager
def _sleeper_errors_exit_cleanly() -> Iterator[None]:
    """Turn a failed or impossible Sleeper fetch into a one-line error and
    exit status 1, instead of a traceback."""
    try:
        yield
    except (SleeperError, httpx.HTTPError) as exc:
        typer.echo(f"Error: {exc}", err=True)
        if isinstance(exc, LeagueNotFoundError):
            typer.echo(
                "Check the league id given by --league, SLEEPER_LEAGUE_ID or config.toml.",
                err=True,
            )
        raise typer.Exit(1) from exc


def _find_through_week(
    client: SleeperClient,
    league_id: str,
    season: str,
    roster_ids: list[int],
    start_week: int,
    playoff_week_start: int,
    is_current_season: bool,
) -> int:
    """Walk backward from start_week until every roster has points > 0."""
    for week in range(min(start_week, playoff_week_start - 1), 0, -1):
        raw = client.get_matchups(league_id, season, week, completed=not is_current_season)
        if raw and all(
            any(m["roster_id"] == rid and (m.get("points") or 0) > 0 for m in raw)
            for rid in roster_ids
        ):
            return week
    return 0


def _fetch_draft(client: SleeperClient, league_obj: dict) -> tuple[dict, list[dict]] | None:
    """(draft, picks) for the league's completed auction draft, or None.

    Only feeds draft.html's grading. Best-effort: no draft, a snake draft,
    or a fetch failure with no cache just means no draft grades.
    """
    draft_id = league_obj.get("draft_id")
    if not draft_id:
        return None
    try:
        draft = client.get_draft(draft_id)
        if draft.get("type") != "auction" or draft.get("status") != "complete":
            return None
        picks = client.get_draft_picks(draft_id, completed=True)
    except (SleeperError, httpx.HTTPError):
        return None
    return (draft, picks) if picks else None


def _build_preseason(
    client: SleeperClient,
    league_obj: dict,
    current_rosters: list[dict],
    players: dict,
    weights: dict[str, float],
    form_window: int,
) -> list[PreseasonRow]:
    """Last season's final power rankings mapped onto this season's rosters.

    Best-effort: any failure (no previous league, network trouble with no
    cache) just means no pre-season rankings, never a failed build.
    """
    prev_id = league_obj.get("previous_league_id")
    if not prev_id:
        return []
    try:
        prev_league = client.get_league(prev_id)
        prev_season = prev_league["season"]
        prev_rosters = client.get_rosters(prev_id, prev_season)
        prev_playoff_start = prev_league["settings"]["playoff_week_start"]
        prev_weeks_raw = {
            wk: client.get_matchups(prev_id, prev_season, wk, completed=True)
            for wk in range(1, prev_playoff_start)
        }
    except (SleeperError, httpx.HTTPError):
        return []

    prev_rosters_by_id = {r["roster_id"]: r for r in prev_rosters}
    prev_summaries = build_week_summaries(
        [r["roster_id"] for r in prev_rosters],
        prev_weeks_raw,
        {},  # roster moves aren't needed for the carried-over previous-season ranking
        prev_rosters_by_id,
        players,
        bool(prev_league["settings"].get("league_average_match", 0)),
        weights,
        form_window,
    )
    if not prev_summaries:
        return []
    apply_official_records(prev_summaries[-1].power_rankings, prev_rosters_by_id)
    prev_pf_by_roster = {
        r["roster_id"]: (r.get("settings", {}).get("fpts", 0) or 0)
        + (r.get("settings", {}).get("fpts_decimal", 0) or 0) / 100
        for r in prev_rosters
    }

    champion_raw = (league_obj.get("metadata") or {}).get("latest_league_winner_roster_id")
    champion_roster_id = int(champion_raw) if champion_raw and str(champion_raw).isdigit() else None

    return build_preseason_rankings(
        prev_summaries[-1].power_rankings,
        prev_pf_by_roster,
        current_rosters,
        prev_rosters,
        champion_roster_id,
    )


def _playoff_odds(
    client: SleeperClient,
    league_obj: dict,
    season: str,
    rosters: list[dict],
    week_summaries: list,
    through_week: int,
) -> tuple[list, dict[int, list[tuple[int, int]]]]:
    """Odds and the remaining schedule they simulate, or nothing.

    Best-effort: a failed schedule fetch just means no odds this build.
    """
    settings = league_obj["settings"]
    playoff_teams = settings.get("playoff_teams") or 0
    if not week_summaries or not playoff_teams:
        return [], {}
    try:
        remaining = {
            wk: pairs
            for wk in range(through_week + 1, settings["playoff_week_start"])
            if (
                pairs := schedule_pairs(
                    client.get_matchups(league_obj["league_id"], season, wk, completed=False)
                )
            )
        }
    except (SleeperError, httpx.HTTPError):
        return [], {}
    divisions = None
    if settings.get("divisions"):
        divisions = {r["roster_id"]: (r.get("settings") or {}).get("division") for r in rosters}
    odds = simulate_playoff_odds(
        week_summaries,
        remaining,
        bool(settings.get("league_average_match", 0)),
        playoff_teams,
        divisions,
        sims=PLAYOFF_SIMS,
        seed=int(season) if season.isdigit() else 0,
    )
    return odds, remaining


def _walk_previous_league_ids(client: SleeperClient, league_obj: dict) -> list[str]:
    """Every earlier league_id in the renewal chain, most recent first.

    Best-effort: stops (rather than fails the whole build) the moment a
    league in the chain can't be fetched.
    """
    ids: list[str] = []
    prev_id = league_obj.get("previous_league_id")
    while prev_id:
        ids.append(prev_id)
        try:
            prev_league = client.get_league(prev_id)
        except (SleeperError, httpx.HTTPError):
            break
        prev_id = prev_league.get("previous_league_id")
    return ids


def _build_season_summary(
    client: SleeperClient,
    league_id: str,
    season_override: str | None,
    through_override: int | None,
    provisional: bool,
    weights: dict[str, float],
    form_window: int,
) -> SeasonSummary:
    state = client.get_state()
    league_obj = client.get_league(league_id)
    season = season_override or league_obj["season"]
    if season_override and season_override != league_obj["season"]:
        raise typer.BadParameter(
            f"--season {season_override} doesn't match league {league_id}'s season "
            f"({league_obj['season']})."
        )

    rosters = client.get_rosters(league_id, season)
    users = client.get_users(league_id, season)
    players = client.get_players()
    roster_ids = [r["roster_id"] for r in rosters]
    rosters_by_id = {r["roster_id"]: r for r in rosters}
    teams = build_teams(rosters, users)

    playoff_week_start = league_obj["settings"]["playoff_week_start"]
    league_average_match = bool(league_obj["settings"].get("league_average_match", 0))
    is_current_season = season == state["season"]
    start_week = state["week"] if is_current_season else playoff_week_start - 1

    # --through caps the search rather than replacing it: a week past the last
    # one played would otherwise be ranked as a league-wide 0-0 tie.
    truncated = through_override is not None and through_override < start_week
    search_from = min(start_week, through_override) if through_override is not None else start_week
    through_week = _find_through_week(
        client, league_id, season, roster_ids, search_from, playoff_week_start, is_current_season
    )

    # Only a finished season is immutable. A week in the current season keeps
    # changing after its games end -- waiver claims processed midweek land in
    # the week just gone (2026 week 1 went from 17 to 28 completed moves after
    # its Tuesday build), and stat corrections revise scores -- so the current
    # season is always refetched rather than served from the on-disk cache.
    historical = not is_current_season
    weeks_raw = {
        wk: client.get_matchups(league_id, season, wk, completed=historical)
        for wk in range(1, through_week + 1)
    }
    transactions_raw = {
        wk: client.get_transactions(league_id, season, wk, completed=historical)
        for wk in range(1, through_week + 1)
    }
    week_summaries = build_week_summaries(
        roster_ids,
        weeks_raw,
        transactions_raw,
        rosters_by_id,
        players,
        league_average_match,
        weights,
        form_window,
        roster_positions=league_obj["roster_positions"],
    )
    # rosters.settings holds the record as of today, so it only matches the
    # last ranked week when the build wasn't cut short with --through.
    if week_summaries and not truncated:
        apply_official_records(week_summaries[-1].power_rankings, rosters_by_id)
    season_board = build_season_board(week_summaries, teams)

    provisional_week_summary = None
    provisional_week_num = None
    if provisional:
        candidate = start_week if is_current_season else through_week + 1
        if through_week < candidate < playoff_week_start:
            raw = client.get_matchups(league_id, season, candidate, completed=False)
            if raw:
                raw_tx = client.get_transactions(league_id, season, candidate, completed=False)
                provisional_week_summary = build_provisional_week_summary(
                    candidate, raw, raw_tx, rosters_by_id, players, league_obj["roster_positions"]
                )
                provisional_week_num = candidate

    playoff_odds, remaining = ([], {})
    if is_current_season:
        playoff_odds, remaining = _playoff_odds(
            client, league_obj, season, rosters, week_summaries, through_week
        )

    draft_data = _fetch_draft(client, league_obj)
    draft_summary = None
    if draft_data is not None:
        draft, picks = draft_data
        draft_summary = grade_draft(picks, players, draft.get("settings", {}).get("budget", 0))

    # Always attempted -- week 0 stays reachable as a historical page even
    # after the season starts, not just while there are no completed weeks.
    preseason = _build_preseason(client, league_obj, rosters, players, weights, form_window)

    # Trade values look forward, so only the season still being played gets them.
    trade_values = None
    if is_current_season and week_summaries:
        deadline = league_obj["settings"].get("trade_deadline") or 0
        trade_values = build_trade_values(
            weeks_raw,
            rosters,
            players,
            league_obj["roster_positions"],
            weeks_left=max(0, playoff_week_start - 1 - through_week),
            trade_deadline=deadline if 0 < deadline < playoff_week_start else None,
        )

    return SeasonSummary(
        season=season,
        league_name=league_obj["name"],
        teams=teams,
        weeks=week_summaries,
        season_board=season_board,
        playoff_week_start=playoff_week_start,
        through_week=through_week,
        provisional_week=provisional_week_num,
        roster_positions=league_obj["roster_positions"],
        provisional_week_summary=provisional_week_summary,
        preseason=preseason,
        draft=draft_summary,
        weights=weights,
        form_window=form_window,
        league_average_match=league_average_match,
        playoff_odds=playoff_odds,
        playoff_odds_sims=PLAYOFF_SIMS if playoff_odds else 0,
        playoff_teams=league_obj["settings"].get("playoff_teams") or 0,
        playoff_byes=playoff_byes(league_obj["settings"].get("playoff_teams") or 0),
        remaining_weeks=len(remaining),
        acquisitions=grade_acquisitions(transactions_raw, week_summaries, players),
        trade_values=trade_values,
        roster_report=build_roster_report(
            rosters,
            players,
            league_obj["roster_positions"],
            int(league_obj["settings"].get("waiver_budget") or 0),
            transactions_raw,
        ),
    )


@app.command()
def build(
    through: int | None = typer.Option(None, help="Build only through this week."),
    provisional: bool = typer.Option(
        False, help="Also include the in-progress week, excluded from rankings."
    ),
    league: str | None = typer.Option(None, "--league", help="Sleeper league id override."),
    season: str | None = typer.Option(
        None, "--season", help="Season override (must match league)."
    ),
) -> None:
    """Fetch (using the cache), compute, and write site/."""
    config = load_config()
    league_id = resolve_league_id(league, config)
    weights = config.get("weights", DEFAULT_WEIGHTS)
    form_window = config.get("form", {}).get("window", DEFAULT_FORM_WINDOW)
    site_url = config.get("site_url", "")

    with _sleeper_errors_exit_cleanly(), SleeperClient(DATA_DIR) as client:
        season_summary = _build_season_summary(
            client, league_id, season, through, provisional, weights, form_window
        )
        league_obj = client.get_league(league_id)
        past_summaries = []
        for past_id in _walk_previous_league_ids(client, league_obj):
            try:
                past_summaries.append(
                    _build_season_summary(client, past_id, None, None, False, weights, form_window)
                )
            except (SleeperError, httpx.HTTPError):
                continue

    all_summaries = [season_summary, *past_summaries]
    all_seasons = [s.season for s in all_summaries]
    rivalries = build_rivalries(all_summaries)

    render_site(
        season_summary, SITE_DIR, site_url=site_url, all_seasons=all_seasons, rivalries=rivalries
    )
    for s in all_summaries:
        render_site(
            s,
            SITE_DIR / s.season,
            site_url=site_url,
            all_seasons=all_seasons,
            site_root_prefix="../",
            rivalries=rivalries,
        )

    msg = f"Built site/ through week {season_summary.through_week}"
    if season_summary.provisional_week:
        msg += f" (+ provisional week {season_summary.provisional_week})"
    if past_summaries:
        msg += f", plus {len(past_summaries)} past season(s)"
    typer.echo(msg)


@app.command()
def serve(
    port: int = typer.Option(8000, help="Local port to serve site/ on."),
    open_browser: bool = typer.Option(
        False, "--open", help="Open the site in your web browser once it's up."
    ),
) -> None:
    """Serve site/ at http://localhost:<port> for local preview."""
    if not SITE_DIR.exists():
        raise typer.BadParameter("site/ doesn't exist yet -- run `ffpr build` first.")
    handler = functools.partial(http.server.SimpleHTTPRequestHandler, directory=str(SITE_DIR))
    try:
        # Threaded, so a browser holding one keep-alive connection open can't
        # stall every other request; HTTPServer also sets SO_REUSEADDR, so a
        # quick restart doesn't trip over the last run's socket.
        httpd = http.server.ThreadingHTTPServer(("", port), handler)
    except OSError as exc:
        if exc.errno == errno.EADDRINUSE:
            raise typer.BadParameter(
                f"port {port} is already in use -- is another `ffpr serve` running? "
                f"Try --port {port + 1}.",
                param_hint="--port",
            ) from exc
        raise
    url = f"http://localhost:{port}/"
    with httpd:
        typer.echo(f"Serving site/ at {url} (Ctrl+C to stop)")
        if open_browser:
            webbrowser.open(url)
        try:
            httpd.serve_forever()
        except KeyboardInterrupt:
            pass


@app.command()
def blurb(
    week: int | None = typer.Option(None, "--week", help="Week to summarize (default: latest)."),
    league: str | None = typer.Option(None, "--league", help="Sleeper league id override."),
    season: str | None = typer.Option(
        None, "--season", help="Season override (must match league)."
    ),
) -> None:
    """Print a short chat-ready summary for pasting into the league chat."""
    config = load_config()
    league_id = resolve_league_id(league, config)
    weights = config.get("weights", DEFAULT_WEIGHTS)
    form_window = config.get("form", {}).get("window", DEFAULT_FORM_WINDOW)
    site_url = config.get("site_url", "")

    with _sleeper_errors_exit_cleanly(), SleeperClient(DATA_DIR) as client:
        season_summary = _build_season_summary(
            client, league_id, season, week, False, weights, form_window
        )

    if not season_summary.weeks:
        if season_summary.preseason:
            teams = season_summary.teams
            lines = [f"{season_summary.league_name} -- pre-season power rankings"]
            for row in season_summary.preseason[:3]:
                note = " (new owner)" if row.new_owner else ""
                lines.append(f"  {row.rank}. {teams[row.roster_id].name}{note}")
            if site_url:
                lines.append(site_url)
            typer.echo("\n".join(lines))
        else:
            typer.echo(f"{season_summary.league_name}: no completed weeks yet.")
        raise typer.Exit()

    wk = season_summary.weeks[-1]
    teams = season_summary.teams
    awards = wk.awards

    lines = [f"{season_summary.league_name} -- Week {wk.week} recap"]
    high_names = ", ".join(teams[rid].name for rid in awards.highest_score_roster_ids)
    lines.append(f"Top score: {high_names} ({awards.highest_score:.2f})")
    low_names = ", ".join(teams[rid].name for rid in awards.lowest_score_roster_ids)
    lines.append(f"Low score: {low_names} ({awards.lowest_score:.2f})")
    if awards.best_bench:
        bench_names = ", ".join(f"{p.name} ({teams[rid].name})" for rid, p in awards.best_bench)
        lines.append(f"Best bench: {bench_names} ({awards.best_bench_points:.2f})")
    lines.append("Power rankings top 3:")
    for row in wk.power_rankings[:3]:
        lines.append(f"  {row.rank}. {teams[row.roster_id].name} ({row.record})")
    if site_url:
        lines.append(site_url)

    typer.echo("\n".join(lines))
