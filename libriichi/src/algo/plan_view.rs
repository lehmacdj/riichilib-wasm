//! Which parts of a hand's plan tree are worth showing.
//!
//! [`structure`](super::structure) builds every interpretation
//! of a hand and enumerates every plan over it; most of that is
//! noise to a reader. These are the rules that decide what a
//! rendered tree contains: which views of a group survive, when
//! a committed group is spliced into its parent's row instead of
//! getting a subtree, when it expands at all, and how the slack
//! budget for upside plans is spent along a path.
//!
//! They are separate from rendering because they also decide
//! what gets priced: a nested row is priced against the cells
//! of the row above it, so a client that wants the same nested
//! prices as the CLI has to agree on what those cells are.

use super::structure::{
    Block, Draws, Node, Plan, TileGroup, View, counts_of, enumerate_plans_multi, shape_distance,
};
use super::yaku::Cell;

/// What decides which parts of a plan tree exist: the draws,
/// and how much of the tree is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TreeOpts {
    pub draws: Draws,
    /// Show every view and expand every committed group, rather
    /// than hiding the views that only cutting the tiles serves
    /// and splicing groups that resolve to a single plan.
    pub all_views: bool,
    /// The configured slack budget: how many tiles over the
    /// optimal distance an upside plan may be. 0 turns upside
    /// off.
    pub slack: u8,
    /// Slack still spendable on the current path. Starts at
    /// `slack` and drops to 0 below a slack plan, so upside never
    /// compounds.
    pub budget: u8,
}

impl TreeOpts {
    /// The same options for a goal that can use only `live`.
    pub const fn with_live(self, live: [u8; 34]) -> Self {
        Self {
            draws: self.draws.with_live(live),
            ..self
        }
    }

    /// The options for everything below `plan`: a slack plan
    /// spends the path's budget.
    pub const fn below(self, plan: &Plan) -> Self {
        Self {
            budget: self.budget - plan.slack,
            ..self
        }
    }

    /// The views a group shows, committed to `committed` if
    /// given. Views serving only an upgrade share stay hidden
    /// unless a committed share needs them.
    pub fn shown_views(self, tg: &TileGroup, committed: Option<(u8, u8)>) -> Vec<&View> {
        let upgrades = self.slack > 0 && committed.is_some();
        visible_views(tg, self.all_views, committed, upgrades)
    }

    /// The views a group's plans are enumerated over. Wider than
    /// [`TreeOpts::shown_views`] while there is budget to spend,
    /// so slack plans can be judged against every exact one.
    pub fn plan_views(self, tg: &TileGroup, committed: Option<(u8, u8)>) -> Vec<&View> {
        let upgrades = self.slack > 0 && (committed.is_some() || self.budget > 0);
        visible_views(tg, self.all_views, committed, upgrades)
    }

    /// The views of a goal's whole tree: the ones its readings
    /// are scored over.
    pub fn goal_views(self, tg: &TileGroup) -> Vec<&View> {
        visible_views(tg, self.all_views, None, self.slack > 0)
    }
}

/// The views worth showing: by default, views serving only the
/// 'cut' share are dropped — they carry no block structure a
/// real goal can use, and 'cut' in the goals line already says
/// abandoning the group is optimal. With `upgrades`, views that
/// serve an upgrade share survive that cut. A committed share
/// further restricts to views that can serve it (through their
/// goals or, with `upgrades`, their upgrade goals). Falls back
/// to the unrestricted list whenever a filter would leave
/// nothing.
pub fn visible_views(
    tg: &TileGroup,
    all_views: bool,
    committed: Option<(u8, u8)>,
    upgrades: bool,
) -> Vec<&View> {
    let mut views: Vec<&View> = tg.views.iter().collect();
    if !all_views {
        let kept: Vec<&View> = tg
            .views
            .iter()
            .filter(|v| {
                v.goals.iter().any(|&g| g != (0, 0)) || (upgrades && !v.upgrade_goals.is_empty())
            })
            .collect();
        if !kept.is_empty() {
            views = kept;
        }
    }
    if let Some(share) = committed {
        let kept: Vec<&View> = views
            .iter()
            .filter(|v| v.goals.contains(&share) || (upgrades && v.upgrade_goals.contains(&share)))
            .copied()
            .collect();
        if !kept.is_empty() {
            views = kept;
        }
    }
    views
}

/// One cell of a plan row as shown: the node, and the share and
/// distance committed to it.
#[derive(Debug, Clone, Copy)]
pub struct FlatCell<'a> {
    pub node: &'a Node,
    pub share: (u8, u8),
    pub dist: u8,
}

impl FlatCell<'_> {
    /// This cell as the pricer reads it.
    pub fn cell(&self) -> Cell {
        Cell {
            counts: self.node.counts(),
            share: self.share,
            dist: self.dist,
            block: None,
        }
    }
}

/// A plan's cells exactly as the plan states them, one per node.
pub fn plan_cells<'a>(nodes: &'a [Node], plan: &Plan) -> Vec<FlatCell<'a>> {
    nodes
        .iter()
        .zip(plan.shares.iter().zip(&plan.dists))
        .map(|(node, (&share, &dist))| FlatCell { node, share, dist })
        .collect()
}

/// A plan row's cells: [`flatten_plan_cells`], or under
/// `all_views` the plan's own cells, since every group then gets
/// a subtree of its own.
pub fn row_cells<'a>(nodes: &'a [Node], plan: &Plan, t: TreeOpts) -> Vec<FlatCell<'a>> {
    if t.all_views {
        plan_cells(nodes, plan)
    } else {
        flatten_plan_cells(nodes, plan, t)
    }
}

/// A plan's row cells with degenerate subtrees pre-expanded:
/// any committed group cell that resolves to a single exact
/// plan is replaced by that plan's cells, recursively — its
/// subtree (or opaque `tiles→share` cell) would only restate
/// the parent row.
pub fn flatten_plan_cells<'a>(nodes: &'a [Node], plan: &Plan, t: TreeOpts) -> Vec<FlatCell<'a>> {
    fn push<'a>(
        nodes: &'a [Node],
        shares: &[(u8, u8)],
        dists: &[u8],
        t: TreeOpts,
        cells: &mut Vec<FlatCell<'a>>,
    ) {
        for (node, (&share, &dist)) in nodes.iter().zip(shares.iter().zip(dists)) {
            if let Node::Group(sub) = node
                && share != (0, 0)
                && let Some((sub_nodes, sub_plan)) = sole_committed_plan(sub, share, t)
            {
                push(sub_nodes, &sub_plan.shares, &sub_plan.dists, t, cells);
                continue;
            }
            cells.push(FlatCell { node, share, dist });
        }
    }
    let mut cells = Vec::new();
    push(nodes, &plan.shares, &plan.dists, t, &mut cells);
    cells
}

/// The unique plan a committed group resolves to, when exactly
/// one survives across its visible views at the current budget
/// and it is exact. Such a group's subtree would be one plan
/// line restating the parent cell, so the caller splices the
/// plan's cells into the parent row instead. A group that also
/// keeps upside plans is never spliced — its subtree has more
/// to say than the parent cell.
fn sole_committed_plan(tg: &TileGroup, share: (u8, u8), t: TreeOpts) -> Option<(&[Node], Plan)> {
    let views = visible_views(tg, t.all_views, Some(share), t.slack > 0);
    let lists: Vec<&[Node]> = views.iter().map(|v| v.nodes.as_slice()).collect();
    let per_view = enumerate_plans_multi(
        &lists,
        &[share],
        &t.draws.live,
        t.draws.unseen,
        t.budget,
        t.draws.horizon,
    );
    let mut found: Option<(&[Node], Plan)> = None;
    for (view, plans) in views.iter().zip(per_view) {
        for plan in plans {
            if plan.goal == (0, 0) {
                continue;
            }
            if found.is_some() {
                return None;
            }
            found = Some((&view.nodes, plan));
        }
    }
    found.filter(|(_, plan)| plan.slack == 0)
}

/// Whether a shape committed to `share` deserves its own
/// structure (a subtree, or splicing when it resolves to a sole
/// plan). A share resolving into more than one block must show
/// how the tiles split, and anything two or more tiles away has
/// development worth showing. Cut shapes and single-target
/// shapes at most one tile away (34m→1m) are understandable
/// from their plan cell alone — including their upside, which
/// their improvement tiles already summarize.
pub fn committed_needs_expansion(share: (u8, u8), dist: u8) -> bool {
    let (m, p) = share;
    if (m, p) == (0, 0) {
        return false;
    }
    dist >= 2 || m + p >= 2
}

/// The single block a committed group is left with, when its
/// share admits exactly one visible reading of one block
/// (23p→1m is just the taatsu): such a cell reads as that
/// block. Only exact servers count — a reading that needs slack
/// to serve the share doesn't change what the cell is.
pub fn committed_single_block(tg: &TileGroup, share: (u8, u8), all_views: bool) -> Option<&Block> {
    match visible_views(tg, all_views, Some(share), false)[..] {
        [view] => match view.nodes.as_slice() {
            [Node::Block(b)] => Some(b),
            _ => None,
        },
        _ => None,
    }
}

/// Whether a group already holds `share` complete. Its plans
/// are then namings of the same finished tiles: they are worth
/// listing but not pricing, since dividing a row's odds between
/// them would invent a choice.
pub fn holds_complete(tg: &TileGroup, share: (u8, u8)) -> bool {
    shape_distance(&counts_of(&tg.tiles), share.0, share.1) == 0
}

/// Whether some group of this tree reads exactly these tiles.
pub fn group_holds(tg: &TileGroup, tiles: &[u8]) -> bool {
    if tg.tiles == tiles {
        return true;
    }
    tg.views.iter().any(|v| {
        v.nodes.iter().any(|n| match n {
            Node::Group(sub) => group_holds(sub, tiles),
            Node::Block(_) => false,
        })
    })
}

/// The slack plans among `per_view`, as (view, plan), widest
/// promotion first. They are not competing with the exact
/// plans — each explains a draw the exact ones miss — so they
/// are listed after them, in their own order.
pub fn upside_plans(per_view: &[Vec<Plan>]) -> Vec<(usize, &Plan)> {
    let mut upside: Vec<(usize, &Plan)> = per_view
        .iter()
        .enumerate()
        .flat_map(|(vi, plans)| plans.iter().filter(|p| p.slack > 0).map(move |p| (vi, p)))
        .collect();
    upside.sort_by(|a, b| b.1.promotion_count.cmp(&a.1.promotion_count));
    upside
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::algo::structure::{
        DEFAULT_PLAN_HORIZON, ShapeStats, ViewStyle, analyze_hand_slack, enumerate_plans_multi,
    };
    use crate::hand::hand;

    fn view(goals: &[(u8, u8)], upgrade_goals: &[(u8, u8)]) -> View {
        View {
            nodes: Vec::new(),
            goals: goals.to_vec(),
            upgrade_goals: upgrade_goals.to_vec(),
            acceptance: Vec::new(),
            acceptance_count: 0,
        }
    }

    fn group(views: Vec<View>) -> TileGroup {
        TileGroup {
            tiles: Vec::new(),
            goals: Vec::new(),
            upgrade_goals: Vec::new(),
            stats: ShapeStats {
                distance: 0,
                acceptance: Vec::new(),
                acceptance_count: 0,
                improvements: Vec::new(),
                improvement_count: 0,
            },
            views,
        }
    }

    #[test]
    fn a_view_serving_only_the_cut_is_hidden_unless_nothing_else_is_left() {
        let tg = group(vec![view(&[(0, 0)], &[]), view(&[(1, 0)], &[])]);
        assert_eq!(visible_views(&tg, false, None, false).len(), 1);
        assert_eq!(visible_views(&tg, true, None, false).len(), 2);
        // Upside keeps a cut-only view that serves an upgrade.
        let tg = group(vec![view(&[(0, 0)], &[(1, 0)]), view(&[(1, 0)], &[])]);
        assert_eq!(visible_views(&tg, false, None, false).len(), 1);
        assert_eq!(visible_views(&tg, false, None, true).len(), 2);
        // A filter that would leave nothing leaves everything.
        let tg = group(vec![view(&[(0, 0)], &[]), view(&[(0, 0)], &[])]);
        assert_eq!(visible_views(&tg, false, None, false).len(), 2);
        let tg = group(vec![view(&[(1, 0)], &[]), view(&[(0, 1)], &[])]);
        assert_eq!(visible_views(&tg, false, Some((0, 1)), false).len(), 1);
        assert_eq!(visible_views(&tg, false, Some((2, 0)), false).len(), 2);
    }

    #[test]
    fn a_group_with_one_plan_is_spliced_into_its_parent_row() {
        // In 34789m77p2355779s, 5779s committed to two mentsu
        // can only be (57s)(79s): its subtree would be one row
        // restating the parent cell, so the row shows the two
        // blocks in its place.
        let tehai = hand("34789m77p2355779s").unwrap();
        let root = analyze_hand_slack(&tehai, 4, 1, ViewStyle::Refined, 0);
        let t = TreeOpts {
            draws: Draws::for_hand(&tehai, DEFAULT_PLAN_HORIZON),
            all_views: false,
            slack: 0,
            budget: 0,
        };
        let sub_tiles = hand("5779s").unwrap();
        let is_sub =
            |c: &FlatCell<'_>| matches!(c.node, Node::Group(g) if counts_of(&g.tiles) == sub_tiles);
        let mut spliced = 0;
        let mut search = vec![&root];
        while let Some(tg) = search.pop() {
            for v in &tg.views {
                search.extend(v.nodes.iter().filter_map(|n| match n {
                    Node::Group(g) => Some(&**g),
                    Node::Block(_) => None,
                }));
                let plans = enumerate_plans_multi(
                    &[v.nodes.as_slice()],
                    &tg.goals,
                    &t.draws.live,
                    t.draws.unseen,
                    0,
                    t.draws.horizon,
                );
                for plan in &plans[0] {
                    let raw = plan_cells(&v.nodes, plan);
                    if !raw.iter().any(|c| is_sub(c) && c.share == (2, 0)) {
                        continue;
                    }
                    let flat = flatten_plan_cells(&v.nodes, plan, t);
                    assert!(!flat.iter().any(&is_sub));
                    assert!(
                        flat.iter()
                            .any(|c| matches!(c.node, Node::Block(Block::Kanchan(22, 24))))
                    );
                    assert!(
                        flat.iter()
                            .any(|c| matches!(c.node, Node::Block(Block::Kanchan(24, 26))))
                    );
                    // Under all_views every group keeps its own row.
                    let all = TreeOpts {
                        all_views: true,
                        ..t
                    };
                    assert!(row_cells(&v.nodes, plan, all).iter().any(&is_sub));
                    spliced += 1;
                }
            }
        }
        assert!(spliced > 0);
    }
}
