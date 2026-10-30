//! CLI adapter only; analysis and report construction live in libriichi.
use crate::situation::Facts;
use crate::{flag_names, format_shanten};
use clap::builder::RangedU64ValueParser;
use riichi::algo::discard_ev::{
    Branch, Candidate, LiveTile, MAX_HORIZON, MAX_NODES, MAX_WORK, OutOfReach, Report, Request,
    Status, TooFewDraws, analyze,
};
use riichi::algo::situation::Situation;
use std::fmt::Write;

/// Argument ids of the flags below that mean nothing without
/// --fractal. Checked by hand: clap's `requires` stops applying
/// once an argument --fractal conflicts with (e.g. --value) is
/// present.
pub const FRACTAL_ONLY: [&str; 5] = ["horizon", "branches", "json", "max_work", "max_nodes"];

#[derive(clap::Args, Debug)]
#[command(next_help_heading = "Discard EV (--fractal)")]
pub struct Options {
    /// Rank discards by exact closed self-draw EV instead of
    /// reading the hand's shapes (branch geometry in --json).
    /// Needs a 14-tile hand, one that has just drawn
    #[arg(long, conflicts_with_all = ["open", "value", "yaku", "mg", "pg"])]
    pub fractal: bool,
    /// Own draws to search, 1-6, and no more than --turn leaves.
    /// Default: enough for the nearest discard to win, plus one
    /// to spare when that fits --max-work and the draws left (the
    /// header says which). Exact search grows rapidly with every
    /// draw
    #[arg(
        long,
        value_parser = clap::value_parser!(u8).range(1..=MAX_HORIZON as i64)
    )]
    pub horizon: Option<u8>,
    /// List, under each of the top K discards (default 3), its
    /// first draws: the cut that follows and where it leaves the
    /// hand, with the part of the row's win and EV each carries.
    /// Draws with the same outcome share a line
    #[arg(
        long,
        value_name = "K",
        num_args = 0..=1,
        require_equals = true,
        default_missing_value = "3",
        value_parser = RangedU64ValueParser::<usize>::new().range(1..),
        conflicts_with = "json"
    )]
    pub branches: Option<usize>,
    /// Print the --fractal report as versioned JSON, including
    /// each discard's branch geometry, instead of the table
    #[arg(long)]
    pub json: bool,
    /// Search budget: how many search steps the exact analysis
    /// may take before it gives up with an error (never a
    /// partial ranking), at most 10000000. The default lets
    /// most 2-shanten hands search a draw to spare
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
}

/// The discard table of `hand`, which has already parsed as tiles,
/// in the situation `facts` describe.
pub fn run(hand: &str, opts: &Options, facts: &Facts) -> Result<String, String> {
    let tiles = riichi::hand::hand(hand).map_err(|e| format!("invalid hand {hand:?}: {e}"))?;
    let count: u32 = tiles.iter().map(|&n| u32::from(n)).sum();
    if count != 14 {
        return Err(format!(
            "got {count} tiles; --fractal needs 14 (a hand that has just drawn)"
        ));
    }
    // The facts are checked as every mode checks them, so a
    // refusal reads the same whatever was asked.
    let situation = facts.situation(hand)?;
    let mut request = Request {
        horizon: opts.horizon,
        max_work: opts.max_work,
        max_nodes: opts.max_nodes,
        ..Request::of(&facts.fields(hand))
    };
    if opts.branches.is_some() {
        // The first draws are the root's children: never group them.
        request.max_nodes = request.max_nodes.max(1 + 37);
    }
    let report = analyze(&request).map_err(|e| {
        if let Some(asked) = e.downcast_ref::<TooFewDraws>() {
            return flag_names(&format!("{asked} on turn {}", facts.turn));
        }
        let hint = if e.downcast_ref::<OutOfReach>().is_some() {
            "; the plan tree (without --fractal) reads hands this far out"
        } else {
            ""
        };
        flag_names(&format!("{e:#}{hint}"))
    })?;
    if opts.json {
        let json = serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?;
        return Ok(json + "\n");
    }
    let mut out = format!("Analyzing: {hand}\n");
    out.push_str(&header(&request, facts, &situation, &report));
    if let Some(points) = report.tsumo_points {
        let _ = writeln!(
            out,
            "Already complete: a tsumo as it stands pays {points:.0}; \
             the table ranks breaking it instead"
        );
    }
    if report.best_win_probability == 0. {
        out.push_str(&no_win(facts, &situation, &report));
    }
    out.push_str(&row(
        "discard",
        "hand",
        "win".to_owned(),
        "EV".to_owned(),
        "payoff".to_owned(),
        "uke",
    ));
    for c in &report.candidates {
        out.push_str(&candidate_row(c));
    }
    if let Some(k) = opts.branches {
        out.push_str(&branches(&report, k));
    }
    for assumption in &report.assumptions {
        let _ = writeln!(out, "{assumption}");
    }
    Ok(out)
}

/// The context line above the table, in the reading list's
/// style: what was assumed, then what the analysis is blind to.
fn header(request: &Request, facts: &Facts, situation: &Situation, report: &Report) -> String {
    let mut context = vec!["closed self-draw".to_owned()];
    context.extend(facts.context());
    context.push(
        if facts.no_red_fives {
            "no red fives"
        } else {
            "red fives"
        }
        .to_owned(),
    );
    context.extend(facts.seen());
    let mut out = format!(
        "Discards ({}), best EV first{}{}",
        context.join(", "),
        facts.blind_winds(),
        facts.blind_dora()
    );
    let _ = write!(
        out,
        "\n{} from {} unseen tiles",
        own_draws(report.horizon),
        report.unseen_tiles
    );
    if let Some(choice) = &report.horizon_choice {
        let need = choice.nearest_shanten as u8 + 1;
        let limit = draws_limit(facts, situation);
        let spare = if need > limit.available {
            format!("; {}", limit.header)
        } else if report.horizon > need {
            ", +1 to spare".to_owned()
        } else if !choice.exceeded.is_empty() {
            format!("; +1 to spare exceeded --max-work {}", request.max_work)
        } else if need == limit.available {
            format!(", none to spare: {}", limit.header)
        } else {
            ", none to spare: exact search goes no further".to_owned()
        };
        let _ = write!(
            out,
            "  [no --horizon given: the nearest discard leaves {}, {} from a win{spare}]",
            format_shanten(u16::from(need)),
            draws(need)
        );
    }
    out.push('\n');
    out
}

fn draws(n: u8) -> String {
    format!("{n} draw{}", if n == 1 { "" } else { "s" })
}

/// What holds the hand to fewer draws than it might want: the
/// turn's draws left, or a pool holding fewer tiles than that.
struct DrawsLimit {
    /// The draws the hand has available.
    available: u8,
    /// The limit, as the header names it.
    header: String,
    /// "No discard can win" and the limit, as the line under the
    /// header says it.
    lead: String,
}

fn draws_limit(facts: &Facts, situation: &Situation) -> DrawsLimit {
    let (available, left, turn) = (situation.available(), situation.draws_left(), facts.turn);
    if available == left {
        let (header, lead) = if left == 0 {
            (
                format!("no draws left on turn {turn}"),
                format!("No discard can win with no draws left on turn {turn}"),
            )
        } else {
            (
                format!("only {} left on turn {turn}", draws(left)),
                format!(
                    "No discard can win in the {} left on turn {turn}",
                    draws(left)
                ),
            )
        };
        DrawsLimit {
            available: left,
            header,
            lead,
        }
    } else if available == 0 {
        DrawsLimit {
            available,
            header: "the pool is empty".to_owned(),
            lead: "No discard can win from an empty pool".to_owned(),
        }
    } else {
        let tiles = format!("{available} tile{}", if available == 1 { "" } else { "s" });
        DrawsLimit {
            available,
            header: format!("the pool holds only {tiles}"),
            lead: format!("No discard can win from the {tiles} the pool holds"),
        }
    }
}

/// The line saying no discard can win, and why when it is
/// because the hand is further out than the draws searched.
fn no_win(facts: &Facts, situation: &Situation, report: &Report) -> String {
    let limit = draws_limit(facts, situation);
    // Each draw removes at most one tile of the distance.
    let nearest = report.candidates.iter().map(|c| c.shanten).min();
    let Some(shanten) = nearest.filter(|&s| s + 1 > report.horizon as i8) else {
        return format!("No discard can win within {}\n", own_draws(report.horizon));
    };
    let need = (shanten + 1) as u8;
    let lead = if need > limit.available {
        limit.lead
    } else {
        format!("No discard can win within {}", own_draws(report.horizon))
    };
    let hint = if need <= limit.available
        && report.horizon_choice.is_none()
        && usize::from(need) <= MAX_HORIZON
    {
        " (leave out --horizon to search that far)"
    } else {
        ""
    };
    format!(
        "{lead}: the nearest discard leaves the hand {}, at least {} from a win{hint}\n",
        format_shanten(need.into()),
        draws(need)
    )
}

fn own_draws(n: u8) -> String {
    format!("{n} own draw{}", if n == 1 { "" } else { "s" })
}

/// One line of the table, or of a branch listing under it.
fn row(first: &str, hand: &str, win: String, ev: String, payoff: String, last: &str) -> String {
    format!("{first:>7}  {hand:<10} {win:>7}  {ev:>9}  {payoff:>7}  {last}\n")
}

fn candidate_row(c: &Candidate) -> String {
    row(
        &c.discard,
        &format_shanten((c.shanten + 1) as u16),
        percent(c.win_probability),
        small(c.ev),
        payoff(c.win_probability, c.mean_win_points),
        &format_live(&c.improving_tiles, c.ukeire),
    )
}

fn payoff(win: f64, mean: f64) -> String {
    if win > 0. {
        format!("{mean:.0}")
    } else {
        "—".to_owned()
    }
}

/// A probability as a percentage, see [`small`]: a nonzero
/// chance never reads as 0.00%.
fn percent(p: f64) -> String {
    format!("{}%", small(p * 100.))
}

/// Two decimals, or two significant figures below 0.1, for
/// percentages and expected points alike.
fn small(x: f64) -> String {
    let decimals = if x > 0. && x < 0.1 {
        (1 - x.log10().floor() as i32) as usize
    } else {
        2
    };
    format!("{x:.decimals$}")
}

/// Under each of the top `k` discards, its first draws: each
/// draw's chosen cut and where it leaves the hand, merged where
/// the outcome after the draw is identical, by winning mass as
/// the engine orders them.
fn branches(report: &Report, k: usize) -> String {
    let mut out = format!(
        "\nFirst draws after the top {}: the cut each draw leads to and the hand \
         it leaves, draws with the same outcome on one line. win and EV are \
         each line's part of the discard's row\n",
        if k == 1 {
            "discard".to_owned()
        } else {
            format!("{} discards", k.min(report.candidates.len()))
        }
    );
    out.push_str(&branch_row(
        "draw",
        "hand",
        "win".to_owned(),
        "EV".to_owned(),
        "payoff".to_owned(),
        "then",
    ));
    let unseen = f64::from(report.unseen_tiles);
    for c in report.candidates.iter().take(k) {
        let _ = writeln!(
            out,
            "{:<14}  {:<10} {:>7}  {:>9}  {:>7}  uke={}",
            format!("cut {}", c.discard),
            format_shanten((c.shanten + 1) as u16),
            percent(c.win_probability),
            small(c.ev),
            payoff(c.win_probability, c.mean_win_points),
            format_live(&c.improving_tiles, c.ukeire)
        );
        let children: Vec<&Branch> = c.nodes[0].children.iter().map(|&i| &c.nodes[i]).collect();
        if children.is_empty() {
            let _ = writeln!(out, "  no draw wins within {}", own_draws(report.horizon));
            continue;
        }
        let mut groups: Vec<Vec<&Branch>> = vec![];
        for b in children {
            match groups.iter_mut().find(|g| same_outcome(g[0], b)) {
                Some(group) => group.push(b),
                None => groups.push(vec![b]),
            }
        }
        let sum = |g: &[&Branch], f: fn(&Branch) -> f64| g.iter().map(|&b| f(b)).sum::<f64>();
        groups.sort_by(|a, b| {
            sum(b, |n| n.winning_mass)
                .total_cmp(&sum(a, |n| n.winning_mass))
                .then_with(|| {
                    sum(b, |n| n.path_probability).total_cmp(&sum(a, |n| n.path_probability))
                })
        });
        for mut group in groups {
            group.sort_by_key(|b| draw_order(b.draw.as_deref().unwrap_or_default()));
            let first = group[0];
            let win = sum(&group, |n| n.winning_mass);
            let drawn: Vec<LiveTile> = group
                .iter()
                .map(|b| LiveTile {
                    tile: b.draw.clone().unwrap_or_default(),
                    copies: (b.path_probability * unseen).round() as u8,
                })
                .collect();
            let (hand, then) = match (first.status, first.shanten) {
                (Status::Win, _) => ("tsumo".to_owned(), String::new()),
                (Status::NoWin, _) => (
                    "no win".to_owned(),
                    format!("within {}", own_draws(report.horizon)),
                ),
                (Status::Developing, Some(shanten)) => (
                    format_shanten((shanten + 1) as u16),
                    format!(
                        "{}, uke={}",
                        cuts(&group),
                        format_live(&first.improving_tiles, first.ukeire)
                    ),
                ),
                (Status::Developing, None) => unreachable!("a developing branch has a cut"),
            };
            out.push_str(&branch_row(
                &format_draws(&drawn),
                &hand,
                percent(win),
                small(sum(&group, |n| n.ev_contribution)),
                payoff(win, first.mean_win_points),
                &then,
            ));
        }
    }
    out
}

fn branch_row(
    draw: &str,
    hand: &str,
    win: String,
    ev: String,
    payoff: String,
    then: &str,
) -> String {
    let line = format!("  {draw:<12}  {hand:<10} {win:>7}  {ev:>9}  {payoff:>7}  {then}");
    format!("{}\n", line.trim_end())
}

/// The order [`format_draws`] writes tiles in: by suit, then
/// digit, a red five (`0`) first.
fn draw_order(name: &str) -> (usize, char) {
    let digit = name.chars().next().unwrap_or('?');
    let suit = name.chars().nth(1).unwrap_or('?');
    (
        ['m', 'p', 's', 'z']
            .iter()
            .position(|&c| c == suit)
            .unwrap_or(4),
        digit,
    )
}

/// Whether two first draws lead to the same outcome: the same
/// status and conditional win and EV, and for a hand still
/// developing the same shape after the cut, reached the same
/// way (keeping the draw, or cutting it straight back). A draw
/// with no win ahead merges with every other, whatever it cuts:
/// the cut changes nothing.
fn same_outcome(a: &Branch, b: &Branch) -> bool {
    let near = |x: f64, y: f64| (x - y).abs() <= 1e-9 * x.abs().max(y.abs()).max(1e-12);
    let conditional = |b: &Branch, v: f64| v / b.path_probability;
    a.status == b.status
        && near(
            conditional(a, a.winning_mass),
            conditional(b, b.winning_mass),
        )
        && near(
            conditional(a, a.ev_contribution),
            conditional(b, b.ev_contribution),
        )
        && (a.status == Status::NoWin
            || (a.shanten == b.shanten
                && tsumogiri(a) == tsumogiri(b)
                && same_tiles(&a.improving_tiles, &b.improving_tiles)))
}

fn tsumogiri(b: &Branch) -> bool {
    b.discard == b.draw
}

fn same_tiles(a: &[LiveTile], b: &[LiveTile]) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b)
            .all(|(x, y)| x.tile == y.tile && x.copies == y.copies)
}

/// The cut a group of draws leads to: the draw itself, one tile
/// for all of them, or one per draw in the draws' order.
fn cuts(group: &[&Branch]) -> String {
    if tsumogiri(group[0]) {
        return "tsumogiri".to_owned();
    }
    let mut cuts: Vec<&str> = group.iter().filter_map(|b| b.discard.as_deref()).collect();
    if cuts.iter().all(|&c| c == cuts[0]) {
        cuts.truncate(1);
    }
    if cuts.len() > 4 {
        return "cuts vary".to_owned();
    }
    format!("cut {}", cuts.join("/"))
}

/// Drawn tiles with their unseen copies, `36s×8`, keeping a red
/// five apart from the plain ones (`0s`) since it pays more. A
/// group too long to read is counted instead.
fn format_draws(tiles: &[LiveTile]) -> String {
    let count: u16 = tiles.iter().map(|t| u16::from(t.copies)).sum();
    let mut out = String::new();
    for suit in ['m', 'p', 's', 'z'] {
        let mut digits: Vec<char> = tiles
            .iter()
            .filter(|t| t.tile.ends_with(suit))
            .filter_map(|t| t.tile.chars().next())
            .collect();
        digits.sort_unstable();
        if !digits.is_empty() {
            out.extend(digits);
            out.push(suit);
        }
    }
    if out.chars().count() > 12 {
        format!("{} kinds×{count}", tiles.len())
    } else {
        format!("{out}×{count}")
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

#[cfg(test)]
mod tests {
    use super::*;

    fn options(horizon: Option<u8>) -> Options {
        Options {
            fractal: true,
            horizon,
            branches: None,
            json: false,
            max_work: MAX_WORK,
            max_nodes: 1,
        }
    }

    /// Nothing known but the hand, on turn 6.
    fn facts() -> Facts {
        Facts {
            turn: 6,
            dora: None,
            seat: None,
            round: None,
            visible: None,
            pool: None,
            no_red_fives: false,
        }
    }

    fn table(hand: &str) -> String {
        run(hand, &options(Some(1)), &facts()).unwrap()
    }

    #[test]
    fn a_missing_horizon_is_chosen_and_said() {
        let opts = options(None);
        let out = run("234m456p678s22p45s1z", &opts, &facts()).unwrap();
        assert!(
            out.contains(
                "2 own draws from 122 unseen tiles  [no --horizon given: the nearest \
                 discard leaves tenpai, 1 draw from a win, +1 to spare]"
            ),
            "{out}"
        );
        let mut opts = options(None);
        let pooled = Facts {
            pool: Some("36s22z".into()),
            ..facts()
        };
        let request = Request {
            hand: "123m123p123s11z45s9m".into(),
            pool: pooled.pool.clone(),
            horizon: Some(1),
            ..Request::default()
        };
        opts.max_work = analyze(&request).unwrap().work;
        let out = run("123m123p123s11z45s9m", &opts, &pooled).unwrap();
        assert!(
            out.contains(
                "1 own draw from 4 unseen tiles  [no --horizon given: the nearest \
                 discard leaves tenpai, 1 draw from a win; +1 to spare exceeded \
                 --max-work"
            ),
            "{out}"
        );
        opts.max_work -= 1;
        let e = run("123m123p123s11z45s9m", &opts, &pooled).unwrap_err();
        assert!(e.contains(&format!("--max-work={}", opts.max_work)), "{e}");
        assert!(e.contains("the plan tree (without --fractal)"), "{e}");
    }

    #[test]
    fn the_search_stops_at_the_draws_left_and_says_so() {
        let on = |hand: &str, turn: u8| {
            let facts = Facts { turn, ..facts() };
            run(hand, &options(None), &facts).unwrap()
        };
        let out = on("234m456p678s22p45s1z", 17);
        assert!(
            out.contains(
                "1 own draw from 122 unseen tiles  [no --horizon given: the nearest \
                 discard leaves tenpai, 1 draw from a win, none to spare: only 1 draw \
                 left on turn 17]"
            ),
            "{out}"
        );
        let out = on("1357m2468p1357s11z", 15);
        assert!(out.contains("; only 3 draws left on turn 15]"), "{out}");
        assert!(
            out.contains(
                "No discard can win in the 3 draws left on turn 15: the nearest discard \
                 leaves the hand 3-shanten, at least 4 draws from a win\n"
            ),
            "{out}"
        );
        let out = on("234456m123p789s11z", 18);
        assert!(
            out.contains("Already complete: a tsumo as it stands pays"),
            "{out}"
        );
        assert!(
            out.contains("No discard can win with no draws left on turn 18: "),
            "{out}"
        );
        // An empty pool is named as one, and is what binds.
        let facts_empty = Facts {
            pool: Some(String::new()),
            ..facts()
        };
        let out = run("234m456p678s22p45s1z", &options(None), &facts_empty).unwrap();
        assert!(
            out.contains("red fives, an empty pool), best EV first"),
            "{out}"
        );
        assert!(out.contains("; the pool is empty]"), "{out}");
        assert!(
            out.contains("No discard can win from an empty pool: "),
            "{out}"
        );
        // Asked for more than are left, the request contradicts itself.
        let facts = Facts {
            turn: 17,
            ..facts()
        };
        let e = run("234m456p678s22p45s1z", &options(Some(2)), &facts).unwrap_err();
        assert_eq!(
            e,
            "--horizon asks for 2 own draws but only 1 is left on turn 17"
        );
    }

    #[test]
    fn branches_list_each_first_draw_once_by_outcome() {
        let mut opts = options(Some(2));
        opts.branches = Some(1);
        let out = run("234m456p678s22p45s1z", &opts, &facts()).unwrap();
        let listing = &out[out.find("First draws after the top discard").unwrap()..];
        let lines: Vec<&str> = listing
            .lines()
            .skip(3)
            .take_while(|l| l.starts_with("  "))
            .collect();
        let starts = |prefix: &str| lines.iter().any(|l| l.trim_start().starts_with(prefix));
        assert!(
            listing.lines().nth(2).unwrap().starts_with("cut 1z  "),
            "{listing}"
        );
        // Wins first by mass; the red-five upgrades keep a line
        // of their own apart from the plain draws cut straight back.
        assert!(lines[1].contains("tsumo") && starts("36s×7"), "{listing}");
        assert!(
            starts("0m0p0s×3") && listing.contains("cut 2m/5p/5s"),
            "{listing}"
        );
        assert!(listing.contains("tsumogiri, uke=369s×11"), "{listing}");
        let copies: u32 = lines
            .iter()
            .map(|l| {
                let draw = l.split_whitespace().find(|w| w.contains('×')).unwrap();
                draw.rsplit('×').next().unwrap().parse::<u32>().unwrap()
            })
            .sum();
        assert_eq!(copies, 122, "{listing}");
        assert!(!out.contains("cut 8s"), "{out}");
    }

    #[test]
    fn a_small_chance_keeps_a_significant_figure() {
        assert_eq!(percent(0.1729), "17.29%");
        assert_eq!(percent(0.00095), "0.095%");
        assert_eq!(percent(0.0000052), "0.00052%");
        assert_eq!(percent(0.), "0.00%");
        assert_eq!(small(0.0123), "0.012");
    }

    #[test]
    fn the_table_says_what_it_assumed_and_what_cannot_win() {
        let out = table("1357m2468p1357s11z");
        assert!(
            out.contains("[no --seat/--round given: seat and round winds ignored]"),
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
    fn an_unknown_wind_is_ignored_and_said() {
        let hand = "111z234m567p88s34s9m";
        let run = |seat, round| {
            let facts = Facts {
                seat,
                round,
                ..facts()
            };
            run(hand, &options(Some(1)), &facts).unwrap()
        };
        let tenpai = |out: &str| {
            out.lines()
                .find(|l| l.contains("9m  tenpai"))
                .unwrap()
                .to_owned()
        };
        let blind = run(None, None);
        assert!(blind.contains("(closed self-draw, red fives)"), "{blind}");
        assert!(
            blind.contains("[no --seat/--round given: seat and round winds ignored]"),
            "{blind}"
        );
        // The east triplet scores once the round is east.
        let east = run(None, Some(27));
        assert!(
            east.contains("(closed self-draw, round E, red fives)"),
            "{east}"
        );
        assert!(
            east.contains("[no --seat given: seat wind ignored]"),
            "{east}"
        );
        assert_ne!(tenpai(&east), tenpai(&blind));
        assert_eq!(tenpai(&run(Some(28), Some(27))), tenpai(&east));
        let south = run(Some(28), None);
        assert!(
            south.contains("[no --round given: round wind ignored]"),
            "{south}"
        );
        assert_eq!(tenpai(&south), tenpai(&blind));
    }
}
