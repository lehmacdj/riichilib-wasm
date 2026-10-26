//! CLI adapter only; analysis and report construction live in libriichi.
use clap::builder::RangedU64ValueParser;
use riichi::algo::discard_ev::{MAX_HORIZON, MAX_NODES, MAX_WORK, Request, analyze, tile_name};
use riichi::hand::hand_with_aka;
use std::fmt::Write;

/// Argument ids of the flags below that mean nothing without
/// --fractal. Checked by hand: clap's `requires` stops applying
/// once an argument --fractal conflicts with (e.g. --value) is
/// present.
pub const FRACTAL_ONLY: [&str; 7] = [
    "horizon",
    "visible",
    "pool",
    "json",
    "max_work",
    "max_nodes",
    "no_red_fives",
];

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
        default_value_t = Request::default().horizon,
        value_parser = clap::value_parser!(u8).range(1..=MAX_HORIZON as i64)
    )]
    pub horizon: u8,
    /// Other known tiles, excluding hand and dora indicators.
    #[arg(long)]
    pub visible: Option<String>,
    /// Exact unseen pool, already excluding all known tiles.
    #[arg(long)]
    pub pool: Option<String>,
    /// Print the --fractal report as versioned JSON, including
    /// each discard's branch geometry, instead of the table
    #[arg(long)]
    pub json: bool,
    /// Search budget: how many search steps the exact analysis
    /// may take before it gives up with an error (never a
    /// partial ranking), at most 10000000
    #[arg(
        long,
        default_value_t = Request::default().max_work,
        value_parser = RangedU64ValueParser::<usize>::new().range(1..=MAX_WORK as u64)
    )]
    pub max_work: usize,
    /// Branch nodes per discard in the --json geometry, at most
    /// 4096; past it branches are grouped. JSON only: changes neither the
    /// analysis nor the table
    #[arg(
        long,
        default_value_t = Request::default().max_nodes,
        value_parser = RangedU64ValueParser::<usize>::new().range(1..=MAX_NODES as u64)
    )]
    pub max_nodes: usize,
    /// Use four ordinary fives per suit instead of three ordinary + one red.
    #[arg(long)]
    pub no_red_fives: bool,
}

/// Seat and round are wind tile ids (27-30); `dora` has already
/// been checked as tiles.
pub fn run(
    hand: &str,
    opts: &Options,
    dora: Option<&str>,
    seat: Option<u8>,
    round: Option<u8>,
) -> Result<String, String> {
    let tiles = hand_with_aka(hand).map_err(|e| format!("invalid hand {hand:?}: {e}"))?;
    let count: u32 = tiles.iter().map(|&n| u32::from(n)).sum();
    if count != 14 {
        return Err(format!(
            "got {count} tiles; --fractal needs 14 (a hand that has just drawn)"
        ));
    }
    if opts.no_red_fives && tiles[34..].iter().any(|&n| n > 0) {
        return Err(
            "the hand holds a red five (0m/0p/0s) but --no-red-fives says there \
             are none: write it as a plain 5 or drop --no-red-fives"
                .to_owned(),
        );
    }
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
        request.seat = tile_name(v.into());
    }
    if let Some(v) = round {
        request.round = tile_name(v.into());
    }
    let report = analyze(&request).map_err(|e| flag_names(&format!("{e:#}")))?;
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

/// The engine names request fields, which is what a JSON caller
/// sends; a CLI user typed flags, so say those instead.
fn flag_names(message: &str) -> String {
    const FLAGS: [(&str, &str); 5] = [
        ("max_work", "--max-work"),
        ("horizon", "--horizon"),
        ("dora_indicators", "--dora"),
        ("visible", "--visible"),
        ("pool", "--pool"),
    ];
    let word = |c: char| c.is_alphanumeric() || c == '_' || c == '-';
    let mut out = String::new();
    let mut rest = message;
    while let Some(start) = rest.find(|c: char| word(c)) {
        out.push_str(&rest[..start]);
        rest = &rest[start..];
        let end = rest.find(|c: char| !word(c)).unwrap_or(rest.len());
        let token = &rest[..end];
        out.push_str(
            FLAGS
                .iter()
                .find(|(field, _)| *field == token)
                .map_or(token, |(_, flag)| flag),
        );
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn engine_errors_name_flags_not_fields() {
        assert_eq!(
            flag_names("exceeded max_work=5; lower horizon, dora_indicators 2"),
            "exceeded --max-work=5; lower --horizon, --dora 2"
        );
        assert_eq!(flag_names("unseen visible_tiles"), "unseen visible_tiles");
    }
}
