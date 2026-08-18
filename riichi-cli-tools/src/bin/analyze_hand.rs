use clap::Parser;
use riichi::algo::structure::{
    Block, Node, Plan, TileGroup, ViewStyle, analyze_hand_styled, enumerate_plans, shape_distance,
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
  goals cut|2m|2m+1p:1
                 valid (mentsu, pair) shares this group may contribute
                 to its parent; several can be optimal simultaneously.
                 ':N' marks a share N tiles away (omitted when 0);
                 'cut' means the group contributes nothing
  Plans          jointly feasible splits of a goal across the sibling
                 shapes below: each row assigns one share per sibling
                 and the shares sum to the goal, so a share on one
                 sibling only occurs alongside the combinations shown.
                 Under a multi-goal group, a goal with no row cannot
                 be reached through that view's shape boundaries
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
        render_plans(out, &tg.views[0].nodes, &tg.goals, indent_level + 1, style);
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
        render_plans(out, &view.nodes, &tg.goals, indent_level + 2, style);
        render_nodes(out, &view.nodes, indent_level + 2, style);
    }
}

/// Prints the jointly feasible splits of the parent's goals
/// across a view's sibling shapes as an aligned table, one row
/// per plan. Only rendered when at least two siblings are
/// groups: with fewer there is no entanglement to explain. The
/// goal column appears only when the parent has several goal
/// shares of its own.
fn render_plans(
    out: &mut String,
    nodes: &[Node],
    goals: &[(u8, u8)],
    indent_level: usize,
    style: ColorStyle,
) {
    let group_children = nodes.iter().filter(|n| matches!(n, Node::Group(_))).count();
    if group_children < 2 {
        return;
    }
    let plans: Vec<Plan> = enumerate_plans(nodes, goals)
        .into_iter()
        .filter(|p| p.goal != (0, 0))
        .collect();
    if plans.is_empty() {
        return;
    }

    let show_goal = goals.len() > 1;
    let mut header: Vec<String> = Vec::new();
    if show_goal {
        header.push("goal".to_owned());
    }
    header.extend(nodes.iter().map(|n| match n {
        Node::Group(tg) => format_tiles(&tg.tiles),
        Node::Block(b) => format_block_token(b),
    }));

    let rows: Vec<Vec<String>> = plans
        .iter()
        .map(|plan| {
            let mut row = Vec::new();
            if show_goal {
                let total: u8 = plan.dists.iter().sum();
                row.push(format_share(plan.goal, total));
            }
            row.extend(
                plan.shares
                    .iter()
                    .zip(&plan.dists)
                    .map(|(&share, &d)| format_share(share, d)),
            );
            row
        })
        .collect();

    let mut widths = vec![0_usize; header.len()];
    for row in std::iter::once(&header).chain(rows.iter()) {
        for (w, cell) in widths.iter_mut().zip(row) {
            *w = (*w).max(cell.len());
        }
    }
    let pad_row = |row: &[String]| {
        row.iter()
            .zip(&widths)
            .map(|(cell, &w)| format!("{cell:<w$}"))
            .collect::<Vec<_>>()
            .join("  ")
            .trim_end()
            .to_owned()
    };

    let label = "Plans:";
    let indent = DETAIL_LINE_INDENT.repeat(indent_level);
    let _ = writeln!(
        out,
        "{indent}{} {}",
        style.neutral(label),
        style.neutral(pad_row(&header)),
    );
    let blank = " ".repeat(label.len());
    for row in &rows {
        let _ = writeln!(out, "{indent}{blank} {}", pad_row(row));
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
    // so annotate shares that are not yet met.
    let goals = tg
        .goals
        .iter()
        .map(|&(m, p)| {
            if tg.goals.len() > 1 {
                format_share((m, p), shape_distance(&counts, m, p))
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
        (0, 0) => "cut".to_owned(),
        (m, 0) => format!("{m}m"),
        (0, p) => format!("{p}p"),
        (m, p) => format!("{m}m+{p}p"),
    }
}

/// A goal share with its distance appended when unmet.
fn format_share(share: (u8, u8), dist: u8) -> String {
    let goal = format_goal(share.0, share.1);
    if dist > 0 {
        format!("{goal}:{dist}")
    } else {
        goal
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
        assert!(out.contains("goals 2m|2m+1p:1"), "output:\n{out}");
    }

    #[test]
    fn plans_table_shows_joint_goal_splits() {
        let out = render("34789m77p2355779s", 4, 1);
        // Collapse alignment padding so the assertions don't
        // depend on column widths.
        let collapsed: Vec<String> = out
            .lines()
            .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
            .collect();
        let collapsed = collapsed.join("\n");
        assert!(
            collapsed.contains("Plans: 34m [789m] 77p 2355779s"),
            "output:\n{out}"
        );
        // 77p taking the pair entangles with the souzu shape
        // going pure-mentsu...
        assert!(collapsed.contains("1m:1 1m 1p 2m:2"), "output:\n{out}");
        // ...while cutting 34m costs a step elsewhere.
        assert!(collapsed.contains("cut 1m 1p 3m:3"), "output:\n{out}");
        // Nested multi-goal groups get a goal column; the souzu
        // group can hand the pair to 55779s or take 2m itself.
        assert!(
            collapsed.contains("Plans: goal 23s 55779s"),
            "output:\n{out}"
        );
        assert!(collapsed.contains("1m+1p:1 1m:1 1p"), "output:\n{out}");
    }
}
