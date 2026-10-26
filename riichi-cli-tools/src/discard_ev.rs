//! CLI adapter only; analysis and report construction live in libriichi.
use crate::format_shanten;
use clap::builder::RangedU64ValueParser;
use riichi::algo::discard_ev::{
    LiveTile, MAX_HORIZON, MAX_NODES, MAX_WORK, Report, Request, analyze, tile_name,
};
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
        let json = serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?;
        return Ok(json + "\n");
    }
    let mut out = format!("Analyzing: {hand}\n");
    out.push_str(&header(
        &request,
        opts,
        &report,
        seat.is_none(),
        round.is_none(),
    ));
    if let Some(points) = report.tsumo_points {
        let _ = writeln!(
            out,
            "Already complete: a tsumo as it stands pays {points:.0}; \
             the table ranks breaking it instead"
        );
    }
    if report.best_win_probability == 0. {
        let _ = write!(
            out,
            "No discard can win within {} own draw{}",
            request.horizon,
            if request.horizon == 1 { "" } else { "s" }
        );
        // Each draw removes at most one tile of the distance.
        let nearest = report.candidates.iter().map(|c| c.shanten).min();
        if let Some(shanten) = nearest.filter(|&s| s + 1 > request.horizon as i8) {
            let _ = write!(
                out,
                ": the nearest discard leaves the hand {}, at least {} draws from a win",
                format_shanten((shanten + 1) as u16),
                shanten + 1
            );
        }
        out.push('\n');
    }
    let _ = writeln!(
        out,
        "{:>7}  {:<10} {:>7}  {:>9}  {:>7}  uke",
        "discard", "hand", "win", "EV", "payoff"
    );
    for c in &report.candidates {
        let payoff = if c.win_probability > 0. {
            format!("{:.0}", c.mean_win_points)
        } else {
            "—".to_owned()
        };
        let _ = writeln!(
            out,
            "{:>7}  {:<10} {:>6.2}%  {:>9.2}  {:>7}  {}",
            c.discard,
            format_shanten((c.shanten + 1) as u16),
            c.win_probability * 100.,
            c.ev,
            payoff,
            format_live(&c.improving_tiles, c.ukeire)
        );
    }
    for assumption in &report.assumptions {
        let _ = writeln!(out, "{assumption}");
    }
    Ok(out)
}

/// The context line above the table, in the reading list's
/// style: what was assumed, then what the analysis is blind to.
fn header(
    request: &Request,
    opts: &Options,
    report: &Report,
    no_seat: bool,
    no_round: bool,
) -> String {
    let mut context = vec![
        "closed self-draw".to_owned(),
        format!("seat {}", wind_letter(&request.seat)),
        format!("round {}", wind_letter(&request.round)),
    ];
    if !request.dora_indicators.is_empty() {
        context.push(format!("dora {}", request.dora_indicators));
    }
    context.push(
        if opts.no_red_fives {
            "no red fives"
        } else {
            "red fives"
        }
        .to_owned(),
    );
    if !request.visible.is_empty() {
        context.push(format!("visible {}", request.visible));
    }
    if let Some(pool) = &request.pool {
        context.push(format!("pool {pool}"));
    }
    let mut out = format!("Discards ({}), best EV first", context.join(", "));
    let assumed: Vec<String> = [
        (no_seat, "seat", &request.seat),
        (no_round, "round", &request.round),
    ]
    .into_iter()
    .filter(|&(missing, _, _)| missing)
    .map(|(_, name, wind)| format!("{name} {}", wind_letter(wind)))
    .collect();
    if !assumed.is_empty() {
        let _ = write!(
            out,
            "  [no --seat/--round given: assumed {}]",
            assumed.join(", ")
        );
    }
    if request.dora_indicators.is_empty() {
        out.push_str("  [no dora given: priced without dora]");
    }
    let _ = writeln!(
        out,
        "\n{} own draw{} from {} unseen tiles",
        request.horizon,
        if request.horizon == 1 { "" } else { "s" },
        report.unseen_tiles
    );
    out
}

/// A request's wind (`S` or `2z`) as the letter a player says.
fn wind_letter(wind: &str) -> &str {
    match wind {
        "1z" => "E",
        "2z" => "S",
        "3z" => "W",
        "4z" => "N",
        other => other,
    }
}

/// Live tiles as the tree writes acceptance, `369s×11`. A red
/// five is a five here: drawing it advances the hand the same.
fn format_live(tiles: &[LiveTile], count: u16) -> String {
    if tiles.is_empty() {
        return "-".to_owned();
    }
    let mut out = String::new();
    for suit in ['m', 'p', 's', 'z'] {
        let mut digits: Vec<char> = tiles
            .iter()
            .filter(|t| t.tile.ends_with(suit))
            .map(|t| {
                t.tile
                    .chars()
                    .next()
                    .map_or('?', |d| if d == '0' { '5' } else { d })
            })
            .collect();
        digits.sort_unstable();
        digits.dedup();
        if !digits.is_empty() {
            out.extend(digits);
            out.push(suit);
        }
    }
    format!("{out}×{count}")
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

    fn table(hand: &str) -> String {
        let opts = Options {
            fractal: true,
            horizon: 1,
            visible: None,
            pool: None,
            json: false,
            max_work: MAX_WORK,
            max_nodes: 1,
            no_red_fives: false,
        };
        run(hand, &opts, None, None, None).unwrap()
    }

    #[test]
    fn the_table_says_what_it_assumed_and_what_cannot_win() {
        let out = table("1357m2468p1357s11z");
        assert!(
            out.contains("[no --seat/--round given: assumed seat S, round E]"),
            "{out}"
        );
        assert!(
            out.contains("No discard can win within 1 own draw: "),
            "{out}"
        );
        assert!(out.contains("3-shanten") && out.contains('—'), "{out}");
        let out = table("234m456p678s22p345s");
        assert!(out.contains("Already complete: a tsumo"), "{out}");
        assert!(out.contains("tenpai") && out.contains("258s×10"), "{out}");
    }

    #[test]
    fn engine_errors_name_flags_not_fields() {
        assert_eq!(
            flag_names("exceeded max_work=5; lower horizon, dora_indicators 2"),
            "exceeded --max-work=5; lower --horizon, --dora 2"
        );
        assert_eq!(flag_names("unseen visible_tiles"), "unseen visible_tiles");
    }
}
