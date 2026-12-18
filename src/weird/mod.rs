//! Weird Rules: each week a drawn rule replaces normal scoring. `rules` is
//! the catalogue, `engine` the pure scoring, `draw` the seeded weekly draw,
//! `data` the Sleeper/nflverse inputs and `backtest` the evaluation report.

pub mod backtest;
pub mod clock;
pub mod data;
pub mod draw;
pub mod engine;
pub mod job;
pub mod rules;
pub mod state;
pub mod tick;
