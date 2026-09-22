//! CLI adapter only; analysis and report construction live in libriichi.
use riichi::algo::discard_ev::{Request, analyze};
use std::fmt::Write;

#[derive(clap::Args, Debug, Default)]
pub struct Options {
    /// Exact closed self-draw EV per discard, with fractal geometry.
    #[arg(long, conflicts_with_all = ["open", "value", "yaku", "mg", "pg"])]
    pub fractal: bool,
    /// Own draws to search (default 2; exact search can grow rapidly).
    #[arg(long, requires = "fractal")]
    pub horizon: Option<u8>,
    /// Other known tiles, excluding hand and dora indicators.
    #[arg(long, requires = "fractal")]
    pub visible: Option<String>,
    /// Exact unseen pool, already excluding all known tiles.
    #[arg(long, requires = "fractal")]
    pub pool: Option<String>,
    /// Emit the versioned report including nested branch geometry.
    #[arg(long, requires = "fractal")]
    pub json: bool,
    #[arg(long, requires = "fractal")]
    pub max_work: Option<usize>,
    #[arg(long, requires = "fractal")]
    pub max_nodes: Option<usize>,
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
    if let Some(v) = opts.horizon {
        request.horizon = v;
    }
    if let Some(v) = opts.max_work {
        request.max_work = v;
    }
    if let Some(v) = opts.max_nodes {
        request.max_nodes = v;
    }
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
