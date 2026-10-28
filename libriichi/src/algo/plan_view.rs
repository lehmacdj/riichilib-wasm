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
//! of the row above it, so clients that want the same nested
//! prices have to agree on what those cells are.

use super::structure::{
    Block, Draws, Node, Plan, PlanScorer, TileGroup, View, counts_of, enumerate_plans_multi,
    shape_distance, shape_stats_with_live,
};
use super::yaku::{Cell, Context, Yaku, count_dora};
use std::collections::BTreeMap;

/// What a node of a view is for, as its view's exact plans agree
/// (see [`TreeOpts::roles`]): the share every plan keeping it
/// gives it, `(0, 0)` where every plan cuts it, or `None` where
/// the plans keeping it disagree.
pub type Role = Option<(u8, u8)>;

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
    budget: u8,
}

impl TreeOpts {
    /// Options reading `draws`, with `slack` tiles of upside to
    /// spend on every path.
    pub const fn new(draws: Draws, all_views: bool, slack: u8) -> Self {
        Self {
            draws,
            all_views,
            slack,
            budget: slack,
        }
    }

    /// The same options for a goal that can use only `live`.
    pub const fn with_live(self, live: [u8; 34]) -> Self {
        Self {
            draws: self.draws.with_live(live),
            ..self
        }
    }

    /// The options for everything below `plan`: a slack plan
    /// spends the path's budget, and a plan that cuts a cell has
    /// named the tile a hand owing a discard throws now.
    pub fn below(self, plan: &Plan) -> Self {
        let mut draws = self.draws;
        draws.discard_first &= !plan.shares.contains(&(0, 0));
        Self {
            draws,
            budget: self.budget - plan.slack,
            ..self
        }
    }

    /// The views a group shows, committed to `committed` if
    /// given. Views serving only an upgrade share stay hidden
    /// unless a committed share needs them.
    pub fn shown_views(self, tg: &TileGroup, committed: Option<(u8, u8)>) -> Vec<&View> {
        let upgrades = self.slack > 0 && committed.is_some();
        visible_views(tg, self, committed, upgrades)
    }

    /// The views a group's plans are enumerated over. Wider than
    /// [`TreeOpts::shown_views`] while there is budget to spend,
    /// so slack plans can be judged against every exact one.
    pub fn plan_views(self, tg: &TileGroup, committed: Option<(u8, u8)>) -> Vec<&View> {
        let upgrades = self.slack > 0 && (committed.is_some() || self.budget > 0);
        visible_views(tg, self, committed, upgrades)
    }

    /// The views of a goal's whole tree: the ones its readings
    /// are scored over.
    pub fn goal_views(self, tg: &TileGroup) -> Vec<&View> {
        visible_views(tg, self, None, self.slack > 0)
    }

    /// Every plan of `views` against `goals`, per view, as a
    /// tree lists them: [`enumerate_plans_multi`] at this path's
    /// budget, less the exact plans that keep a tile the hand
    /// must throw now (see [`keeps_owed_discard`]) and those a
    /// taatsu read as the pair subsumes (see [`pairs_wider`]).
    pub fn plans(self, views: &[&View], goals: &[(u8, u8)]) -> Vec<Vec<Plan>> {
        let lists: Vec<&[Node]> = views.iter().map(|v| v.nodes.as_slice()).collect();
        let mut per_view = enumerate_plans_multi(
            &lists,
            goals,
            &self.draws.live,
            self.draws.unseen,
            self.budget,
            self.draws.horizon,
        );
        if self.draws.discard_first {
            for (nodes, plans) in lists.iter().zip(&mut per_view) {
                plans.retain(|p| p.slack > 0 || !keeps_owed_discard(nodes, p));
            }
        }
        let held: Vec<Vec<[u8; 34]>> = lists
            .iter()
            .zip(&per_view)
            .map(|(nodes, plans)| plans.iter().map(|p| kept_tiles(nodes, p)).collect())
            .collect();
        let pairers: Vec<(&Plan, &[u8; 34])> = lists
            .iter()
            .zip(&per_view)
            .zip(&held)
            .flat_map(|((nodes, plans), held)| {
                plans
                    .iter()
                    .zip(held)
                    .filter(|(p, _)| p.slack == 0 && pairs_a_taatsu(nodes, p))
            })
            .collect();
        let keep: Vec<Vec<bool>> = per_view
            .iter()
            .zip(&held)
            .map(|(plans, held)| {
                plans
                    .iter()
                    .zip(held)
                    .map(|(p, kept)| {
                        p.slack > 0
                            || !pairers
                                .iter()
                                .any(|&(w, w_kept)| pairs_wider(w, w_kept, p, kept))
                    })
                    .collect()
            })
            .collect();
        for (plans, keep) in per_view.iter_mut().zip(keep) {
            let mut keep = keep.into_iter();
            plans.retain(|_| keep.next().unwrap_or(true));
        }
        per_view
    }

    /// The [`Role`] of each node of each of `views`, by the exact
    /// plans of those views against `goals`, per view and node:
    /// `None` also where the view has no plan, and 55s, the pair
    /// in one plan and a mentsu seed in another, has none.
    /// A plan cutting a node says nothing about what it is for
    /// when kept. Upside plans don't count: a share reached only
    /// by spending slack is not what the hand forces.
    pub fn roles(self, views: &[&View], goals: &[(u8, u8)]) -> Vec<Vec<Role>> {
        let exact = Self { budget: 0, ..self };
        let per_view = exact.plans(views, goals);
        views
            .iter()
            .zip(&per_view)
            .map(|(view, plans)| {
                (0..view.nodes.len())
                    .map(|i| {
                        let mut kept = plans.iter().map(|p| p.shares[i]).filter(|&s| s != (0, 0));
                        match kept.next() {
                            None => (!plans.is_empty()).then_some((0, 0)),
                            Some(share) => kept.all(|s| s == share).then_some(share),
                        }
                    })
                    .collect()
            })
            .collect()
    }
}

/// Whether `plan`, in a hand that must throw a tile before its
/// next draw, keeps that tile. A taatsu read as the pair holds a
/// tile more than the pair, but which tile goes is decided by the
/// draw that pairs it, so it cannot be the one thrown now; a plan
/// cutting nothing else has nothing to throw. (Its sub-plans may
/// cut, which this cannot see, so it errs toward the split
/// readings that name the discard.)
fn keeps_owed_discard(nodes: &[Node], plan: &Plan) -> bool {
    pairs_a_taatsu(nodes, plan) && !plan.shares.contains(&(0, 0))
}

/// Whether `plan` reads a taatsu as the pair.
fn pairs_a_taatsu(nodes: &[Node], plan: &Plan) -> bool {
    nodes.iter().zip(&plan.shares).any(|(node, &share)| {
        share == (0, 1)
            && matches!(
                node,
                Node::Block(Block::Ryanmen(..) | Block::Kanchan(..) | Block::Penchan(..))
            )
    })
}

/// The tiles a plan keeps: every cell it does not cut. A group
/// cell counts whole, though its own plans may cut a tile, which
/// only ever makes a plan look harder to subsume.
fn kept_tiles(nodes: &[Node], plan: &Plan) -> [u8; 34] {
    let mut kept = [0_u8; 34];
    for (node, &share) in nodes.iter().zip(&plan.shares) {
        if share != (0, 0) {
            for (k, c) in kept.iter_mut().zip(node.counts()) {
                *k += c;
            }
        }
    }
    kept
}

/// Whether `w`, a plan reading a taatsu as the pair, says
/// everything the exact plan `p` for the same goal does: it
/// keeps every tile `p` keeps, accepts every tile `p` accepts,
/// and does one or the other more. `{4m} ~6m` is such a plan
/// against `{46m}`: cutting one tile of the taatsu gives up the
/// other tile's chance to pair and gains nothing. (Only where no
/// discard is owed: [`keeps_owed_discard`] has already removed a
/// `w` that keeps the tile a hand must throw now.)
fn pairs_wider(w: &Plan, w_kept: &[u8; 34], p: &Plan, p_kept: &[u8; 34]) -> bool {
    let held = p_kept.iter().zip(w_kept).all(|(a, b)| a <= b);
    let accepted = p.acceptance.iter().all(|t| w.acceptance.contains(t));
    w.goal == p.goal
        && held
        && accepted
        && (p_kept != w_kept || p.acceptance.len() < w.acceptance.len())
}

/// The views worth showing: by default, views serving only the
/// cut share `(0, 0)` are dropped — they carry no block
/// structure a real goal can use, and the group's own cut goal
/// already says abandoning it is optimal — and so are views
/// that a taatsu read whole or split says no more than (see
/// [`subsumes`]). With `upgrades`, views that
/// serve an upgrade share survive the cut. A committed share
/// further restricts to views that can serve it (through their
/// goals or, with `upgrades`, their upgrade goals). Falls back
/// to the unrestricted list whenever a filter would leave
/// nothing.
pub fn visible_views(
    tg: &TileGroup,
    t: TreeOpts,
    committed: Option<(u8, u8)>,
    upgrades: bool,
) -> Vec<&View> {
    let mut views: Vec<&View> = tg.views.iter().collect();
    if !t.all_views {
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
        let all = views.clone();
        views.retain(|&v| {
            !all.iter()
                .any(|&w| subsumes(w, v, t.draws.discard_first, upgrades))
        });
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

/// Whether view `w` says everything view `v` does, where one is
/// the other with a taatsu split into its two lone tiles: `w`
/// serves every share `v` serves and accepts every tile `v`
/// accepts. Once a taatsu can be the pair, the split reading's
/// pair — either tile pairing up — is the taatsu's own, and
/// keeping both tiles keeps both chances, so the whole taatsu
/// subsumes its split. Not while the hand owes a discard: then
/// one of the tiles goes now, the split reading is the one that
/// says which, and it is the whole taatsu that is subsumed.
fn subsumes(w: &View, v: &View, discard_first: bool, upgrades: bool) -> bool {
    let (whole, split) = if discard_first { (v, w) } else { (w, v) };
    let serves = |g: &(u8, u8)| w.goals.contains(g) || (upgrades && w.upgrade_goals.contains(g));
    splits_a_taatsu(&whole.nodes, &split.nodes)
        && v.goals.iter().all(serves)
        && (!upgrades || v.upgrade_goals.iter().all(serves))
        && v.acceptance.iter().all(|t| w.acceptance.contains(t))
}

/// Whether `split` is `whole` with one taatsu replaced by its
/// two tiles as lone tiles.
fn splits_a_taatsu(whole: &[Node], split: &[Node]) -> bool {
    split.len() == whole.len() + 1
        && whole.iter().enumerate().any(|(k, node)| {
            let Node::Block(Block::Ryanmen(a, b) | Block::Kanchan(a, b) | Block::Penchan(a, b)) =
                node
            else {
                return false;
            };
            let lone = [
                Node::Block(Block::Isolated(*a)),
                Node::Block(Block::Isolated(*b)),
            ];
            let mut left: Vec<&Node> = split.iter().collect();
            whole
                .iter()
                .enumerate()
                .filter(|&(at, _)| at != k)
                .map(|(_, n)| n)
                .chain(&lone)
                .all(|n| match left.iter().position(|m| *m == n) {
                    Some(at) => {
                        left.swap_remove(at);
                        true
                    }
                    None => false,
                })
        })
}

/// Folds, in every view of `tg`, the lone tiles no reading can
/// tell apart into one [`Node::Class`] cell.
///
/// Plans assign shares to cells, so seven isolated honours are
/// seven cells, and every way of choosing which one pairs is a
/// row of its own repeating the same subtree — 56 rows where a
/// player sees one decision. Folded, they are one cell (seven
/// honours sharing one pair) whose numbers are computed from all
/// its tiles at once, so its acceptance is honestly every
/// member's.
///
/// Two lone tiles of a view are interchangeable when swapping
/// them changes nothing a plan shows, which is decided on what
/// goes in rather than on what comes out:
/// - the same live copies, and for the pair and the mentsu
///   share the same distance, acceptance and improvement counts
///   and completion odds over `draws`;
/// - the same `role`, which is what the hand's value makes of
///   the tile (see [`value_role`]; [`plain_role`] when the
///   hand is ranked on speed alone);
/// - and neither reaches anything another tile of the view
///   reaches (a number tile reaches two steps either way in its
///   suit, an honour only itself), since a member whose draws
///   another cell also wants would change that cell's numbers.
pub fn fold_interchangeable(tg: &TileGroup, draws: Draws, role: &dyn Fn(u8) -> u32) -> TileGroup {
    let mut scorer = PlanScorer::new(&draws.live, draws.unseen, draws.horizon);
    fold_group(tg, draws, role, &mut scorer)
}

fn fold_group(
    tg: &TileGroup,
    draws: Draws,
    role: &dyn Fn(u8) -> u32,
    scorer: &mut PlanScorer,
) -> TileGroup {
    let views = tg
        .views
        .iter()
        .map(|v| View {
            nodes: fold_nodes(&v.nodes, draws, role, scorer),
            ..v.clone()
        })
        .collect();
    TileGroup {
        views,
        ..tg.clone()
    }
}

fn fold_nodes(
    nodes: &[Node],
    draws: Draws,
    role: &dyn Fn(u8) -> u32,
    scorer: &mut PlanScorer,
) -> Vec<Node> {
    let mut held = [0_u8; 34];
    for node in nodes {
        for (h, c) in held.iter_mut().zip(node.counts()) {
            *h += c;
        }
    }
    // A lone tile that shares its reach with no other tile of
    // the view, keyed by everything a plan could show about it.
    let mut classes: BTreeMap<Vec<i64>, Vec<u8>> = BTreeMap::new();
    for node in nodes {
        let Node::Block(Block::Isolated(t)) = *node else {
            continue;
        };
        let mine = reach(t);
        let crowded = held[t as usize] > 1
            || (0..34_u8)
                .filter(|&other| other != t && held[other as usize] > 0)
                .any(|other| reach(other).iter().any(|r| mine.contains(r)));
        if crowded {
            continue;
        }
        let mut counts = [0_u8; 34];
        counts[t as usize] = 1;
        let mut key = vec![i64::from(draws.live[t as usize]), i64::from(role(t))];
        for share in [(0, 1), (1, 0)] {
            let stats = shape_stats_with_live(&counts, &[share], &draws.live);
            key.extend([
                i64::from(stats.distance),
                i64::from(stats.acceptance_count),
                i64::from(stats.improvement_count),
                (scorer.odds(&counts, share) * 1e9).round() as i64,
            ]);
        }
        classes.entry(key).or_default().push(t);
    }
    let mut folded: Vec<Node> = Vec::with_capacity(nodes.len());
    for node in nodes {
        match node {
            Node::Group(sub) => {
                folded.push(Node::Group(Box::new(fold_group(sub, draws, role, scorer))));
            }
            Node::Block(Block::Isolated(t)) => {
                match classes
                    .values()
                    .find(|members| members.len() > 1 && members.contains(t))
                {
                    // The class stands where its first member did.
                    Some(members) if members[0] == *t => folded.push(Node::Class(members.clone())),
                    Some(_) => {}
                    None => folded.push(node.clone()),
                }
            }
            _ => folded.push(node.clone()),
        }
    }
    folded
}

/// The tiles a lone tile can take part in a block with: two
/// steps either way in its suit for a number tile, only itself
/// for an honour. Whatever a lone tile accepts is among them.
pub(crate) fn reach(t: u8) -> Vec<u8> {
    if t >= 27 {
        return vec![t];
    }
    let local = t % 9;
    (local.saturating_sub(2)..=(local + 2).min(8))
        .map(|l| t - local + l)
        .collect()
}

/// Every tile plays the same part in a hand ranked on speed
/// alone.
pub const fn plain_role(_tile: u8) -> u32 {
    0
}

/// The part a tile plays in the hand's value, for
/// [`fold_interchangeable`] under pricing. A number tile is its
/// own: its suit decides the flushes, its number tanyao, chanta
/// and which runs sanshoku, ittsu and iipeiko can use. An
/// honour's is the han it would score as a triplet (a dragon, the
/// seat or round wind, or a guest wind worth nothing — the same
/// split pinfu's pair makes) and the dora it is.
pub fn value_role(ctx: Context, dora_indicators: &[u8]) -> impl Fn(u8) -> u32 + '_ {
    move |t| {
        if t < 27 {
            return 1000 + u32::from(t);
        }
        let mut counts = [0_u8; 34];
        counts[t as usize] = 1;
        u32::from(Yaku::Yakuhai(t).han(ctx)) * 16 + u32::from(count_dora(&counts, dora_indicators))
    }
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

    /// The cells this one stands for, as the rows the tree would
    /// have listed had it not folded: a [`Node::Class`] is each
    /// of its [`member_choices`], every member a lone-tile cell
    /// of its own taking its part of the share or cut; any other
    /// cell is just itself.
    ///
    /// A class keeps only as many members as its share has
    /// blocks, so read whole it would hold every member at once:
    /// all their dora, and a choice of yakuhai of which one
    /// reading can credit only the first. Its members are alike
    /// in everything the fold looks at, so choices that hand out
    /// the same shares are one row priced once and relabelled
    /// (see [`Choice::relabels`]).
    pub fn alternatives(&self) -> Vec<Choice> {
        let Node::Class(members) = self.node else {
            return vec![Choice {
                cells: vec![self.cell()],
                relabels: vec![Vec::new()],
            }];
        };
        let mut res: Vec<(Vec<(u8, u8)>, Choice)> = Vec::new();
        for choice in member_choices(members, self.share, self.dist) {
            let mut pattern = choice.clone();
            pattern.sort_unstable();
            if let Some((_, first)) = res.iter_mut().find(|(p, _)| *p == pattern) {
                // Each member of the first such choice stands for
                // the member taking the same share here, in turn.
                let mut taken = vec![false; members.len()];
                let relabel = first
                    .cells
                    .iter()
                    .zip(members)
                    .filter(|(cell, _)| cell.share != (0, 0))
                    .map(|(cell, &from)| {
                        let at = (0..members.len())
                            .find(|&at| !taken[at] && choice[at] == cell.share)
                            .expect("the same shares");
                        taken[at] = true;
                        (from, members[at])
                    })
                    .collect();
                first.relabels.push(relabel);
                continue;
            }
            let cells = members
                .iter()
                .zip(choice)
                .map(|(&m, share)| {
                    let counts = counts_of(&[m]);
                    Cell {
                        counts,
                        share,
                        dist: shape_distance(&counts, share.0, share.1),
                        block: None,
                    }
                })
                .collect();
            res.push((
                pattern,
                Choice {
                    cells,
                    relabels: vec![Vec::new()],
                },
            ));
        }
        res.into_iter().map(|(_, choice)| choice).collect()
    }
}

/// One row a cell stands for, as the pricer reads it, and every
/// other row that differs from it only in which members of a
/// class take its shares.
#[derive(Debug, Clone)]
pub struct Choice {
    pub cells: Vec<Cell>,
    /// One entry per row this choice prices: the members it
    /// renames, from the member this choice keeps to the one
    /// that row keeps in its place. The first is this row
    /// itself, renaming nothing.
    pub relabels: Vec<Vec<(u8, u8)>>,
}

/// The rows a class cell committed to `share` at `dist` draws
/// folds: every way of handing the share's blocks to its members
/// that owes those draws, as the share each member takes, in
/// member order. A member is a lone tile, so while there are
/// members enough each takes at most one block, and the members
/// left over are cut.
pub fn member_choices(members: &[u8], share: (u8, u8), dist: u8) -> Vec<Vec<(u8, u8)>> {
    fn go(
        members: &[u8],
        share: (u8, u8),
        dist: u8,
        taken: &mut Vec<(u8, u8)>,
        out: &mut Vec<Vec<(u8, u8)>>,
    ) {
        let Some((&m, rest)) = members.split_first() else {
            if share == (0, 0) && dist == 0 {
                out.push(taken.clone());
            }
            return;
        };
        for a in 0..=share.0 {
            for b in 0..=share.1 {
                let owed = shape_distance(&counts_of(&[m]), a, b);
                if owed > dist {
                    continue;
                }
                taken.push((a, b));
                go(rest, (share.0 - a, share.1 - b), dist - owed, taken, out);
                taken.pop();
            }
        }
    }
    let mut out = Vec::new();
    go(members, share, dist, &mut Vec::new(), &mut out);
    out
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
/// subtree (or its cell as one committed share) would only restate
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
    let views = visible_views(tg, t, Some(share), t.slack > 0);
    let per_view = t.plans(&views, &[share]);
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

/// Whether a group cell committed to `share` unfolds into a
/// subtree (or, when it resolves to a sole plan, is spliced into
/// its row). A group cell is either a block token or it unfolds:
/// one whose share admits a single reading of one block reads as
/// that block (see [`committed_single_block`]), and any other
/// hides a choice — which reading, and which tiles go — that is
/// the decision a player makes about the shape. A cut cell
/// contributes nothing and has nothing to show.
pub fn committed_needs_expansion(tg: &TileGroup, share: (u8, u8), t: TreeOpts) -> bool {
    share != (0, 0) && committed_single_block(tg, share, t).is_none()
}

/// The single block a committed group is left with, when its
/// share admits exactly one visible reading of one block (23p
/// committed to one mentsu is just the taatsu): such a cell
/// reads as that block. Only exact servers count — a reading that needs slack
/// to serve the share doesn't change what the cell is, and a
/// lone view left only because no view serves the share is not
/// the share's reading.
pub fn committed_single_block(tg: &TileGroup, share: (u8, u8), t: TreeOpts) -> Option<&Block> {
    match visible_views(tg, t, Some(share), false)[..] {
        [view] if view.goals.contains(&share) => match view.nodes.as_slice() {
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
            Node::Block(_) | Node::Class(_) => false,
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
    use crate::tu8;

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

    fn opts(all_views: bool) -> TreeOpts {
        TreeOpts {
            draws: Draws::for_hand(&[0; 34], DEFAULT_PLAN_HORIZON),
            all_views,
            slack: 0,
            budget: 0,
        }
    }

    #[test]
    fn a_view_serving_only_the_cut_is_hidden_unless_nothing_else_is_left() {
        let tg = group(vec![view(&[(0, 0)], &[]), view(&[(1, 0)], &[])]);
        assert_eq!(visible_views(&tg, opts(false), None, false).len(), 1);
        assert_eq!(visible_views(&tg, opts(true), None, false).len(), 2);
        // Upside keeps a cut-only view that serves an upgrade.
        let tg = group(vec![view(&[(0, 0)], &[(1, 0)]), view(&[(1, 0)], &[])]);
        assert_eq!(visible_views(&tg, opts(false), None, false).len(), 1);
        assert_eq!(visible_views(&tg, opts(false), None, true).len(), 2);
        // A filter that would leave nothing leaves everything.
        let tg = group(vec![view(&[(0, 0)], &[]), view(&[(0, 0)], &[])]);
        assert_eq!(visible_views(&tg, opts(false), None, false).len(), 2);
        let tg = group(vec![view(&[(1, 0)], &[]), view(&[(0, 1)], &[])]);
        assert_eq!(
            visible_views(&tg, opts(false), Some((0, 1)), false).len(),
            1
        );
        assert_eq!(
            visible_views(&tg, opts(false), Some((2, 0)), false).len(),
            2
        );
    }

    /// A hand's tree and the options it is read with.
    fn tree(hand_str: &str) -> (TileGroup, TreeOpts) {
        let tehai = hand(hand_str).unwrap();
        let count = tehai.iter().sum();
        let (mg, pg) = crate::algo::structure::default_goal(count);
        let root = analyze_hand_slack(&tehai, mg, pg, ViewStyle::Refined, 0);
        let t = TreeOpts {
            draws: Draws::for_hand(&tehai, DEFAULT_PLAN_HORIZON),
            all_views: false,
            slack: 0,
            budget: 0,
        };
        (root, t)
    }

    /// Every row the tree shows, as its cells: the root's rows
    /// and, recursively, the rows of each committed group cell.
    fn rows(
        tg: &TileGroup,
        committed: Option<(u8, u8)>,
        t: TreeOpts,
    ) -> Vec<Vec<(Node, (u8, u8))>> {
        let goals = committed.map_or_else(|| tg.goals.clone(), |share| vec![share]);
        let views = t.plan_views(tg, committed);
        let mut out = Vec::new();
        for (view, plans) in views.iter().zip(t.plans(&views, &goals)) {
            for plan in plans.iter().filter(|p| p.goal != (0, 0)) {
                let below = t.below(plan);
                let cells = flatten_plan_cells(&view.nodes, plan, below);
                out.push(cells.iter().map(|c| (c.node.clone(), c.share)).collect());
                for c in &cells {
                    if let Node::Group(sub) = c.node
                        && c.share != (0, 0)
                    {
                        out.extend(rows(sub, Some(c.share), below));
                    }
                }
            }
        }
        out
    }

    /// What each node of each of `tg`'s shown views is for, by
    /// the node's tiles.
    fn roles_of(tg: &TileGroup, t: TreeOpts) -> Vec<Vec<(Vec<u8>, Role)>> {
        let views = t.shown_views(tg, None);
        views
            .iter()
            .zip(t.roles(&views, &tg.goals))
            .map(|(view, roles)| {
                view.nodes
                    .iter()
                    .map(|n| match n {
                        Node::Group(sub) => sub.tiles.clone(),
                        Node::Block(b) => b.tiles(),
                        Node::Class(tiles) => tiles.clone(),
                    })
                    .zip(roles)
                    .collect()
            })
            .collect()
    }

    #[test]
    fn a_role_is_what_every_plan_keeping_the_node_agrees_on() {
        let tiles = |s: &str| crate::algo::structure::tiles_of(&hand(s).unwrap());
        let (root, t) = tree("2355779s123m456p1z");
        let roles = roles_of(&root, t);
        let [view] = roles.as_slice() else {
            panic!("{roles:?}")
        };
        let role = |s: &str| {
            view.iter()
                .find(|(held, _)| *held == tiles(s))
                .unwrap_or_else(|| panic!("{s} in {view:?}"))
                .1
        };
        // A complete mentsu and a taatsu every plan reads as one.
        assert_eq!(role("123m"), Some((1, 0)));
        assert_eq!(role("23s"), Some((1, 0)));
        // The pair of one plan and a mentsu seed of another.
        assert_eq!(role("55s"), None);
        // Every plan throws it.
        assert_eq!(role("1z"), Some((0, 0)));

        let Some(Node::Group(sub)) = root.views[0]
            .nodes
            .iter()
            .find(|n| matches!(n, Node::Group(g) if g.tiles == tiles("779s")))
        else {
            panic!("no 779s group")
        };
        let roles = roles_of(sub, t);
        // View 1 keeps 79s for a mentsu; View 2 keeps 77s as
        // the pair for one goal and a mentsu seed for the other.
        let kanchan = roles
            .iter()
            .flatten()
            .find(|(held, _)| *held == tiles("79s"));
        assert_eq!(kanchan.map(|r| r.1), Some(Some((1, 0))), "{roles:?}");
        let pair = roles
            .iter()
            .flatten()
            .find(|(held, _)| *held == tiles("77s"));
        assert_eq!(pair.map(|r| r.1), Some(None), "{roles:?}");
    }

    fn is_taatsu(node: &Node) -> bool {
        matches!(
            node,
            Node::Block(Block::Ryanmen(..) | Block::Kanchan(..) | Block::Penchan(..))
        )
    }

    #[test]
    fn a_taatsu_serving_the_pair_is_read_whole() {
        // Beside a complete hand, 23p as the pair is {23p}, not
        // {2p} ~3p and ~2p {3p}: the split readings keep less and
        // accept less.
        let (root, t) = tree("334455m2367p789s");
        let rows = rows(&root, None, t);
        assert!(rows.iter().any(|row| row.iter().any(|(n, share)| {
            *share == (0, 1) && *n == Node::Block(Block::Ryanmen(tu8!(2p), tu8!(3p)))
        })));
        for row in &rows {
            assert!(
                !row.iter().any(|(n, share)| *share == (0, 1)
                    && matches!(n, Node::Block(Block::Isolated(t)) if *t == tu8!(2p) || *t == tu8!(3p))),
                "a split reading of 23p survived: {row:?}"
            );
        }

        // The same holds for a row reading the hand whole: in
        // 3467m, {3m} beside 467m toward one mentsu keeps the same
        // tiles as {34m} (67m) and accepts less.
        let (root, t) = tree("3467m");
        let views = t.plan_views(&root, None);
        let per_view = t.plans(&views, &root.goals);
        let plans: Vec<(&View, &Plan)> = views
            .iter()
            .zip(&per_view)
            .flat_map(|(v, plans)| plans.iter().map(move |p| (*v, p)))
            .collect();
        let pairers: Vec<&Plan> = plans
            .iter()
            .filter(|(v, p)| {
                v.nodes
                    .iter()
                    .zip(&p.shares)
                    .any(|(n, &s)| s == (0, 1) && is_taatsu(n))
            })
            .map(|(_, p)| *p)
            .collect();
        assert!(!pairers.is_empty());
        for (v, p) in &plans {
            let lone_pair = v
                .nodes
                .iter()
                .zip(&p.shares)
                .any(|(n, &s)| s == (0, 1) && matches!(n, Node::Block(Block::Isolated(_))));
            if lone_pair {
                assert!(
                    !pairers
                        .iter()
                        .any(|w| p.acceptance.iter().all(|a| w.acceptance.contains(a))),
                    "{p:?} is subsumed"
                );
            }
        }
    }

    /// The classes of the root's first view, folded by `role`.
    fn fold(hand_str: &str, role: &dyn Fn(u8) -> u32) -> (TileGroup, Vec<Vec<u8>>) {
        let (root, t) = tree(hand_str);
        let folded = fold_interchangeable(&root, t.draws, role);
        let classes = folded.views[0]
            .nodes
            .iter()
            .filter_map(|n| match n {
                Node::Class(tiles) => Some(tiles.clone()),
                _ => None,
            })
            .collect();
        (folded, classes)
    }

    #[test]
    fn interchangeable_lone_tiles_are_one_cell() {
        // Seven honours beside 13m, 24p and 579s: which one pairs
        // is no decision at all, so they are one cell and the 56
        // permutation rows are 3.
        let (folded, classes) = fold("13m24p579s1234567z", &plain_role);
        assert_eq!(classes, vec![tu8![E, S, W, N, P, F, C].to_vec()]);
        let (_, t) = tree("13m24p579s1234567z");
        let views = t.plan_views(&folded, None);
        let per_view = t.plans(&views, &folded.goals);
        let rows: Vec<&Plan> = per_view
            .iter()
            .flatten()
            .filter(|p| p.goal != (0, 0))
            .collect();
        assert_eq!(rows.len(), 3);
        // The cell is a real cell over every member: as the pair
        // it accepts any of them.
        let nodes = &views[0].nodes;
        let at = nodes
            .iter()
            .position(|n| matches!(n, Node::Class(_)))
            .unwrap();
        let pairing = rows.iter().find(|p| p.shares[at] == (0, 1)).unwrap();
        for honour in tu8![E, S, W, N, P, F, C] {
            assert!(pairing.acceptance.contains(&honour));
        }

        // A terminal can make a run and an honour cannot, so
        // they are two classes, not one.
        let (_, classes) = fold("1m19p19s1234567z", &plain_role);
        assert_eq!(
            classes,
            vec![
                tu8![1m, 1p, 9p, 1s, 9s].to_vec(),
                tu8![E, S, W, N, P, F, C].to_vec()
            ]
        );

        // Tiles another cell reaches stay apart: 3m beside 45m
        // shares its draws with that taatsu.
        let (_, classes) = fold("3m45m1p5p9s123z", &plain_role);
        assert!(
            classes.iter().all(|c| !c.contains(&tu8!(3m))),
            "{classes:?}"
        );
    }

    #[test]
    fn honours_worth_different_han_are_not_interchangeable() {
        let ctx = Context {
            closed: true,
            seat: Some(tu8!(E)),
            round: Some(tu8!(E)),
        };
        let role = value_role(ctx, &[]);
        let (_, classes) = fold("13m24p579s1234567z", &role);
        // East is a double wind, worth two han as a triplet; the
        // dragons are worth one and the guest winds none.
        assert_eq!(
            classes,
            vec![tu8![S, W, N].to_vec(), tu8![P, F, C].to_vec()]
        );
        // A dora is worth more than its neighbours.
        let role = value_role(ctx, &[tu8!(P)]);
        let (_, classes) = fold("13m24p579s1234567z", &role);
        assert_eq!(classes, vec![tu8![S, W, N].to_vec(), tu8![P, C].to_vec()]);
        // Priced, a number tile's suit and number matter, so no
        // two are interchangeable.
        let (_, classes) = fold("1m19p19s1234567z", &role);
        assert!(classes.iter().all(|c| c.iter().all(|&t| t >= 27)));
    }

    #[test]
    fn a_hand_owing_a_discard_does_not_keep_both_tiles_of_a_taatsu() {
        // 11 tiles must throw before drawing, and 2p or 3p is the
        // only tile to throw: each reading cuts one and waits on
        // the other, and nothing reads 23p whole as the pair.
        for hand_str in ["123m456m789m23p", "46m"] {
            let (root, t) = tree(hand_str);
            assert!(t.draws.discard_first);
            let rows = rows(&root, None, t);
            let pairs = rows
                .iter()
                .filter(|row| {
                    row.iter()
                        .any(|(n, share)| *share == (0, 1) && matches!(n, Node::Block(_)))
                })
                .count();
            assert_eq!(pairs, 2, "{hand_str}: {rows:?}");
            for row in &rows {
                assert!(
                    !row.iter()
                        .any(|(n, share)| *share == (0, 1) && is_taatsu(n)),
                    "{hand_str}: {row:?}"
                );
            }
        }

        // A 14-tile hand that throws another tile keeps both.
        let (root, t) = tree("334455m2367p789s1z");
        assert!(rows(&root, None, t).iter().any(|row| {
            row.iter()
                .any(|(n, share)| *share == (0, 1) && is_taatsu(n))
                && row.iter().any(|(_, share)| *share == (0, 0))
        }));
    }

    #[test]
    fn a_group_cell_is_a_block_token_or_it_unfolds() {
        let group = |root: &TileGroup, tiles: &[u8]| -> TileGroup {
            let mut search = vec![root.clone()];
            while let Some(tg) = search.pop() {
                if tg.tiles == tiles {
                    return tg;
                }
                for v in &tg.views {
                    for n in &v.nodes {
                        if let Node::Group(sub) = n {
                            search.push((**sub).clone());
                        }
                    }
                }
            }
            panic!("no group of {tiles:?}");
        };
        // 779s one tile from a mentsu hides which tile goes.
        let (root, t) = tree("2355779s123m456p1z");
        let g = group(&root, &tu8![7s, 7s, 9s]);
        assert!(committed_needs_expansion(&g, (1, 0), t));
        assert!(!committed_needs_expansion(&g, (0, 0), t));
        // 23p toward a mentsu is just the taatsu.
        let (root, t) = tree("334455m2367p789s");
        let g = group(&root, &tu8![2p, 3p]);
        assert!(!committed_needs_expansion(&g, (1, 0), t));
        assert!(committed_single_block(&g, (1, 0), t).is_some());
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
                    Node::Block(_) | Node::Class(_) => None,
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
