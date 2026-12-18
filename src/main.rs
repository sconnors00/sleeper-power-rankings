//! `ffpr` command line: build, serve, blurb.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};

use ffpr::build::{render_site, SiteOptions};
use ffpr::config::{resolve_league_id, Config, UsageError, CONFIG_PATH};
use ffpr::pipeline;
use ffpr::serve;
use ffpr::sleeper::{SleeperClient, SleeperError};

const DATA_DIR: &str = "data";
const SITE_DIR: &str = "site";

#[derive(Parser)]
#[command(about = "Sleeper fantasy football power rankings static site generator.")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Fetch (using the cache), compute, and write site/.
    Build {
        /// Build only through this week.
        #[arg(long)]
        through: Option<i64>,
        /// Also include the in-progress week, excluded from rankings.
        #[arg(long, overrides_with = "no_provisional")]
        provisional: bool,
        /// Leave the in-progress week out (the default).
        #[arg(long = "no-provisional", overrides_with = "provisional", hide = true)]
        no_provisional: bool,
        /// Sleeper league id override.
        #[arg(long)]
        league: Option<String>,
        /// Season override (must match league).
        #[arg(long)]
        season: Option<String>,
    },
    /// Serve site/ at http://localhost:<port> for local preview.
    Serve {
        /// Local port to serve site/ on.
        #[arg(long, default_value_t = 8000)]
        port: u16,
        /// Open the site in your web browser once it's up.
        #[arg(long)]
        open: bool,
    },
    /// Print a short chat-ready summary for pasting into the league chat.
    Blurb {
        /// Week to summarize (default: latest).
        #[arg(long)]
        week: Option<i64>,
        /// Sleeper league id override.
        #[arg(long)]
        league: Option<String>,
        /// Season override (must match league).
        #[arg(long)]
        season: Option<String>,
    },
    /// Weird Rules scoring.
    #[command(subcommand)]
    Weird(WeirdCommand),
}

#[derive(Subcommand)]
enum WeirdCommand {
    /// The Tuesday job: lock finished weeks, draw the next rule, save the state.
    Tick {
        /// Sleeper league id override (default: [weird] league_id, then the site's).
        #[arg(long)]
        league: Option<String>,
        /// Pretend it's this UTC time (e.g. 2026-09-08T17:00:00Z).
        #[arg(long)]
        now: Option<String>,
        /// Where the state lives (default: [weird] state_dir, then weird-state/).
        #[arg(long)]
        state_dir: Option<PathBuf>,
    },
    /// Score every rule against finished weeks and print a Markdown report.
    Backtest {
        /// Sleeper league id override (repeat for several seasons).
        #[arg(long)]
        league: Vec<String>,
        /// Also backtest the league's previous season.
        #[arg(long)]
        include_previous: bool,
        /// Only weeks up to this one.
        #[arg(long)]
        through: Option<i64>,
        /// Seeds to draw when checking the draw's constraints.
        #[arg(long, default_value_t = 2000)]
        draw_seeds: u64,
    },
}

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        // A bad invocation exits 2, like other command-line usage errors.
        Err(err) if err.is::<UsageError>() => {
            eprintln!("Error: {err}");
            ExitCode::from(2)
        }
        // Sleeper unreachable (with nothing cached) or the league id unknown:
        // one line saying so, never a backtrace.
        Err(err) if err.is::<SleeperError>() => {
            eprintln!("Error: {err:#}");
            ExitCode::FAILURE
        }
        Err(err) => {
            eprintln!("Error: {err:?}");
            ExitCode::FAILURE
        }
    }
}

fn run(cli: Cli) -> Result<()> {
    match cli.command {
        Command::Build {
            through,
            provisional,
            no_provisional: _,
            league,
            season,
        } => build(through, provisional, league.as_deref(), season.as_deref()),
        Command::Serve { port, open } => {
            let site = Path::new(SITE_DIR);
            if !site.exists() {
                return Err(UsageError(
                    "site/ doesn't exist yet -- run `ffpr build` first.".into(),
                )
                .into());
            }
            serve::serve(site, port, open)
        }
        Command::Blurb {
            week,
            league,
            season,
        } => {
            let config = Config::load(Path::new(CONFIG_PATH))?;
            let league_id = resolve_league_id(league.as_deref(), &config)?;
            let settings = config.settings();
            let client = SleeperClient::new(DATA_DIR);
            let text = pipeline::blurb(&client, &league_id, week, season.as_deref(), &settings)?;
            println!("{text}");
            Ok(())
        }
        Command::Weird(WeirdCommand::Tick {
            league,
            now,
            state_dir,
        }) => {
            let config = Config::load(Path::new(CONFIG_PATH))?;
            let wcfg = &config.weird;
            let league_id =
                match league.or_else(|| wcfg.league_id.clone().filter(|s| !s.is_empty())) {
                    Some(id) => id,
                    None => resolve_league_id(None, &config)?,
                };
            let now = match now {
                Some(text) => ffpr::weird::clock::parse_utc(&text).ok_or_else(|| {
                    UsageError(format!("--now {text}: expected 2026-09-08T17:00:00Z"))
                })?,
                None => ffpr::weird::clock::now(),
            };
            let dir = state_dir.unwrap_or_else(|| wcfg.state_dir());
            let client = SleeperClient::new(DATA_DIR);
            let report = ffpr::weird::job::run_tick(&client, &league_id, wcfg, &dir, now)?;
            for line in &report.changed {
                println!("{line}");
            }
            for line in &report.waiting {
                println!("waiting: {line}");
            }
            if report.changed.is_empty() && report.waiting.is_empty() {
                println!("nothing due");
            }
            Ok(())
        }
        Command::Weird(WeirdCommand::Backtest {
            league,
            include_previous,
            through,
            draw_seeds,
        }) => {
            let config = Config::load(Path::new(CONFIG_PATH))?;
            let mut ids = league;
            if ids.is_empty() {
                ids.push(resolve_league_id(None, &config)?);
            }
            let client = SleeperClient::new(DATA_DIR);
            if include_previous {
                let league: ffpr::raw::League =
                    serde_json::from_value(client.get_league(&ids[0])?)?;
                if let Some(prev) = league.previous_league_id.filter(|p| !p.is_empty()) {
                    ids.push(prev);
                }
            }
            let mut loaded = Vec::new();
            for id in &ids {
                loaded.push(ffpr::weird::backtest::load(&client, id, through)?);
            }
            print!("{}", ffpr::weird::backtest::report(&loaded, draw_seeds));
            Ok(())
        }
    }
}

fn build(
    through: Option<i64>,
    provisional: bool,
    league: Option<&str>,
    season: Option<&str>,
) -> Result<()> {
    let config = Config::load(Path::new(CONFIG_PATH))?;
    let league_id = resolve_league_id(league, &config)?;
    let settings = config.settings();
    let client = SleeperClient::new(DATA_DIR);

    let all = pipeline::build_all(&client, &league_id, season, through, provisional, &settings)?;
    let all_seasons: Vec<String> = all.iter().map(|s| s.season.clone()).collect();
    let rivalries = ffpr::compute::rivalries::build_rivalries(&all);

    let site = PathBuf::from(SITE_DIR);
    let weird = ffpr::weird::job::load_site(
        &client,
        &config.weird,
        &league_id,
        &config.weird.state_dir(),
    )
    .context("building the Weird Rules tab")?;
    let opts_root = SiteOptions {
        all_seasons: &all_seasons,
        site_root_prefix: "",
        rivalries: &rivalries,
        weird: weird.as_ref(),
    };
    render_site(&all[0], &site, &opts_root)?;
    for s in &all {
        let dir = site.join(&s.season);
        let opts = SiteOptions {
            all_seasons: &all_seasons,
            site_root_prefix: "../",
            rivalries: &rivalries,
            weird: None,
        };
        render_site(s, &dir, &opts).with_context(|| format!("rendering {}", dir.display()))?;
    }

    let current = &all[0];
    let past = all.len() - 1;
    let mut msg = format!("Built site/ through week {}", current.through_week);
    if let Some(week) = current.provisional_week {
        msg.push_str(&format!(" (+ provisional week {week})"));
    }
    if past > 0 {
        msg.push_str(&format!(", plus {past} past season(s)"));
    }
    println!("{msg}");
    Ok(())
}
