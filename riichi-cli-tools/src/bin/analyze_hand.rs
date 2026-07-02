use clap::Parser;
use riichi::algo::structure::{
    Block, Node, TileGroup, ViewStyle, analyze_hand_styled, shape_distance,
};
use riichi::hand::hand;
use std::fmt::Write as _;
use std::io::{self, IsTerminal};

const DETAIL_LINE_INDENT: &str = "  ";

const LEGEND: &str = "\
LEGEND:
  [234m] [55m]   complete block (mentsu / pair)
  (46m) (5m)     partial block (taatsu / isolated tile)
  Group          tiles whose shanten-optimal interpretations overlap;
                 each View is one interpretation (or, by default, a
                 cluster of interpretations with their shared blocks
                 factored out and disagreements nested as sub-groups;
                 pass --flat for one view per interpretation). The
                 group keeps every view's potential at once, so its
                 acceptance is at least as wide as any single view's.
  goals 2m:0|2m+1p:1
                 valid (mentsu, pair) shares this group may contribute
                 to its parent; several can be optimal simultaneously,
                 each annotated with its own distance
  dist=N         tiles that must be drawn to reach the goal (0 = done)
  acc=tiles{N}   tiles that reduce dist; N counts live copies
                 (4 minus copies already in the hand)
  imp=tiles{N}   tiles that don't reduce dist but strictly widen the
                 weighted acceptance (second-order improvement)";

#[derive(Parser, Debug)]
#[command(author, version, about, after_help = LEGEND)]
struct Args {
    /// Hand string (e.g. 234456m123p789s11z)
    hand: String,

    /// Mentsu goal (default: derived from hand size, capped at 4)
    #[arg(long)]
    mg: Option<u8>,

    /// Pair goal (default: derived from hand size)
    #[arg(long)]
    pg: Option<u8>,

    /// One view per interpretation instead of factoring shared
    /// blocks out into nested groups
    #[arg(long)]
    flat: bool,
}

#[derive(Debug, Clone, Copy)]
struct ColorStyle {
    enabled: bool,
}

impl ColorStyle {
    fn detect() -> Self {
        Self {
            enabled: io::stdout().is_terminal(),
        }
    }

    #[cfg(test)]
    fn disabled() -> Self {
        Self { enabled: false }
    }

    fn emphasis(&self, text: impl AsRef<str>) -> String {
        self.paint("1", text)
    }

    fn positive(&self, text: impl AsRef<str>) -> String {
        self.paint("32", text)
    }

    fn neutral(&self, text: impl AsRef<str>) -> String {
        self.paint("2;36", text)
    }

    fn paint(&self, code: &str, text: impl AsRef<str>) -> String {
        let text = text.as_ref();
        if self.enabled {
            format!("\x1b[{code}m{text}\x1b[0m")
        } else {
            text.to_owned()
        }
    }
}

/// Default (mentsu, pair) goal for a shape of `count` tiles:
/// as many mentsu as fit, plus a pair when the remainder allows
/// working toward one.
fn default_goal(count: u8) -> (u8, u8) {
    let mg = (count / 3).min(4);
    let pg = if count.is_multiple_of(3) { 0 } else { 1 };
    (mg, pg)
}

fn main() {
    let args = Args::parse();

    let tehai = match hand(&args.hand) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("Error parsing hand: {e}");
            std::process::exit(1);
        }
    };

    let count: u8 = tehai.iter().sum();
    let (default_mg, default_pg) = default_goal(count);
    let mg = args.mg.unwrap_or(default_mg).min(4);
    let pg = args.pg.unwrap_or(default_pg).min(1);

    let style = if args.flat {
        ViewStyle::Flat
    } else {
        ViewStyle::Refined
    };
    let root = analyze_hand_styled(&tehai, mg, pg, style);

    let style = ColorStyle::detect();
    let mut out = String::new();
    let _ = writeln!(out, "Analyzing: {}", args.hand);
    let _ = writeln!(
        out,
        "Tiles: {}  Goal: {} mentsu + {} pair{}",
        count,
        mg,
        pg,
        if root.stats.distance == 0 {
            "  (complete)".to_owned()
        } else {
            format!("  ({} tile(s) away)", root.stats.distance)
        }
    );
    render_group(&mut out, &root, 0, style);
    print!("{out}");
}

fn render_group(out: &mut String, tg: &TileGroup, indent_level: usize, style: ColorStyle) {
    let indent = DETAIL_LINE_INDENT.repeat(indent_level);
    let _ = writeln!(
        out,
        "{}{}: {}  {}",
        indent,
        style.emphasis("Group"),
        format_tiles(&tg.tiles),
        group_summary(tg, style),
    );

    if tg.views.len() == 1 {
        render_nodes(out, &tg.views[0].nodes, indent_level + 1, style);
        return;
    }

    for (i, view) in tg.views.iter().enumerate() {
        let _ = writeln!(
            out,
            "{}{}{} {}  {}",
            indent,
            DETAIL_LINE_INDENT,
            style.neutral("View"),
            i + 1,
            format_acceptance("acc", &view.acceptance, view.acceptance_count, style),
        );
        render_nodes(out, &view.nodes, indent_level + 2, style);
    }
}

/// Renders a view's nodes: consecutive blocks are coalesced
/// onto shared lines while nested groups recurse.
fn render_nodes(out: &mut String, nodes: &[Node], indent_level: usize, style: ColorStyle) {
    let indent = DETAIL_LINE_INDENT.repeat(indent_level);
    let mut pending: Vec<String> = Vec::new();
    let flush = |out: &mut String, pending: &mut Vec<String>| {
        if !pending.is_empty() {
            let _ = writeln!(out, "{}{}", indent, pending.join(" "));
            pending.clear();
        }
    };

    for node in nodes {
        match node {
            Node::Block(b) => pending.push(format_block_token(b)),
            Node::Group(sub) => {
                flush(out, &mut pending);
                render_group(out, sub, indent_level, style);
            }
        }
    }
    flush(out, &mut pending);
}

fn group_summary(tg: &TileGroup, style: ColorStyle) -> String {
    let mut counts = [0u8; 34];
    for &t in &tg.tiles {
        counts[t as usize] += 1;
    }
    // With several valid goal shares, distances can differ per
    // share (e.g. mentsu-only already met, pair share one away),
    // so annotate each share instead of only the minimum.
    let goals = tg
        .goals
        .iter()
        .map(|&(m, p)| {
            if tg.goals.len() > 1 {
                format!("{}:{}", format_goal(m, p), shape_distance(&counts, m, p))
            } else {
                format_goal(m, p)
            }
        })
        .collect::<Vec<_>>()
        .join("|");
    let mut summary = format!(
        "{} dist={}",
        style.neutral(format!("goals {goals}")),
        tg.stats.distance,
    );
    if !tg.stats.acceptance.is_empty() {
        let _ = write!(
            summary,
            "  {}",
            format_acceptance(
                "acc",
                &tg.stats.acceptance,
                tg.stats.acceptance_count,
                style
            ),
        );
    }
    if !tg.stats.improvements.is_empty() {
        let _ = write!(
            summary,
            "  {}",
            format_acceptance(
                "imp",
                &tg.stats.improvements,
                tg.stats.improvement_count,
                style
            ),
        );
    }
    summary
}

fn format_goal(m: u8, p: u8) -> String {
    match (m, p) {
        (0, 0) => "none".to_owned(),
        (m, 0) => format!("{m}m"),
        (0, p) => format!("{p}p"),
        (m, p) => format!("{m}m+{p}p"),
    }
}

fn format_acceptance(label: &str, tiles: &[u8], count: u8, style: ColorStyle) -> String {
    if tiles.is_empty() {
        return format!("{label}=-");
    }
    format!(
        "{}={}{{{}}}",
        label,
        style.positive(format_tiles(tiles)),
        count
    )
}

fn format_tiles(tiles: &[u8]) -> String {
    if tiles.is_empty() {
        return "-".to_owned();
    }
    let mut out = String::new();
    let mut last_suffix = "";
    for &t in tiles {
        let (num, suffix) = tile_to_info(t);
        if suffix != last_suffix && !out.is_empty() {
            out.push_str(last_suffix);
        }
        out.push_str(&num.to_string());
        last_suffix = suffix;
    }
    out.push_str(last_suffix);
    out
}

fn tile_to_info(tile: u8) -> (u8, &'static str) {
    if tile < 9 {
        (tile + 1, "m")
    } else if tile < 18 {
        (tile - 8, "p")
    } else if tile < 27 {
        (tile - 17, "s")
    } else {
        (tile - 26, "z")
    }
}

fn format_block_token(block: &Block) -> String {
    match block {
        Block::Shuntsu(i) => format!("[{}]", format_tiles(&[*i, i + 1, i + 2])),
        Block::Kotsu(i) => format!("[{}]", format_tiles(&[*i, *i, *i])),
        Block::Pair(i) => format!("[{}]", format_tiles(&[*i, *i])),
        Block::Ryanmen(a, b) | Block::Kanchan(a, b) | Block::Penchan(a, b) => {
            format!("({})", format_tiles(&[*a, *b]))
        }
        Block::Isolated(i) => format!("({})", format_tiles(&[*i])),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn render(hand_str: &str, mg: u8, pg: u8) -> String {
        let tehai = hand(hand_str).unwrap();
        let root = analyze_hand_styled(&tehai, mg, pg, ViewStyle::Refined);
        let mut out = String::new();
        render_group(&mut out, &root, 0, ColorStyle::disabled());
        out
    }

    #[test]
    fn default_goals_match_hand_sizes() {
        assert_eq!(default_goal(13), (4, 1));
        assert_eq!(default_goal(14), (4, 1));
        assert_eq!(default_goal(7), (2, 1));
        assert_eq!(default_goal(6), (2, 0));
        assert_eq!(default_goal(5), (1, 1));
        assert_eq!(default_goal(2), (0, 1));
    }

    #[test]
    fn disabled_style_output_has_no_ansi_sequences() {
        let out = render("234456m123p789s11z", 4, 1);
        assert!(!out.contains('\x1b'));
    }

    #[test]
    fn nested_group_renders_views_with_acceptance() {
        let out = render("3456778m", 2, 1);
        assert!(out.contains("[345m]"), "output:\n{out}");
        assert!(out.contains("Group: 6778m"), "output:\n{out}");
        assert!(out.contains("acc=7m{2}"), "output:\n{out}");
        assert!(out.contains("View 1"), "output:\n{out}");
    }

    #[test]
    fn goal_shares_render_alternatives() {
        let out = render("2344556m123p789s1z", 4, 1);
        assert!(out.contains("goals 2m:0|2m+1p:1"), "output:\n{out}");
    }
}
