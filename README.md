# sleeper-power-rankings (ffpr)

A small Rust tool that pulls a Sleeper fantasy football league from the
[Sleeper API](https://docs.sleeper.com) and builds a static, mobile-first web
page: power rankings, weekly awards, a season scoring board, and a handful of
Chart.js charts. No servers, no logins, no frontend framework -- plain
HTML/CSS/JS, rebuilt from scratch on every run and hosted with GitHub Pages.

## Setup

Requires a stable [Rust toolchain](https://rustup.rs) (1.88 or newer).

```bash
git clone https://github.com/sconnors00/sleeper-power-rankings.git
cd sleeper-power-rankings
cargo build --release   # produces target/release/ffpr
```

### Finding a Sleeper league ID

- Open the league in the Sleeper app or at `sleeper.com/leagues/<id>/...` --
  the number in the URL is the league ID.
- Or, via the API: `GET /user/<username>` to get your `user_id`, then
  `GET /user/<user_id>/leagues/nfl/<season>` to list your leagues for that
  season.

Set the league ID in `config.toml` (`league_id`), or override per-run with
`--league`, or set the `SLEEPER_LEAGUE_ID` environment variable (checked in
that order of precedence: `--league` > env var > `config.toml`).

## Usage

```bash
ffpr build              # build site/ through the latest completed week
ffpr build --through 8  # build only through week 8 (or the last played week, if earlier)
ffpr build --provisional  # also include the in-progress week (excluded from rankings)
ffpr serve              # preview at http://localhost:8000
ffpr serve --open       # ...and open it in your browser (--port to change the port)
ffpr blurb              # print a chat-ready recap of the latest week

# ffpr is target/release/ffpr; or run it straight from the source tree:
cargo run --release -- build
```

`build` and `blurb` accept `--league <id>` and `--season <year>` overrides.

If Sleeper can't be reached (and nothing is cached), or doesn't recognise
the league id, `build` and `blurb` print a one-line error and exit with
status 1.

Raw Sleeper API responses are cached under `data/<season>/raw/` (gitignored).
Past seasons are served from that cache and never refetched; the current
season's weeks and league/roster/user data are refetched on every build
(stat corrections and waivers keep changing a week after its games), falling
back to the cache when the network is unavailable, so builds work offline
once cached. The `data/players_nfl.json` cache (the ~13 MB player map)
refreshes at most once a day, per Sleeper's guidance.

## Getting around the site

- **Previous / next week** -- every week page (Preseason and Season recap
  included) has links to the weeks either side, and the left/right arrow
  keys follow them (unless a wide table you just clicked would scroll
  instead). The week picker opens on the page you're on.
- **My team** -- pick your team from the "My team" menu at the end of the
  nav and its row is highlighted in every per-team table (rankings,
  position ranks, lineups, roster moves, season board, playoff and championship odds, draft,
  trades, player values, FAAB). The choice is remembered in the browser
  (`localStorage`), carries over to past seasons (roster ids are stable
  across renewals), and is the fallback team for the trade calculator and
  the season chart. Needs JS; without it the menu stays hidden.
- **Sortable tables** -- tap a column header in the rankings, position
  ranks, lineup, season board, playoff and championship odds, pickups, draft, projected
  lineups, player values and FAAB tables to sort by it; tap again to
  reverse, a third time for the original order. Blank cells (a new team's
  rank change, a player with no games yet) always sort last. Without JS
  the tables keep their built order.

## Tuning the power rankings

Weights and the "form" (recent performance) window live in `config.toml`:

```toml
[weights]
win_pct = 0.30
allplay_pct = 0.25
pf_norm = 0.30
form_norm = 0.15

[form]
window = 3
```

`score = Σ weight × component`, ranked descending. See the build spec
(`sleeper-power-rankings-prompt.md`) for exactly how each component is
computed.

### Pre-season rankings ("Week 0")

Pre-season power rankings -- last season's final power-ranking order (via
`previous_league_id`), carried over by roster -- always live at
`weeks/week-0.html` ("Preseason" in the week dropdown), from before Week 1
through the rest of the season, not just during the offseason. Before any
week completes it's also the site's landing page. Sleeper keeps roster ids
stable across league renewals, so in a keeper league the roster is the
continuous entity even when an owner changes (those get a "new owner"
badge; the reigning champ gets a trophy).

### Draft grades

`draft.html` grades the auction: each pick's surplus is its market value
(from the league's own price-vs-rank curve, fitted to the auction's
non-keeper prices) minus the price paid, summed per team and mapped to a
letter grade by z-score. Keepers are listed but excluded -- their prices come
from keeper rules, not open bidding. League-wide biggest steals and overpays
round out the page. Requires a completed auction draft; snake drafts are
skipped.

### Roster moves

Each week page ends with a "Roster moves" table:
every team's adds and drops that week, sourced from Sleeper's transactions
log for that week (waivers with the FAAB bid, free agent pickups, trades).
Failed transactions (an outbid claim, a vetoed trade) never happened, so
they're excluded.

### Rosters and FAAB

`rosters.html` ("Rosters" in the nav) lists every team's lineup (with slot
names), bench, IR and taxi squad, FAAB remaining and spent, and the waiver
bids each team won. The same data is served as `rosters.json` next to it
(`site/rosters.json`, and `site/<year>/rosters.json` per season) for scripts:
stable keys and ordering, no timestamps.

```bash
curl -s https://sconnors00.github.io/sleeper-power-rankings/rosters.json \
  | jq '.teams[] | {team_name, faab_remaining: .faab.remaining}'
```

FAAB remaining is `waiver_budget` minus each roster's `waiver_budget_used`, so
it includes FAAB traded between teams. It's 0 for leagues without a FAAB
budget.

### Trade calculator and analyzer

`trades.html` ("Trades" in the nav) has:

- **Trade calculator** -- pick two teams, tap the players each sends, and
  get a verdict (fair / slight edge / favors / lopsided), a lineup-fit line,
  each team's starting lineup before and after played out over every week
  left (byes, injuries, the drop or waiver pickup the deal forces, playoff
  weeks weighted by that team's playoff odds), the healthy-lineup swaps,
  players that would even a one-sided deal, and a shareable link
  (`trades.html#trade=<roster>:<players>/<roster>:<players>`). It runs in the
  browser from `data.js`; the lineup and verdict logic mirror
  `compute::matchups::best_lineup` and `compute::trades::trade_verdict`.
- **This season's trades** -- each trade graded on points scored since
  (players' starts for their new team) and on the value of what each side
  received, going forward.
- **Projected lineups** -- every team's best projected lineup, ranked
  overall and position by position, to spot who needs what.
- **Player values** -- every rostered player, by position.

A player's value is his projected points per week above a replacement-level
starter at his position. The projection blends his scoring this season with
what his Sleeper `search_rank` implies at his position (a fit over this
league's own results), counting the ranking as `PRIOR_GAMES` (5) games of
evidence. Replacement level comes from filling every team's starting slots
(`roster_positions`, flex and superflex included) from the league-wide pool.
That surplus is scaled by the share of the weeks left, through the fantasy
championship, that he's expected to play: byes come from Sleeper's NFL
schedule (`api.sleeper.com/schedule/nfl/regular/<season>`, best-effort and
cached), and `injury_status` costs him next week (Out, or a discount for
Questionable/Doubtful) or the next four (IR, PUP). Playoff weeks count by
the share of the league that makes the playoffs.
Everything is Sleeper data only: no outside rankings or projections.
Draft picks aren't valued.
The calculator appears for the current season once a week is complete; past
seasons keep a history-only Trades page.

### Season recap ("Week N+1")

Once the regular season is fully built, a recap page appears one week past
the last regular-season week (`weeks/week-<playoff_week_start>.html`,
"Season recap" in the dropdown -- week 15 for a 14-week regular season):
highest/lowest scoring team, highest/lowest scoring active (starting) player,
highest bench player, and the season's closest game and biggest blowout.
Regular season only.

### Playoffs

Once the regular season is over, `playoffs.html` ("Playoffs" in the nav, and
after the last week in the week dropdown) lists every matchup of the
championship bracket by round, with seeds, scores, byes and the 3rd- and
5th-place games. The round being played is also at the top of the Latest page.
The bracket is Sleeper's. Sleeper can take days after the games to fill in the
next round, so until it does the matchups are worked out from the scores
(re-seeded if the league re-seeds; a tie goes to the better seed) and marked
as such. The consolation bracket isn't shown. Past seasons get the page too.

### Past seasons

`ffpr build` always walks the league's `previous_league_id` chain and builds
every past season too, each into its own `site/<year>/` (fully
self-contained: own `data.js`, own `static/`), alongside the current season
at `site/` root. Every page gets a "Season" dropdown in the header
for jumping between years. Past seasons build with their own draft grades
(if that season had a completed auction) and their own Week 0 pre-season
rankings (if there was a season before them), but never a provisional week,
playoff or championship odds or a trade calculator -- those only make sense for the current,
in-progress season.

## Weird Rules

A second scoreboard, on its own tab ("Weird Rules" in the nav), for a league
where each week a drawn rule replaces normal scoring. The rest of the site is
unchanged. The code is in `src/weird/`:

- `rules.rs`: the 25 rules as data (description, strategy hint, playoff-safe,
  needs raw stats, needs an opponent).
- `engine.rs`: pure scoring. Lineups (Sleeper's ordered starters and their
  points), nflverse raw stats, the NFL schedule and player details go in.
  Rule scores, a per-player breakdown, winners (a tie goes to whoever would
  have won under normal scoring) and commissioner-editor values come out.
  `static/weird.js` is the browser copy of the live rules for the live
  scoreboard. `tests/fixtures/weird_vectors.json` holds the shared test
  cases that `cargo test` and `node --test tests/js/` both check.
- `draw.rs`: the seeded, logged weekly draw without replacement.
  - Playoff weeks skip the rules that aren't playoff-safe.
  - Jersey Roulette is redrawn on weeks with 6+ NFL teams on bye.
  - Week 18 is a free-for-all Chaos Bowl under a rule nobody has played yet
    that works without an opponent.
- `tick.rs`, `state.rs`: the Tuesday job.
  - At 12:00 PM ET it locks the week that just finished (once every game is
    final and, for raw-stat rules, nflverse has the stats).
  - Then it draws the next week's rule and fixes every rostered player's
    details (jersey number, rookie status, draft round) as of the draw.
  - Locked results are never recomputed.
- `data.rs`: inputs from Sleeper, nflverse (`stats_player_week_<season>.csv`,
  `games.csv`) and DynastyProcess's Sleeper-to-NFL player id map, cached under
  `data/nflverse/`.

```bash
ffpr weird tick                       # lock and draw whatever is due, save weird-state/
ffpr weird tick --now 2026-09-08T17:00:00Z   # as if it were then
ffpr weird backtest --include-previous       # every rule on every finished week, as Markdown
```

Configuration is `[weird]` in `config.toml`:
- `enabled`;
- `league_id` (defaults to the site's league);
- `state_dir`;
- `price_target`;
- `seed` (testing only).

**The real league's seed must be secret:** set it as the `WEIRD_SEED`
repository secret. The state publishes only its SHA-256, so the draws can be
checked once the seed is revealed after the season. A state file refuses a
different seed from the one it started with.

**In CI**, `build.yml` checks out the `weird-data` branch (it's created on
first use) into `weird-state/`, runs the tick, commits any change back to
`weird-data`, then builds the site from it.
- The workflow therefore needs `contents: write`.
- Tuesday runs at 16:41 and 17:41 UTC cover noon ET in both daylight and
  standard time.
- If the tick fails, the deploy still goes ahead from the last saved state.

The tab's pages:
- `weird/index.html`: this week's rule, the live scoreboard (polls Sleeper
  every 90 seconds during the week's games) and the rule preview;
- `standings.html`: rule-week W/L, normal-scoring points for and against,
  and the playoff picture;
- `history.html`: each week's rule, results and draw log, and every rule's
  status;
- `week-N.html`: locked breakdowns;
- `commish.html`: the numbers to enter in Sleeper's commissioner score
  editor.

The latest backtest report is `docs/weird-rules-backtest.md`.

## Weekly flow

A GitHub Actions schedule rebuilds and republishes the site every Tuesday
morning automatically. To trigger a build manually, go to **Actions > Build
and deploy site > Run workflow** in this repo. Nothing is ever committed back
to the repo -- every run rebuilds `site/` from scratch from the Sleeper API.

## GitHub setup (one-time, manual)

This repo ships `.github/workflows/build.yml`, which runs the tests, builds the
release binary, runs `ffpr build`, and publishes `site/` to GitHub Pages (a
failing test stops the deploy). You need to configure
two things in the GitHub UI:

1. **Repo secret** -- **Settings > Secrets and variables > Actions > New
   repository secret**:
   - Name: `SLEEPER_LEAGUE_ID`
   - Value: `1378825622272356352` (the 2026 league)

2. **Pages source** -- **Settings > Pages** -- under "Build and deployment",
   set **Source** to **GitHub Actions** (not "Deploy from a branch"). No
   further config needed there; the workflow handles the deploy.

Once both are set, run the workflow once manually (**Actions > Build and
deploy site > Run workflow**) to publish the first version. The site will be
at `https://sconnors00.github.io/sleeper-power-rankings/` (already set as
`site_url` in `config.toml`).

Note: GitHub Actions' `schedule` cron is UTC-only (no timezone support), so
the workflow is pinned to `11:41 UTC` Tuesdays (with a `15:41 UTC` backstop
run), which is 7:41am during EDT and drifts to 6:41am during EST (the US DST
boundary). Adjust the cron in `.github/workflows/build.yml` if you want it
exact year-round.

Because `site/` is fully self-contained (relative asset paths, no absolute
domain references), the same output can also be rsynced to nginx on the
homelab instance instead of using Pages, if you ever want to skip Pages
entirely.

## Development

```bash
cargo test                            # unit, compute, cache, render and CLI tests
cargo clippy --all-targets -- -D warnings
cargo fmt --all                       # format (CI checks with --check)
```

`tests/fixtures/` holds real (trimmed) Sleeper API responses from one week of
a past season so the computations and pages can be tested without hitting the
network. The CLI tests run the real binary against a local stand-in for the
Sleeper API that serves those fixtures. `tests/fixtures/tls/` is a throwaway test CA and
127.0.0.1 certificate (private key included, trusted nowhere else) for the
HTTPS test.

`SLEEPER_API_BASE` and `SLEEPER_SCHEDULE_BASE` override the API root and the NFL
schedule root, which is how those tests (and any offline mirror) point the
build somewhere else.

Requests honour the usual `HTTPS_PROXY` / `HTTP_PROXY` / `ALL_PROXY` and
`NO_PROXY` environment variables, as the Python version (httpx) did. Behind a
proxy that re-signs TLS, point `SSL_CERT_FILE` (a PEM bundle) or `SSL_CERT_DIR`
at its CA certificate; it is trusted alongside the bundled roots.

### Layout

```
src/
  main.rs       # the ffpr command line (build, serve, blurb)
  pipeline.rs   # fetches and assembles a season, best-effort where it can be
  sleeper.rs    # read-only API client with the raw-response cache under data/
  raw.rs        # typed views of the Sleeper responses
  models.rs     # the computed season: teams, weeks, board, trades, rosters
  compute/      # pure functions: awards, rankings, playoffs, trades, drafts
  build/        # renders site/: page contexts, data.js, rosters.json, templates
  pyrand.rs     # Python's random module, so simulated odds match exactly
  pyjson.rs     # Python's json.dumps formatting, so data.js matches byte for byte
templates/      # Jinja2-syntax pages, rendered by minijinja (compiled in)
static/         # style.css and app.js (compiled in, copied into site/)
tests/          # integration tests and fixtures
```

The templates and static files are embedded in the binary at compile time, so
`site/` is self-contained and the binary runs from any directory.

### Changing the look

- **Colors and spacing** are tokens at the top of `static/style.css`: the
  light theme, then the dark theme written twice (once for "follow the OS",
  once for the header's theme button). `the_dark_theme_tokens_stay_in_sync`
  (`tests/build.rs`) fails if the two dark blocks drift apart. The charts in
  `static/app.js` read the same tokens, so a palette change is made in one
  place. Team colors come from
  `TEAM_COLORS_LIGHT` / `TEAM_COLORS_DARK` in `src/compute/mod.rs`.
- **Pages** are one list in `render_site` (`src/build/mod.rs`): path,
  template, page context (built in `src/build/context.rs`). The nav at the
  top of `templates/base.html` shows a page only if this season's build made
  it, and a page highlights its own nav entry
  with `{% set active_page = "<key>" %}`. A page that draws charts sets
  `{% set uses_charts = true %}` (or `uses_data` for the trade calculator) so
  only it loads Chart.js and `data.js`.
- **Shared pieces** are macros in `templates/_macros.html`: team cells and
  badges, rank badges, award and record tiles, section headings with their
  "How this works" link, position cells, percentage bars, jump links, charts
  and the week pager. Templates import them with
  `{% import "_macros.html" as ui with context %}`. A chart is
  `ui.chart("<canvas id>", "<description for screen readers>")` plus a
  renderer with the same id in `app.js`.
- Every top-level `<section>` in a page renders as a card (`class="bare"` for
  a heading over a grid of tiles); wrap two in `<div class="card-row">` to put
  them side by side on wide screens. Add `class="num"` to a numeric column's
  `<th>` and `<td>`s to right-align it. A table of sentences gets
  `class="table-stack"` and a `data-label` on each cell, and becomes a stack of
  labelled rows on phones.
- Templates are rendered by minijinja, which reads Jinja2 syntax but has no
  Python methods: `src/build/env.rs` adds the two the templates call
  (`dict.get`, `list.index`) and the `fmt2`, `pct`, `thousands` and `xmlattr`
  filters.
