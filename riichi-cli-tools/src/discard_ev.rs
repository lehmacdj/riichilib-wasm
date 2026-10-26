//! CLI adapter only; analysis and report construction live in libriichi.
use clap::builder::RangedU64ValueParser;
use riichi::algo::discard_ev::{MAX_HORIZON, MAX_NODES, MAX_WORK, Request, analyze};
use std::fmt::Write;

#[derive(clap::Args, Debug)]
#[command(next_help_heading = "Discard EV (--fractal)")]
pub struct Options {
    /// Rank discards by exact closed self-draw EV instead of
    /// reading the hand's shapes (branch geometry in --json).
    /// Needs a 14-tile hand, one that has just drawn
    #[arg(long, conflicts_with_all = ["open", "value", "yaku", "mg", "pg"])]
    pub fractal: bool,
    /// Own draws to search, 1-6. Exact search grows rapidly: past 3
    /// draws it usually exceeds even the largest --max-work.
    /// --turn does not apply here
    #[arg(
        long,
        requires = "fractal",
        default_value_t = Request::default().horizon,
        value_parser = clap::value_parser!(u8).range(1..=MAX_HORIZON as i64)
    )]
    pub horizon: u8,
    /// Other known tiles, excluding hand and dora indicators.
    #[arg(long, requires = "fractal")]
    pub visible: Option<String>,
    /// Exact unseen pool, already excluding all known tiles.
    #[arg(long, requires = "fractal")]
    pub pool: Option<String>,
    /// Print the --fractal report as versioned JSON, including
    /// each discard's branch geometry, instead of the table
    #[arg(long, requires = "fractal")]
    pub json: bool,
    /// Search budget: how many search steps the exact analysis
    /// may take before it gives up with an error (never a
    /// partial ranking), at most 10000000
    #[arg(
        long,
        requires = "fractal",
        default_value_t = Request::default().max_work,
        value_parser = RangedU64ValueParser::<usize>::new().range(1..=MAX_WORK as u64)
    )]
    pub max_work: usize,
    /// Branch nodes per discard in the --json geometry, at most
    /// 4096; past it branches are grouped. JSON only: changes neither the
    /// analysis nor the table
    #[arg(
        long,
        requires = "fractal",
        default_value_t = Request::default().max_nodes,
        value_parser = RangedU64ValueParser::<usize>::new().range(1..=MAX_NODES as u64)
    )]
    pub max_nodes: usize,
    /// Use four ordinary fives per suit instead of three ordinary + one red.
    #[arg(long, requires = "fractal")]
    pub no_red_fives: bool,
}

pub fn run(
    hand: &str,
    opts: &Options,
    dora: Option<&str>,
    seat: Option<&str>,
    round: Option<&str>,
) -> Result<String, String> {
    let mut request = Request {
        hand: hand.into(),
        ..Request::default()
    };
    if let Some(v) = &opts.visible {
        request.visible.clone_from(v);
    }
    request.pool.clone_from(&opts.pool);
    request.horizon = opts.horizon;
    request.max_work = opts.max_work;
    request.max_nodes = opts.max_nodes;
    if opts.no_red_fives {
        request.red_fives = [0; 3];
    }
    if let Some(v) = dora {
        request.dora_indicators = v.into();
    }
    if let Some(v) = seat {
        request.seat = v.into();
    }
    if let Some(v) = round {
        request.round = v.into();
    }
    let report = analyze(&request).map_err(|e| format!("{e:#}"))?;
    if opts.json {
        return serde_json::to_string_pretty(&report).map_err(|e| e.to_string());
    }
    let mut out = format!(
        "Exact closed self-draw EV · {} own draws · {} unseen tiles\n",
        request.horizon, report.unseen_tiles
    );
    out.push_str("discard  shanten  ukeire      win    EV points   win payoff\n");
    for c in &report.candidates {
        let _ = writeln!(
            out,
            "{:>7}  {:>7}  {:>6}  {:>6.2}%  {:>11.2}  {:>11.0}",
            c.discard,
            c.shanten,
            c.ukeire,
            c.win_probability * 100.,
            c.ev,
            c.mean_win_points
        );
    }
    for assumption in &report.assumptions {
        let _ = writeln!(out, "{assumption}");
    }
    Ok(out)
}
