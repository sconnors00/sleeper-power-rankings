import copy

import pytest

from ffpr.cli import _build_season_summary
from ffpr.sleeper import SleeperError

WEIGHTS = {"win_pct": 0.30, "allplay_pct": 0.25, "pf_norm": 0.30, "form_norm": 0.15}


class FakeClient:
    """Serves the week-5 fixture as every played week up to `played`; later
    weeks come back scheduled but unplayed (every roster on 0.0)."""

    def __init__(self, league, rosters, users, players, matchups, played, state_week):
        self.league, self.rosters, self.users, self.players = league, rosters, users, players
        self.matchups, self.played, self.state_week = matchups, played, state_week

    def get_state(self):
        return {"season": self.league["season"], "week": self.state_week}

    def get_league(self, league_id):
        if league_id != self.league["league_id"]:
            raise SleeperError("no previous league in this fake")
        return self.league

    def get_rosters(self, league_id, season):
        return self.rosters

    def get_users(self, league_id, season):
        return self.users

    def get_players(self):
        return self.players

    def get_matchups(self, league_id, season, week, *, completed):
        raw = copy.deepcopy(self.matchups)
        if week > self.played:
            for m in raw:
                m["points"] = 0.0
                m["custom_points"] = None
                m["starters_points"] = [0.0 for _ in m.get("starters_points") or []]
                m["players_points"] = dict.fromkeys(m.get("players_points") or {}, 0.0)
        return raw

    def get_transactions(self, league_id, season, week, *, completed):
        return []

    def get_draft(self, draft_id):
        raise SleeperError("no draft in this fake")

    def get_draft_picks(self, draft_id, *, completed):
        raise SleeperError("no draft in this fake")


@pytest.fixture
def fake(league, rosters, users, players, matchups_week5):
    return FakeClient(league, rosters, users, players, matchups_week5, played=3, state_week=3)


def _summary(client, league, through):
    return _build_season_summary(
        client, league["league_id"], None, through, False, WEIGHTS, form_window=3
    )


def test_full_build_shows_the_official_record(fake, league, rosters):
    summary = _summary(fake, league, None)
    assert summary.through_week == 3
    official = {
        r["roster_id"]: f"{r['settings']['wins']}-{r['settings']['losses']}" for r in rosters
    }
    for row in summary.weeks[-1].power_rankings:
        assert row.record == official[row.roster_id]


def test_through_keeps_the_record_as_of_that_week(fake, league):
    # rosters.settings holds today's record; a build cut short at week 1
    # must not show it next to week 1's rankings.
    summary = _summary(fake, league, 1)
    assert summary.through_week == 1
    assert {row.record for row in summary.weeks[-1].power_rankings} == {"1-0", "0-1"}


def test_through_past_the_last_played_week_stops_at_it(
    league, rosters, users, players, matchups_week5
):
    # Week 4 is scheduled but unplayed; --through 6 must not rank it as a 0-0 tie.
    client = FakeClient(league, rosters, users, players, matchups_week5, played=3, state_week=6)
    summary = _summary(client, league, 6)
    assert summary.through_week == 3
    assert [w.week for w in summary.weeks] == [1, 2, 3]
