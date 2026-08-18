use clap::{Parser, ValueEnum};
use riichi::algo::structure::{
    Block, Node, Plan, TileGroup, View, ViewStyle, analyze_hand_styled, enumerate_plans_with_live,
    shape_distance, shape_stats_with_live,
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
                 Views that only arise because cutting the tiles is
                 optimal are hidden; pass --all-views to show them.
  goals cut|2m|2m+1p:1
                 valid (mentsu, pair) shares this group may contribute
                 to its parent; several can be optimal simultaneously.
                 ':N' marks a share N tiles away (omitted when 0);
                 'cut' means the group contributes nothing
  Plan           one jointly feasible split of a goal across the
                 sibling shapes of a view; each cell assigns one
                 share to one sibling (2355779s→2m:2), the shares
                 sum to the goal — so a share on one sibling is only
                 ever reachable in the combinations shown — and the
                 line ends with the plan's committed acceptance
                 (widest first). Plans belong to a view (one block
                 reading of the tiles); when several views survive,
                 their plans are listed together in view order —
                 rows name their shapes, so each stands alone.
                 Under a multi-goal group, plan rows read
                 'goal = ...' and a goal with no row cannot be
                 reached through that view's shape boundaries.
                 By default (--mode=plan) each plan is its own
                 subtree: every group below is committed to its
                 share (Group: 23s →1m:1), with views, sub-plans
                 and stats filtered to that choice. Shapes resolving
                 into more than one block, or two or more tiles from
                 their share, expand into subtrees; complete, cut
                 and one-away single-block shapes are summarized by
                 the plan line alone, and a shape whose subtree
                 would hold a single plan is pre-expanded: that
                 plan's cells replace the shape's cell in the
                 parent row (pass --all-views to expand
                 everything). With --mode=shape the tree follows the
                 shapes instead: each group renders once with all
                 of its views uncommitted, and a view's plans are
                 annotated as 'Plans:' rows above its shapes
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

    /// Also show views that only exist because cutting the
    /// group's tiles is optimal (hidden by default)
    #[arg(long)]
    all_views: bool,

    /// Output organization: 'plan' branches by plan, each plan
    /// becoming a subtree whose groups are committed to their
    /// shares; 'shape' renders each group once with all of its
    /// views and annotates plans as rows
    #[arg(long, value_enum, default_value = "plan")]
    mode: Mode,
}

#[derive(ValueEnum, Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// Each plan becomes its own subtree; groups below are
    /// committed to their shares, filtering views, sub-plans
    /// and stats to the committed choice
    Plan,
    /// The tree follows the shapes: each group renders once
    /// with all of its views uncommitted, plans annotated as
    /// 'Plans:' rows
    Shape,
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

    let mut live = [0_u8; 34];
    for (l, &c) in live.iter_mut().zip(tehai.iter()) {
        *l = 4_u8.saturating_sub(c);
    }
    let opts = RenderOpts {
        color: ColorStyle::detect(),
        all_views: args.all_views,
        mode: args.mode,
        live,
    };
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
    render_group(&mut out, &root, 0, opts, None);
    print!("{out}");
}

#[derive(Debug, Clone, Copy)]
struct RenderOpts {
    color: ColorStyle,
    all_views: bool,
    mode: Mode,
    /// Remaining copies of each tile type given the whole hand,
    /// for acceptance weights in recomputed committed stats.
    live: [u8; 34],
}

/// The views worth showing: by default, views serving only the
/// 'cut' share are dropped — they carry no block structure a
/// real goal can use, and 'cut' in the goals line already says
/// abandoning the group is optimal. A committed share further
/// restricts to views that can serve it. Falls back to the
/// unrestricted list whenever a filter would leave nothing.
fn visible_views(tg: &TileGroup, all_views: bool, committed: Option<(u8, u8)>) -> Vec<&View> {
    let mut views: Vec<&View> = tg.views.iter().collect();
    if !all_views {
        let kept: Vec<&View> = tg
            .views
            .iter()
            .filter(|v| v.goals.iter().any(|&g| g != (0, 0)))
            .collect();
        if !kept.is_empty() {
            views = kept;
        }
    }
    if let Some(share) = committed {
        let kept: Vec<&View> = views
            .iter()
            .filter(|v| v.goals.contains(&share))
            .copied()
            .collect();
        if !kept.is_empty() {
            views = kept;
        }
    }
    views
}

fn render_group(
    out: &mut String,
    tg: &TileGroup,
    indent_level: usize,
    opts: RenderOpts,
    committed: Option<(u8, u8)>,
) {
    let indent = DETAIL_LINE_INDENT.repeat(indent_level);
    let summary = match committed {
        // A group committed to cut contributes nothing; its
        // interior is irrelevant to the plan being rendered.
        Some((0, 0)) => opts.color.neutral("→cut"),
        Some(share) => committed_summary(tg, share, opts),
        None => group_summary(tg, opts.color),
    };
    let _ = writeln!(
        out,
        "{}{}: {}  {}",
        indent,
        opts.color.emphasis("Group"),
        format_tiles(&tg.tiles),
        summary,
    );
    if committed == Some((0, 0)) {
        return;
    }

    let views = visible_views(tg, opts.all_views, committed);

    if opts.mode == Mode::Plan {
        let goals = match committed {
            Some(share) => vec![share],
            None => tg.goals.clone(),
        };
        // No View headers: plan rows name their shapes, so rows
        // from different block readings stay unambiguous listed
        // together; view order keeps each reading's rows adjacent.
        for view in &views {
            render_view_plans(out, &view.nodes, &goals, indent_level + 1, opts);
        }
        return;
    }

    if let [view] = views[..] {
        render_plans(out, &view.nodes, &tg.goals, indent_level + 1, opts);
        render_nodes(out, &view.nodes, indent_level + 1, opts);
        return;
    }

    for (i, view) in views.iter().enumerate() {
        let _ = writeln!(
            out,
            "{}{}{} {}  {}",
            indent,
            DETAIL_LINE_INDENT,
            opts.color.neutral("View"),
            i + 1,
            format_acceptance("acc", &view.acceptance, view.acceptance_count, opts.color),
        );
        render_plans(out, &view.nodes, &tg.goals, indent_level + 2, opts);
        render_nodes(out, &view.nodes, indent_level + 2, opts);
    }
}

/// Plan-mode rendering of one view: one plan line per plan, then
/// subtrees only for group siblings still two or more tiles
/// from their committed share — complete, one-away and cut
/// shapes are understandable from their plan cell alone, and a
/// sibling whose committed subtree would hold a single plan is
/// pre-expanded into the row (see [`sole_committed_plan`]). With
/// --all-views every committed sibling expands instead. A view
/// with no plan (shouldn't happen after view filtering) falls
/// back to uncommitted rendering.
fn render_view_plans(
    out: &mut String,
    nodes: &[Node],
    goals: &[(u8, u8)],
    indent_level: usize,
    opts: RenderOpts,
) {
    let plans: Vec<Plan> = enumerate_plans_with_live(nodes, goals, &opts.live)
        .into_iter()
        .filter(|p| p.goal != (0, 0))
        .collect();
    if plans.is_empty() {
        render_nodes(out, nodes, indent_level, opts);
        return;
    }
    let indent = DETAIL_LINE_INDENT.repeat(indent_level);
    for plan in &plans {
        let goal_prefix = if goals.len() > 1 {
            let total: u8 = plan.dists.iter().sum();
            format!("{} = ", format_share(plan.goal, total))
        } else {
            String::new()
        };
        let cells = if opts.all_views {
            nodes
                .iter()
                .zip(plan.shares.iter().zip(&plan.dists))
                .map(|(node, (&share, &dist))| FlatCell { node, share, dist })
                .collect()
        } else {
            flatten_plan_cells(nodes, plan, opts)
        };
        let _ = writeln!(
            out,
            "{}{} {}{}  {}",
            indent,
            opts.color.neutral("Plan:"),
            opts.color.neutral(goal_prefix),
            cells
                .iter()
                .map(|c| format_plan_cell(c.node, c.share, c.dist))
                .collect::<Vec<_>>()
                .join("  "),
            format_acceptance("acc", &plan.acceptance, plan.acceptance_count, opts.color),
        );
        if opts.all_views {
            render_nodes_committed(out, nodes, plan, indent_level + 1, opts);
            continue;
        }
        for cell in &cells {
            if let Node::Group(sub) = cell.node
                && committed_needs_expansion(cell.share, cell.dist)
            {
                render_group(out, sub, indent_level + 1, opts, Some(cell.share));
            }
        }
    }
}

/// One sibling of a plan row after pre-expansion: the node it
/// shows and the share/distance committed to it.
struct FlatCell<'a> {
    node: &'a Node,
    share: (u8, u8),
    dist: u8,
}

/// A plan's row cells with degenerate subtrees pre-expanded:
/// any group cell whose committed subtree would hold a single
/// plan is replaced by that plan's cells, recursively.
fn flatten_plan_cells<'a>(nodes: &'a [Node], plan: &Plan, opts: RenderOpts) -> Vec<FlatCell<'a>> {
    fn push<'a>(
        nodes: &'a [Node],
        shares: &[(u8, u8)],
        dists: &[u8],
        opts: RenderOpts,
        cells: &mut Vec<FlatCell<'a>>,
    ) {
        for (node, (&share, &dist)) in nodes.iter().zip(shares.iter().zip(dists)) {
            if let Node::Group(sub) = node
                && committed_needs_expansion(share, dist)
                && let Some((sub_nodes, sub_plan)) = sole_committed_plan(sub, share, opts)
            {
                push(sub_nodes, &sub_plan.shares, &sub_plan.dists, opts, cells);
                continue;
            }
            cells.push(FlatCell { node, share, dist });
        }
    }
    let mut cells = Vec::new();
    push(nodes, &plan.shares, &plan.dists, opts, &mut cells);
    cells
}

/// The unique plan a committed group resolves to, when exactly
/// one exists across its visible views. Such a group's subtree
/// would be one plan line restating the parent cell, so the
/// caller splices the plan's cells into the parent row instead.
fn sole_committed_plan(
    tg: &TileGroup,
    share: (u8, u8),
    opts: RenderOpts,
) -> Option<(&[Node], Plan)> {
    let mut found: Option<(&[Node], Plan)> = None;
    for view in visible_views(tg, opts.all_views, Some(share)) {
        for plan in enumerate_plans_with_live(&view.nodes, &[share], &opts.live) {
            if plan.goal == (0, 0) {
                continue;
            }
            if found.is_some() {
                return None;
            }
            found = Some((&view.nodes, plan));
        }
    }
    found
}

/// Whether a shape committed to `share` deserves a subtree. A
/// share resolving into more than one block must show how the
/// tiles split regardless of distance, and anything two or more
/// tiles away has development worth showing. Complete and cut
/// shapes, and one-away shapes becoming a single block
/// (34m→1m), are understandable from their plan cell alone.
fn committed_needs_expansion(share: (u8, u8), dist: u8) -> bool {
    let (m, p) = share;
    if (m, p) == (0, 0) || dist == 0 {
        return false;
    }
    dist >= 2 || m + p >= 2
}

/// Renders a view's nodes with each sibling committed to its
/// plan share: groups recurse committed; blocks taking a share
/// beyond what their token implies get it annotated inline
/// (e.g. a taatsu slated to become a mentsu).
fn render_nodes_committed(
    out: &mut String,
    nodes: &[Node],
    plan: &Plan,
    indent_level: usize,
    opts: RenderOpts,
) {
    let indent = DETAIL_LINE_INDENT.repeat(indent_level);
    let mut pending: Vec<String> = Vec::new();
    let flush = |out: &mut String, pending: &mut Vec<String>| {
        if !pending.is_empty() {
            let _ = writeln!(out, "{}{}", indent, pending.join(" "));
            pending.clear();
        }
    };

    // Share annotations distinguish siblings; a lone node's
    // share is already on the group header right above it.
    let annotate = nodes.len() > 1;
    for (node, (&share, &dist)) in nodes.iter().zip(plan.shares.iter().zip(&plan.dists)) {
        match node {
            Node::Block(b) => {
                let token = format_block_token(b);
                if annotate && share != (0, 0) && natural_share(node) != Some(share) {
                    pending.push(format!("{token}→{}", format_share(share, dist)));
                } else {
                    pending.push(token);
                }
            }
            Node::Group(sub) => {
                flush(out, &mut pending);
                render_group(out, sub, indent_level, opts, Some(share));
            }
        }
    }
    flush(out, &mut pending);
}

/// Prints the jointly feasible splits of the parent's goals
/// across a view's sibling shapes, one self-contained row per
/// plan: every cell names the shape and the share it takes
/// (`2355779s→2m:2`), so no cross-referencing with the groups
/// below is needed. Only rendered when at least two siblings
/// are groups: with fewer there is no entanglement to explain.
/// Rows are prefixed with the goal they split when the parent
/// has several goal shares of its own.
fn render_plans(
    out: &mut String,
    nodes: &[Node],
    goals: &[(u8, u8)],
    indent_level: usize,
    opts: RenderOpts,
) {
    let group_children = nodes.iter().filter(|n| matches!(n, Node::Group(_))).count();
    if group_children < 2 {
        return;
    }
    let plans: Vec<Plan> = enumerate_plans_with_live(nodes, goals, &opts.live)
        .into_iter()
        .filter(|p| p.goal != (0, 0))
        .collect();
    if plans.is_empty() {
        return;
    }

    let rows: Vec<Vec<String>> = plans.iter().map(|plan| plan_cells(nodes, plan)).collect();
    let goal_cells: Option<Vec<String>> = (goals.len() > 1).then(|| {
        plans
            .iter()
            .map(|p| format_share(p.goal, p.dists.iter().sum()))
            .collect()
    });

    // Pad by chars, not bytes: cells contain multi-byte '→'.
    let width = |s: &str| s.chars().count();
    let mut widths = vec![0_usize; nodes.len()];
    for row in &rows {
        for (w, cell) in widths.iter_mut().zip(row) {
            *w = (*w).max(width(cell));
        }
    }
    let goal_width = goal_cells
        .iter()
        .flatten()
        .map(|c| width(c))
        .max()
        .unwrap_or(0);

    let label = "Plans:";
    let indent = DETAIL_LINE_INDENT.repeat(indent_level);
    for (i, row) in rows.iter().enumerate() {
        let head = if i == 0 {
            opts.color.neutral(label)
        } else {
            " ".repeat(label.len())
        };
        let mut line = format!("{indent}{head} ");
        if let Some(goal_cells) = &goal_cells {
            let cell = &goal_cells[i];
            let pad = " ".repeat(goal_width - width(cell));
            let _ = write!(line, "{} = ", opts.color.neutral(format!("{cell}{pad}")));
        }
        let cells = row
            .iter()
            .zip(&widths)
            .map(|(cell, &w)| format!("{cell}{}", " ".repeat(w - width(cell))))
            .collect::<Vec<_>>()
            .join("  ");
        let acc = format_acceptance(
            "acc",
            &plans[i].acceptance,
            plans[i].acceptance_count,
            opts.color,
        );
        let _ = writeln!(out, "{}{}  {}", line, cells, acc);
    }
}

/// A block's self-evident share: complete blocks imply what
/// they contribute, so plan cells leave them unannotated.
fn natural_share(node: &Node) -> Option<(u8, u8)> {
    match node {
        Node::Block(Block::Shuntsu(_) | Block::Kotsu(_)) => Some((1, 0)),
        Node::Block(Block::Pair(_)) => Some((0, 1)),
        _ => None,
    }
}

/// One plan as self-contained cells, each fusing a sibling with
/// the share it takes (`2355779s→2m:2`); complete blocks taking
/// their natural share stay bare tokens.
fn plan_cells(nodes: &[Node], plan: &Plan) -> Vec<String> {
    nodes
        .iter()
        .zip(plan.shares.iter().zip(&plan.dists))
        .map(|(node, (&share, &d))| format_plan_cell(node, share, d))
        .collect()
}

fn format_plan_cell(node: &Node, share: (u8, u8), dist: u8) -> String {
    let label = match node {
        Node::Group(tg) => format_tiles(&tg.tiles),
        Node::Block(b) => format_block_token(b),
    };
    if natural_share(node) == Some(share) && dist == 0 {
        label
    } else {
        format!("{label}→{}", format_share(share, dist))
    }
}

/// Summary for a group committed to a single share: the share
/// with its distance, and stats recomputed against that share
/// alone (the uncommitted group stats span all its goals).
fn committed_summary(tg: &TileGroup, share: (u8, u8), opts: RenderOpts) -> String {
    let mut counts = [0_u8; 34];
    for &t in &tg.tiles {
        counts[t as usize] += 1;
    }
    let stats = shape_stats_with_live(&counts, &[share], &opts.live);
    let mut summary = opts
        .color
        .neutral(format!("→{}", format_share(share, stats.distance)));
    if !stats.acceptance.is_empty() {
        let _ = write!(
            summary,
            "  {}",
            format_acceptance("acc", &stats.acceptance, stats.acceptance_count, opts.color),
        );
    }
    if !stats.improvements.is_empty() {
        let _ = write!(
            summary,
            "  {}",
            format_acceptance(
                "imp",
                &stats.improvements,
                stats.improvement_count,
                opts.color
            ),
        );
    }
    summary
}

/// Renders a view's nodes: consecutive blocks are coalesced
/// onto shared lines while nested groups recurse.
fn render_nodes(out: &mut String, nodes: &[Node], indent_level: usize, opts: RenderOpts) {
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
                render_group(out, sub, indent_level, opts, None);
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

    fn render_opts(hand_str: &str, mg: u8, pg: u8, all_views: bool, mode: Mode) -> String {
        let tehai = hand(hand_str).unwrap();
        let root = analyze_hand_styled(&tehai, mg, pg, ViewStyle::Refined);
        let mut live = [0_u8; 34];
        for (l, &c) in live.iter_mut().zip(tehai.iter()) {
            *l = 4_u8.saturating_sub(c);
        }
        let mut out = String::new();
        let opts = RenderOpts {
            color: ColorStyle::disabled(),
            all_views,
            mode,
            live,
        };
        render_group(&mut out, &root, 0, opts, None);
        out
    }

    fn render(hand_str: &str, mg: u8, pg: u8) -> String {
        render_opts(hand_str, mg, pg, false, Mode::Shape)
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

    /// Collapses alignment padding so assertions don't depend
    /// on column widths.
    fn collapse(out: &str) -> String {
        out.lines()
            .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn plan_rows_show_joint_goal_splits() {
        let out = render("34789m77p2355779s", 4, 1);
        let collapsed = collapse(&out);
        // 77p taking the pair entangles with the souzu shape
        // going pure-mentsu...
        assert!(
            collapsed.contains("34m→1m:1 [789m] 77p→1p 2355779s→2m:2"),
            "output:\n{out}"
        );
        // ...while cutting 34m costs a step elsewhere.
        assert!(
            collapsed.contains("34m→cut [789m] 77p→1p 2355779s→3m:3"),
            "output:\n{out}"
        );
        // Nested multi-goal groups prefix rows with the goal
        // being split; the souzu group can hand the pair to
        // 55779s or take two mentsu without it.
        assert!(
            collapsed.contains("1m+1p:1 = 23s→1m:1 55779s→1p"),
            "output:\n{out}"
        );
        assert!(
            collapsed.contains("2m:2 = 23s→1m:1 55779s→1m:1"),
            "output:\n{out}"
        );
    }

    #[test]
    fn cut_only_views_are_hidden_by_default() {
        let out = render("34789m77p2355779s", 4, 1);
        assert!(!out.contains("(3m) (4m)"), "output:\n{out}");
        assert!(!out.contains("(7p) (7p)"), "output:\n{out}");
        // Complete plans legitimately show acc=-, but no
        // remaining view should (those were all cut-only).
        assert!(!out.contains("View 1  acc=-"), "output:\n{out}");
        assert!(!out.contains("View 2  acc=-"), "output:\n{out}");
        // 34m collapses to a single view, so no View headers.
        let collapsed = collapse(&out);
        assert!(
            collapsed.contains("Group: 34m goals cut|1m:1 dist=0 acc=25m{8} imp=34m{6}\n(34m)"),
            "output:\n{out}"
        );

        let all = render_opts("34789m77p2355779s", 4, 1, true, Mode::Shape);
        assert!(all.contains("(3m) (4m)"), "output:\n{all}");
        assert!(all.contains("(7p) (7p)"), "output:\n{all}");
    }

    #[test]
    fn plan_rows_carry_committed_acceptance() {
        let out = render("34789m77p2355779s", 4, 1);
        let collapsed = collapse(&out);
        assert!(
            collapsed.contains("34m→1m:1 [789m] 77p→1p 2355779s→2m:2 acc=25m145678s{28}"),
            "output:\n{out}"
        );
    }

    #[test]
    fn plan_mode_commits_groups_and_filters_views() {
        let out = render_opts("34789m77p2355779s", 4, 1, false, Mode::Plan);
        let collapsed = collapse(&out);
        // Each root plan becomes a subtree of committed groups...
        assert!(
            collapsed.contains("Plan: 34m→1m:1 [789m] 77p→1p 2355779s→2m:2 acc=25m145678s{28}"),
            "output:\n{out}"
        );
        assert!(
            collapsed.contains("Group: 2355779s →2m:2 acc=145678s{20}"),
            "output:\n{out}"
        );
        // ...while cut, complete and one-away shapes stay in
        // their plan cells without subtrees of their own...
        assert!(!out.contains("Group: 77p"), "output:\n{out}");
        assert!(!out.contains("Group: 34m"), "output:\n{out}");
        assert!(!out.contains("Group: 23s"), "output:\n{out}");
        // ...views are merged rather than nested: no View
        // headers, with rows from different block readings of
        // the same tiles listed together in view order...
        assert!(!out.contains("View"), "output:\n{out}");
        assert!(
            collapsed.contains("Plan: 23s→1m:1 55779s→1m:1"),
            "output:\n{out}"
        );
        assert!(
            collapsed.contains("Plan: 235s→1m:1 5779s→1m:1"),
            "output:\n{out}"
        );
        // ...and committing to 2m+1p resolves 2355779s to a
        // single plan, so its cells are pre-expanded into the
        // root plan row rather than nested one level down.
        assert!(
            collapsed.contains(
                "Plan: 34m→1m:1 [789m] 77p→cut 23s→1m:1 55779s→1m+1p:1 acc=25m14578s{24}"
            ),
            "output:\n{out}"
        );
        assert!(!out.contains("Group: 2355779s  →2m+1p:2"), "output:\n{out}");
        // One-away shapes resolving into more than one block
        // still expand: 1m+1p must show which tiles take the
        // pair.
        assert!(
            collapsed.contains("Group: 2355779s →1m+1p:1"),
            "output:\n{out}"
        );
        assert!(
            collapsed.contains(
                "Group: 55779s →1m+1p:1 acc=578s{8} imp=3469s{14}\nPlan: 55s→1p 779s→1m:1"
            ),
            "output:\n{out}"
        );
    }

    #[test]
    fn plan_mode_pre_expands_sole_plan_subtrees() {
        let out = render_opts("34789m77p2355779s", 4, 1, false, Mode::Plan);
        let collapsed = collapse(&out);
        // 5779s committed to 2m resolves to a single plan, so
        // instead of a one-line subtree its cells replace the
        // 5779s cell in the parent rows...
        assert!(
            collapsed.contains("Plan: 235s→cut (57s)→1m:1 79s→1m:1 acc=68s{8}"),
            "output:\n{out}"
        );
        assert!(
            collapsed.contains("Plan: 235s→1m:1 (57s)→1m:1 79s→1m:1 acc=1468s{16}"),
            "output:\n{out}"
        );
        assert!(!out.contains("Group: 5779s"), "output:\n{out}");
        // ...while a group with several committed plans still
        // gets its subtree.
        assert!(out.contains("Group: 55779s"), "output:\n{out}");
    }

    #[test]
    fn plan_mode_all_views_expands_every_shape() {
        let out = render_opts("34789m77p2355779s", 4, 1, true, Mode::Plan);
        assert!(out.contains("Group: 77p  →cut"), "output:\n{out}");
        assert!(out.contains("Group: 34m  →1m:1"), "output:\n{out}");
    }
}
