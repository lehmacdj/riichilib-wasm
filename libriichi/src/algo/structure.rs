use super::yaku::{Context, Yaku};
use crate::algo::shanten;
use ahash::AHashMap;
use serde::Serialize;
use std::cell::RefCell;
use std::cmp::Ordering;
use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;
use tinyvec::TinyVec;

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
pub enum Block {
    Shuntsu(u8),
    Kotsu(u8),
    Pair(u8),
    Ryanmen(u8, u8),
    Kanchan(u8, u8),
    Penchan(u8, u8),
    Isolated(u8),
}

/// How adding one tile transforms a block, expressed as deltas
/// to the (mentsu, pair, taatsu, isolated) tallies of a
/// partition.
#[derive(Debug, Clone, Copy)]
pub struct BlockUpgrade {
    pub tile: u8,
    pub dm: i8,
    pub dp: i8,
    pub dt: i8,
    pub di: i8,
}

impl Block {
    /// The block sorted tiles form, if they form one: a triplet
    /// or run, a pair, a two-tile wait, or a lone tile.
    pub fn from_tiles(tiles: &[u8]) -> Option<Self> {
        // `a` and the `n` tiles above it are of one suit.
        let run = |a: u8, n: u8| a < 27 && a % 9 + n <= 8;
        match *tiles {
            [a, b, c] if a == b && b == c => Some(Self::Kotsu(a)),
            [a, b, c] if run(a, 2) && b == a + 1 && c == a + 2 => Some(Self::Shuntsu(a)),
            [a, b] if a == b => Some(Self::Pair(a)),
            [a, b] if run(a, 2) && b == a + 2 => Some(Self::Kanchan(a, b)),
            [a, b] if run(a, 1) && b == a + 1 && (a % 9 == 0 || b % 9 == 8) => {
                Some(Self::Penchan(a, b))
            }
            [a, b] if run(a, 1) && b == a + 1 => Some(Self::Ryanmen(a, b)),
            [a] => Some(Self::Isolated(a)),
            _ => None,
        }
    }

    pub fn tiles(&self) -> Vec<u8> {
        match self {
            Self::Shuntsu(t) => vec![*t, t + 1, t + 2],
            Self::Kotsu(t) => vec![*t, *t, *t],
            Self::Pair(t) => vec![*t, *t],
            Self::Ryanmen(a, b) | Self::Kanchan(a, b) | Self::Penchan(a, b) => vec![*a, *b],
            Self::Isolated(t) => vec![*t],
        }
    }

    pub const fn sort_key(&self) -> (u8, u8) {
        match self {
            Self::Shuntsu(t) => (*t, 0),
            Self::Kotsu(t) => (*t, 1),
            Self::Pair(t) => (*t, 2),
            Self::Ryanmen(t, _) => (*t, 3),
            Self::Kanchan(t, _) => (*t, 4),
            Self::Penchan(t, _) => (*t, 5),
            Self::Isolated(t) => (*t, 6),
        }
    }

    pub const fn is_complete(&self) -> bool {
        matches!(self, Self::Shuntsu(_) | Self::Kotsu(_) | Self::Pair(_))
    }

    /// All single-tile upgrades of this block. Tiles are global
    /// tile-type indices (0..34).
    pub fn upgrades(&self) -> Vec<BlockUpgrade> {
        let mut res = Vec::new();
        // A taatsu also pairs up on a copy of either tile, leaving
        // the other tile alone.
        if let Self::Ryanmen(a, b) | Self::Kanchan(a, b) | Self::Penchan(a, b) = *self {
            for tile in [a, b] {
                res.push(BlockUpgrade {
                    tile,
                    dm: 0,
                    dp: 1,
                    dt: -1,
                    di: 1,
                });
            }
        }
        let mut taatsu_to_mentsu = |tile: u8| {
            res.push(BlockUpgrade {
                tile,
                dm: 1,
                dp: 0,
                dt: -1,
                di: 0,
            });
        };
        match *self {
            Self::Shuntsu(_) | Self::Kotsu(_) => {}
            Self::Pair(t) => {
                res.push(BlockUpgrade {
                    tile: t,
                    dm: 1,
                    dp: -1,
                    dt: 0,
                    di: 0,
                });
            }
            Self::Ryanmen(a, b) => {
                if a % 9 > 0 {
                    taatsu_to_mentsu(a - 1);
                }
                if b % 9 < 8 {
                    taatsu_to_mentsu(b + 1);
                }
            }
            Self::Kanchan(a, _) => taatsu_to_mentsu(a + 1),
            Self::Penchan(a, b) => {
                if a % 9 == 0 {
                    taatsu_to_mentsu(b + 1);
                } else {
                    taatsu_to_mentsu(a - 1);
                }
            }
            Self::Isolated(t) => {
                res.push(BlockUpgrade {
                    tile: t,
                    dm: 0,
                    dp: 1,
                    dt: 0,
                    di: -1,
                });
                if t < 27 {
                    let local = t % 9;
                    for d in 1..=2_u8 {
                        if local >= d {
                            res.push(BlockUpgrade {
                                tile: t - d,
                                dm: 0,
                                dp: 0,
                                dt: 1,
                                di: -1,
                            });
                        }
                        if local + d <= 8 {
                            res.push(BlockUpgrade {
                                tile: t + d,
                                dm: 0,
                                dp: 0,
                                dt: 1,
                                di: -1,
                            });
                        }
                    }
                }
            }
        }
        res
    }

    /// Tiles (global indices) that extend this block on its own.
    pub fn ukeire(&self) -> BTreeSet<u8> {
        self.upgrades().iter().map(|u| u.tile).collect()
    }
}

impl Ord for Block {
    fn cmp(&self, other: &Self) -> Ordering {
        self.sort_key().cmp(&other.sort_key())
    }
}
impl PartialOrd for Block {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Acceptance metrics for a set of tiles relative to a set of
/// candidate goals.
///
/// `distance` is the minimum number of tiles that must be drawn
/// to reach the best goal (0 = already complete). `acceptance`
/// lists tile types whose draw reduces the distance for at
/// least one goal; `improvements` lists tile types that do not
/// reduce the distance but strictly increase the weighted
/// acceptance. `*_count` weights each tile type by the number
/// of live copies (4 minus copies already held).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
pub struct ShapeStats {
    pub distance: u8,
    pub acceptance: Vec<u8>,
    pub acceptance_count: u8,
    pub improvements: Vec<u8>,
    pub improvement_count: u8,
}

/// One shanten-optimal interpretation of a `TileGroup`'s tiles.
/// `acceptance` is restricted to draws that advance *this*
/// interpretation (upgrading one of its blocks); comparing it
/// against the parent group's acceptance shows what the
/// combined/ambiguous shape gains over committing to a single
/// interpretation. `goals` is the subset of the group's goal
/// shares this view can serve at the group's optimal distance;
/// a view whose only entry is (0, 0) exists solely because
/// discarding the tiles makes any arrangement equally good.
/// `upgrade_goals` are shares the view serves one tile beyond
/// the optimum — through its own blocks costing one extra, or by
/// serving one of the group's upgrade shares exactly (never
/// both: total slack along any path is capped at 1).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
pub struct View {
    pub nodes: Vec<Node>,
    pub goals: Vec<(u8, u8)>,
    pub upgrade_goals: Vec<(u8, u8)>,
    pub acceptance: Vec<u8>,
    pub acceptance_count: u8,
}

/// A set of tiles together with every shanten-optimal way to
/// interpret them. `goals` holds the valid (mentsu, pair) shares
/// this group may contribute to its parent; several shares can
/// be valid at once (e.g. a group that can supply the hand's
/// pair or leave it to another group). `upgrade_goals` holds
/// shares reachable only by spending one tile of slack — the
/// group taking on more of the goal than any optimal split
/// allows, at parent distance + 1. They are what improvement
/// draws promote into real goals.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
pub struct TileGroup {
    pub tiles: Vec<u8>,
    pub goals: Vec<(u8, u8)>,
    pub upgrade_goals: Vec<(u8, u8)>,
    pub stats: ShapeStats,
    pub views: Vec<View>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
pub enum Node {
    Group(Box<TileGroup>),
    Block(Block),
    /// Lone tiles no reading can tell apart, read as one cell:
    /// whichever of them takes a share, every number shown is
    /// the same (see
    /// [`fold_interchangeable`](super::plan_view::fold_interchangeable)).
    /// Its members, sorted, are its tiles. A class never unfolds:
    /// its readings are symmetric by construction.
    Class(Vec<u8>),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Partition {
    pub blocks: Vec<Block>,
    pub m: u8,
    pub p: u8,
    pub t: u8,
    pub i: u8,
}

/// Minimum number of tiles that must be drawn to turn a
/// partition tallied as (m mentsu, p pairs, t taatsu, i
/// isolated) into `mg` mentsu plus `pg` pairs. Leftover pairs
/// serve as taatsu (1 tile from a kotsu), and a taatsu no mentsu
/// needs can be the pair (1 tile: a copy of either of its
/// tiles); unused blocks cost nothing.
pub fn block_tally_cost(m: u8, p: u8, t: u8, i: u8, mg: u8, pg: u8) -> u8 {
    let mut m_needed = (mg as i32 - m as i32).max(0);
    let mut cost = 0;

    let mut pair_needed = pg > 0;
    let mut p_left = p as i32;
    if pair_needed && p_left > 0 {
        pair_needed = false;
        p_left -= 1;
    }

    let t_used = (t as i32 + p_left).min(m_needed);
    m_needed -= t_used;
    cost += t_used;
    // A taatsu left over once the mentsu are seeded can be the
    // pair (a spare pair would already be it). Taking one a
    // mentsu needs never pays: that mentsu then costs at least
    // one tile more than the pair saves.
    if pair_needed && t as i32 + p_left > t_used {
        pair_needed = false;
        cost += 1;
    }

    let mut i_left = i as i32;
    if pair_needed && i_left > 0 {
        pair_needed = false;
        i_left -= 1;
        cost += 1;
    }
    let i_used = i_left.min(m_needed);
    m_needed -= i_used;
    cost += 2 * i_used;

    cost += 3 * m_needed;
    if pair_needed {
        cost += 2;
    }
    cost as u8
}

impl Partition {
    pub fn cost_for_goal(&self, mg: u8, pg: u8) -> u8 {
        block_tally_cost(self.m, self.p, self.t, self.i, mg, pg)
    }
}

/// Number of tiles that must be drawn for `counts` to reach
/// `mg` mentsu plus `pg` pairs (0 = goal already met). This is
/// the goal-relative shanten plus one.
pub fn shape_distance(counts: &[u8; 34], mg: u8, pg: u8) -> u8 {
    (shanten::calc_best_for_goal(counts, mg, pg) + 1).max(0) as u8
}

/// Acceptance metrics for `counts` against candidate `goals`,
/// weighting tile types by `live` remaining copies.
pub fn shape_stats_with_live(counts: &[u8; 34], goals: &[(u8, u8)], live: &[u8; 34]) -> ShapeStats {
    let mut counts = *counts;
    let dists: Vec<u8> = goals
        .iter()
        .map(|&(mg, pg)| shape_distance(&counts, mg, pg))
        .collect();
    let distance = dists.iter().copied().min().unwrap_or(0);

    // A tile with no copies left cannot be drawn, so it is not
    // acceptance however much it would help. This matters
    // beyond the obvious case of holding all four: a goal that
    // restricts which tiles it can use marks the rest dead by
    // zeroing their live count.
    let acceptance: Vec<u8> = acceptance_tiles(&mut counts, goals, &dists)
        .into_iter()
        .filter(|&tile| live[tile as usize] > 0)
        .collect();
    let acceptance_count = weigh(&acceptance, live);

    let mut improvements = Vec::new();
    if dists.iter().any(|&d| d > 0) {
        for tile in 0..34_u8 {
            if counts[tile as usize] >= 4
                || live[tile as usize] == 0
                || acceptance.contains(&tile)
                || !connects(&counts, tile)
            {
                continue;
            }
            counts[tile as usize] += 1;
            let new_acc = acceptance_tiles(&mut counts, goals, &dists);
            counts[tile as usize] -= 1;
            let mut new_live = *live;
            new_live[tile as usize] -= 1;
            if weigh(&new_acc, &new_live) > acceptance_count {
                improvements.push(tile);
            }
        }
    }
    let improvement_count = weigh(&improvements, live);

    ShapeStats {
        distance,
        acceptance,
        acceptance_count,
        improvements,
        improvement_count,
    }
}

/// Acceptance metrics for a standalone shape (live copies
/// derived from `counts` itself).
pub fn shape_stats(counts: &[u8; 34], goals: &[(u8, u8)]) -> ShapeStats {
    let live = live_counts(counts);
    shape_stats_with_live(counts, goals, &live)
}

fn live_counts(counts: &[u8; 34]) -> [u8; 34] {
    let mut live = [0_u8; 34];
    for (l, &c) in live.iter_mut().zip(counts.iter()) {
        *l = 4_u8.saturating_sub(c);
    }
    live
}

/// Whether drawing `tile` can interact with the existing shape
/// (same tile, or within taatsu reach in the same suit). Tiles
/// that only add a fresh floating shape of their own are not
/// improvements of *this* shape.
fn connects(counts: &[u8; 34], tile: u8) -> bool {
    if counts[tile as usize] > 0 {
        return true;
    }
    if tile >= 27 {
        return false;
    }
    let local = tile % 9;
    for d in 1..=2_u8 {
        if local >= d && counts[(tile - d) as usize] > 0 {
            return true;
        }
        if local + d <= 8 && counts[(tile + d) as usize] > 0 {
            return true;
        }
    }
    false
}

fn weigh(tiles: &[u8], live: &[u8; 34]) -> u8 {
    tiles.iter().map(|&t| live[t as usize]).sum()
}

/// Tile types whose draw reduces the distance of at least one
/// goal, given precomputed per-goal distances `dists`.
fn acceptance_tiles(counts: &mut [u8; 34], goals: &[(u8, u8)], dists: &[u8]) -> Vec<u8> {
    let mut res = Vec::new();
    for tile in 0..34_usize {
        if counts[tile] >= 4 {
            continue;
        }
        counts[tile] += 1;
        let useful = goals
            .iter()
            .zip(dists.iter())
            .any(|(&(mg, pg), &d)| d > 0 && shape_distance(counts, mg, pg) < d);
        counts[tile] -= 1;
        if useful {
            res.push(tile as u8);
        }
    }
    res
}

/// Goal shares split into exact shares and upgrade shares (see
/// [`component_goal_shares`]).
pub type GoalShares = (Vec<(u8, u8)>, Vec<(u8, u8)>);

/// Valid (mentsu, pair) goal shares a component may contribute:
/// allocations (a, b) such that the component pursuing (a, b)
/// and the rest of the parent pursuing the remainder together
/// achieve the parent's optimal distance for some parent goal.
pub fn component_goals(
    parent_counts: &[u8; 34],
    parent_goals: &[(u8, u8)],
    comp_counts: &[u8; 34],
) -> Vec<(u8, u8)> {
    component_goal_shares(parent_counts, parent_goals, &[], comp_counts).0
}

/// Component goal shares split into exact shares and upgrade
/// shares. A share's slack is the cheapest way to reach it:
/// `split excess + parent share's own slack`, minimized over the
/// parent's goals — so a share splitting a parent upgrade goal
/// exactly inherits slack 1, and slack never compounds along a
/// path (total is capped at 1; anything deeper is discarded).
/// The cut share (0, 0) is never reported as an upgrade: paying
/// a tile for the right to contribute nothing is meaningless.
pub fn component_goal_shares(
    parent_counts: &[u8; 34],
    parent_goals: &[(u8, u8)],
    parent_upgrades: &[(u8, u8)],
    comp_counts: &[u8; 34],
) -> GoalShares {
    let mut rest = *parent_counts;
    for (r, &c) in rest.iter_mut().zip(comp_counts.iter()) {
        *r -= c;
    }

    let parents: Vec<((u8, u8), u8)> = parent_goals
        .iter()
        .map(|&g| (g, 0_u8))
        .chain(parent_upgrades.iter().map(|&g| (g, 1_u8)))
        .collect();

    let mut exact = BTreeSet::new();
    let mut upgrades = BTreeSet::new();
    for &((mg, pg), goal_slack) in &parents {
        let parent_dist = shape_distance(parent_counts, mg, pg);
        for a in 0..=mg {
            for b in 0..=pg {
                let d = shape_distance(comp_counts, a, b) + shape_distance(&rest, mg - a, pg - b);
                // Each side's distance sees only its own copies of
                // a tile, so a split can come in under the parent
                // by counting on a copy the other side holds: in
                // 1111p cut 111p | 1p, the 1p pairs with a fifth.
                // No plan reads such a split (they must sum to the
                // parent's distance or more), so it is no share.
                let Some(excess) = d.checked_sub(parent_dist) else {
                    continue;
                };
                let slack = goal_slack + excess;
                if slack == 0 {
                    exact.insert((a, b));
                } else if slack == 1 && (a, b) != (0, 0) {
                    upgrades.insert((a, b));
                }
            }
        }
    }
    let exact: Vec<(u8, u8)> = exact.into_iter().collect();
    let upgrades = upgrades
        .into_iter()
        .filter(|s| !exact.contains(s))
        .collect();
    (exact, upgrades)
}

/// A jointly feasible split of one goal across the sibling
/// nodes of a view: `shares[i]` is the (mentsu, pair) share
/// node `i` contributes and `dists[i]` its distance for that
/// share; the distances sum to the combined shape's distance
/// for `goal`, plus `slack` extra tiles (0 for an exact plan; a
/// slack plan is an upside route that a promotion draw turns
/// co-optimal). Enumerating these makes the entanglement between
/// siblings explicit: a share listed on one node is only
/// reachable alongside compatible shares on the others.
/// `acceptance` is the plan's committed acceptance: draws that
/// advance some sibling toward the share this plan assigns it
/// (the union of per-sibling acceptances), weighted by live
/// copies in `acceptance_count`. For slack plans, `promotions`
/// holds the payoff: improvement tiles this plan explains —
/// draws advancing it that no exact plan accepts (empty on
/// exact plans).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Plan {
    pub goal: (u8, u8),
    pub shares: Vec<(u8, u8)>,
    pub dists: Vec<u8>,
    pub slack: u8,
    pub acceptance: Vec<u8>,
    pub acceptance_count: u8,
    pub promotions: Vec<u8>,
    pub promotion_count: u8,
}

#[derive(Debug, Clone)]
struct PlanCandidate {
    share: (u8, u8),
    dist: u8,
    acceptance: Vec<u8>,
}

/// All plans for `nodes` (the children of one view) against
/// `goals`, with live-copy weights derived from the nodes' own
/// tiles. When the nodes are part of a larger hand, prefer
/// `enumerate_plans_with_live` with the hand's live counts.
pub fn enumerate_plans(nodes: &[Node], goals: &[(u8, u8)]) -> Vec<Plan> {
    let mut total = [0_u8; 34];
    for node in nodes {
        for t in node_tiles(node) {
            total[t as usize] += 1;
        }
    }
    enumerate_plans_with_live(nodes, goals, &live_counts(&total))
}

fn node_tiles(node: &Node) -> Vec<u8> {
    match node {
        Node::Group(tg) => tg.tiles.clone(),
        Node::Block(b) => b.tiles(),
        Node::Class(tiles) => tiles.clone(),
    }
}

impl Node {
    /// The tiles under this node, as copies of each tile type.
    pub fn counts(&self) -> [u8; 34] {
        counts_of(&node_tiles(self))
    }
}

/// All plans for `nodes` (the children of one view) against
/// `goals`. Candidate shares span the full (mentsu, pair) range
/// for every node; a tuple is kept when its shares sum to the
/// goal and its per-node distances sum to the combined shape's
/// distance for that goal. A goal none of whose splits reach
/// the optimal distance through these node boundaries yields no
/// plans, which tells the caller this view cannot serve that
/// goal. Within a goal, plans are ordered by [`plan_cmp`].
pub fn enumerate_plans_with_live(nodes: &[Node], goals: &[(u8, u8)], live: &[u8; 34]) -> Vec<Plan> {
    enumerate_plans_multi(
        &[nodes],
        goals,
        &Draws::of_wall(live, DEFAULT_PLAN_HORIZON),
        0,
    )
    .pop()
    .unwrap_or_default()
}

/// Candidate shares for every node, restricted to those a plan
/// within `max_budget` could possibly use, and, given a cache to
/// check with, to those the node can seed (see [`seeds`]).
fn plan_candidates(
    nodes: &[Node],
    child_counts: &[[u8; 34]],
    max_budget: u8,
    live: &[u8; 34],
    mut seeded: Option<&mut SeedCache>,
) -> Vec<Vec<PlanCandidate>> {
    nodes
        .iter()
        .zip(child_counts)
        .map(|(node, counts)| {
            (0..=4_u8)
                .flat_map(|m| [(m, 0_u8), (m, 1_u8)])
                .filter_map(|(m, p)| {
                    if shape_distance(counts, m, p) > max_budget
                        || seeded
                            .as_deref_mut()
                            .is_some_and(|cache| !seeds(node, (m, p), cache))
                    {
                        return None;
                    }
                    let stats = shape_stats_with_live(counts, &[(m, p)], live);
                    Some(PlanCandidate {
                        share: (m, p),
                        dist: stats.distance,
                        acceptance: stats.acceptance,
                    })
                })
                .collect()
        })
        .collect()
}

/// Memo of [`seeds`] for groups, keyed by the group's address
/// (valid for one enumeration, which borrows the tree) and the
/// share.
type SeedCache = HashMap<(usize, (u8, u8)), bool>;

/// Whether `node` can take `share` holding a tile for every
/// block the share asks for. A share block with no tile behind
/// it accepts every tile there is, which no cell can show, and
/// whenever such a share is optimal a seeded reading ties with
/// it (a complete mentsu broken into a taatsu and a pair seed
/// costs the same two tiles as a pair from nothing), so nothing
/// is lost by refusing it. A block is indivisible: it seeds at
/// most one block of a share. A group seeds a share when one of
/// its views has a plan for it, at the group's own distance for
/// it, whose cells all seed theirs.
fn seeds(node: &Node, share: (u8, u8), cache: &mut SeedCache) -> bool {
    let tg = match node {
        Node::Block(_) => return share.0 + share.1 <= 1,
        // Each member is a lone tile, which seeds one block.
        Node::Class(tiles) => return usize::from(share.0 + share.1) <= tiles.len(),
        Node::Group(tg) => tg,
    };
    let key = (std::ptr::from_ref::<TileGroup>(tg) as usize, share);
    if let Some(&hit) = cache.get(&key) {
        return hit;
    }
    let target = shape_distance(&counts_of(&tg.tiles), share.0, share.1);
    let res = tg
        .views
        .iter()
        .any(|v| seeded_split(&v.nodes, share, target, cache));
    cache.insert(key, res);
    res
}

/// Whether `nodes` can split `share` between them at a total
/// distance of exactly `budget`, each node seeding its part.
fn seeded_split(nodes: &[Node], share: (u8, u8), budget: u8, cache: &mut SeedCache) -> bool {
    let Some((node, rest)) = nodes.split_first() else {
        return share == (0, 0) && budget == 0;
    };
    let counts = node.counts();
    (0..=share.0).any(|m| {
        (0..=share.1).any(|p| {
            let dist = shape_distance(&counts, m, p);
            dist <= budget
                && seeds(node, (m, p), cache)
                && seeded_split(rest, (share.0 - m, share.1 - p), budget - dist, cache)
        })
    })
}

/// Plans for each of several views of the same tiles (`lists`
/// must partition one multiset), enumerated jointly so slack
/// plans can be judged against every exact plan at once. With
/// `slack` = 0 this is per-view exact enumeration. With slack
/// budget, plans up to `slack` tiles over each goal's optimal
/// distance are also collected, then filtered: a slack plan's
/// `promotions` are the draws that advance it, are accepted by
/// no exact plan of any view, and are improvement tiles of the
/// combined shape — and plans are kept greedily (widest
/// promotion weight first) only while they explain promotion
/// tiles no kept plan already covers, so each surviving slack
/// plan earns at least one new tile. Within a view exact plans
/// come first, then its surviving slack plans (widest
/// promotions first); within each tier [`plan_cmp`] orders,
/// scoring plans over the draws the player has left, which is
/// what decides whether a slow shape has time to pay off (see
/// [`PlanScorer`]).
pub fn enumerate_plans_multi(
    lists: &[&[Node]],
    goals: &[(u8, u8)],
    draws: &Draws,
    slack: u8,
) -> Vec<Vec<Plan>> {
    let live = &draws.live;
    let Some(first) = lists.first() else {
        return Vec::new();
    };
    let mut total = [0_u8; 34];
    for node in *first {
        for t in node_tiles(node) {
            total[t as usize] += 1;
        }
    }

    let targets: Vec<u8> = goals
        .iter()
        .map(|&(mg, pg)| shape_distance(&total, mg, pg))
        .collect();
    let max_budget = targets.iter().copied().max().unwrap_or(0) + slack;
    let tile_count: u16 = total.iter().map(|&c| u16::from(c)).sum();

    let mut scorer = PlanScorer::new(draws);
    let mut seeded = SeedCache::new();
    let mut per_list: Vec<Vec<Plan>> = Vec::with_capacity(lists.len());
    for nodes in lists {
        let child_counts: Vec<[u8; 34]> = nodes.iter().map(|n| counts_of(&node_tiles(n))).collect();
        let candidates = plan_candidates(nodes, &child_counts, max_budget, live, Some(&mut seeded));
        // A shape with fewer tiles than its goal has blocks cannot
        // seed them all, and must be let build some from nothing.
        let mut unseeded = None;
        let mut plans = Vec::new();
        for (&goal, &target) in goals.iter().zip(&targets) {
            let candidates = if u16::from(goal.0 + goal.1) <= tile_count {
                &candidates
            } else {
                unseeded.get_or_insert_with(|| {
                    plan_candidates(nodes, &child_counts, max_budget, live, None)
                })
            };
            // Slack applied to the cut goal would mean paying a
            // tile to contribute nothing.
            let goal_slack = if goal == (0, 0) { 0 } else { slack };
            let start = plans.len();
            plan_dfs(
                candidates,
                0,
                goal,
                target + goal_slack,
                goal_slack,
                target,
                &mut Vec::new(),
                &mut Vec::new(),
                goal,
                live,
                &mut plans,
            );
            let mut scored: Vec<(f64, Plan)> = plans
                .split_off(start)
                .into_iter()
                .map(|p| (scorer.completion(nodes, &p), p))
                .collect();
            scored.sort_by(plan_cmp);
            plans.extend(scored.into_iter().map(|(_, p)| p));
        }
        per_list.push(plans);
    }
    if slack == 0 {
        return per_list;
    }

    // Cross-view slack filtering, one goal at a time.
    for &goal in goals {
        let mut has_exact = false;
        let mut exact_union = BTreeSet::new();
        for plans in &per_list {
            for p in plans.iter().filter(|p| p.goal == goal && p.slack == 0) {
                has_exact = true;
                exact_union.extend(p.acceptance.iter().copied());
            }
        }
        // Slack plans exist to explain improvement draws that
        // exact plans miss. Without an exact plan through these
        // boundaries there is no baseline to improve on, so no
        // slack plan survives either (the caller falls back to
        // structural rendering).
        let improvements: BTreeSet<u8> = if has_exact {
            shape_stats_with_live(&total, &[goal], live)
                .improvements
                .into_iter()
                .collect()
        } else {
            BTreeSet::new()
        };

        // Annotate promotions, then keep greedily by coverage.
        let mut entries: Vec<(usize, usize, Vec<u8>, u8)> = Vec::new();
        for (li, plans) in per_list.iter().enumerate() {
            for (pi, p) in plans.iter().enumerate() {
                if p.goal != goal || p.slack == 0 {
                    continue;
                }
                let promo: Vec<u8> = p
                    .acceptance
                    .iter()
                    .copied()
                    .filter(|t| !exact_union.contains(t) && improvements.contains(t))
                    .collect();
                let weight = weigh(&promo, live);
                if weight > 0 {
                    entries.push((li, pi, promo, weight));
                }
            }
        }
        let mut score_of = |li: usize, pi: usize| scorer.completion(lists[li], &per_list[li][pi]);
        entries.sort_by(|a, b| {
            b.3.cmp(&a.3)
                .then_with(|| {
                    scores_cmp(score_of(a.0, a.1), score_of(b.0, b.1))
                        .then_with(|| per_list[a.0][a.1].shares.cmp(&per_list[b.0][b.1].shares))
                })
                .then_with(|| (a.0, a.1).cmp(&(b.0, b.1)))
        });
        let mut covered = exact_union;
        let mut kept: Vec<(usize, usize, Vec<u8>, u8)> = Vec::new();
        for (li, pi, promo, weight) in entries {
            if promo.iter().any(|t| !covered.contains(t)) {
                covered.extend(promo.iter().copied());
                kept.push((li, pi, promo, weight));
            }
        }
        // Rewrite each list: drop unkept slack plans for this
        // goal, annotate the kept ones.
        let mut keep_map: HashMap<(usize, usize), (Vec<u8>, u8)> = HashMap::new();
        for (li, pi, promo, weight) in kept {
            keep_map.insert((li, pi), (promo, weight));
        }
        for (li, plans) in per_list.iter_mut().enumerate() {
            let mut pi = 0;
            plans.retain_mut(|p| {
                let idx = pi;
                pi += 1;
                if p.goal != goal || p.slack == 0 {
                    return true;
                }
                match keep_map.remove(&(li, idx)) {
                    Some((promo, weight)) => {
                        p.promotions = promo;
                        p.promotion_count = weight;
                        true
                    }
                    None => false,
                }
            });
        }
    }
    per_list
}

/// Draws of lookahead used when scoring a plan if no horizon is
/// given: turn 6 of 18, far enough out that a two-step shape
/// has time to pay off, close enough that plans have not all
/// converged to 1.
pub const DEFAULT_PLAN_HORIZON: u8 = 12;

/// How far a shape may be from its goal before the analyzer
/// declines to score it — a cell from its share, or a whole
/// hand from a yaku.
///
/// The recursion's state space is every multiset of tiles the
/// shape might pick up on the way, so it grows sharply with the
/// distance left: four draws out is cheap, eight is not.
///
/// Past the limit the answer is 0 rather than an estimate. That
/// is a strict lower bound, and the choice is deliberate: a
/// cheap estimate has to assume the cell stays as wide as it is
/// now, which is wildly optimistic for a cell that far out — it
/// ranked a goal six draws away above one two draws away. An
/// honest zero costs only that such plans sort last, which is
/// where they belong, and it cannot invert an ordering.
pub const MAX_EXACT_DISTANCE: u8 = 4;

/// How far the open cells of one hand may together be from
/// complete for the hand to be held to its size (see
/// [`PlanScorer`]) when they hold tiles they can spare.
///
/// That question is one recursion over every open cell at once,
/// whose states multiply across the cells: measured on dealt
/// hands at turn 1, a hand six tiles out costs at most a quarter
/// of a second, seven up to a second and eight up to fourteen.
/// Further out — 6-shanten or worse, about one dealt hand in
/// twenty-five — the cells are split as if the hand had room for
/// every tile they keep. This bounds a different state space than
/// [`MAX_EXACT_DISTANCE`], one cell's graph, which grows faster
/// with distance and is why goal odds stop sooner.
pub const HELD_LIMIT: u8 = 6;

/// The goal a completion DP measures progress against.
///
/// The ordinary goal is "any four mentsu and a pair", whose
/// distance is [`shape_distance`] and whose acceptance is every
/// tile that shortens it. A yaku constraining which *blocks* may
/// be built answers both questions differently while the
/// recursion around them is unchanged, so the DP takes them as
/// an interface rather than hardcoding the plain answers.
pub trait GoalShape {
    /// Draws still needed for `counts` to reach `share`.
    fn distance(&mut self, counts: &[u8; 34], share: (u8, u8)) -> u8;

    /// Tile types whose draw would reduce that distance, given
    /// that it is currently `dist`.
    fn acceptance(&mut self, counts: &mut [u8; 34], share: (u8, u8), dist: u8) -> Vec<u8>;

    /// The furthest distance the recursion scores this shape at;
    /// see [`MAX_EXACT_DISTANCE`], which is the limit for every
    /// shape whose states multiply with the distance.
    fn exact_limit(&self) -> u8 {
        MAX_EXACT_DISTANCE
    }

    /// Whether this shape's acceptance already holds the hand to
    /// its size, so that none of its states holds a tile it would
    /// have to give up for room. The ordinary shapes do not: a
    /// cell keeps every tile that shortens it, and the scorer makes
    /// it give up a spare when the hand is full.
    ///
    /// Any shape's distance must be monotone for the scorer to be
    /// sound: adding a tile never lengthens it and shortens it by at
    /// most one. Then no state both drew and gave up copies of one
    /// tile type, which is what lets a state stand for its draws.
    fn holds_room(&self) -> bool {
        false
    }
}

/// The unconstrained goal: any blocks at all.
#[derive(Debug, Clone, Copy)]
pub struct PlainShape;

impl GoalShape for PlainShape {
    fn distance(&mut self, counts: &[u8; 34], share: (u8, u8)) -> u8 {
        shape_distance(counts, share.0, share.1)
    }

    fn acceptance(&mut self, counts: &mut [u8; 34], share: (u8, u8), dist: u8) -> Vec<u8> {
        acceptance_tiles(counts, &[share], &[dist])
    }
}

/// [`PlainShape`], drawing no more of each tile than `cap`: the
/// rest of a yaku goal's hand, whose held blocks have first claim
/// on the copies they still want.
#[derive(Debug, Clone, Copy)]
pub struct PlainWithin {
    /// The tiles the cell holds before it draws.
    pub held: [u8; 34],
    /// Copies of each tile it may draw.
    pub cap: [u8; 34],
}

impl GoalShape for PlainWithin {
    fn distance(&mut self, counts: &[u8; 34], share: (u8, u8)) -> u8 {
        shape_distance(counts, share.0, share.1)
    }

    fn acceptance(&mut self, counts: &mut [u8; 34], share: (u8, u8), dist: u8) -> Vec<u8> {
        let mut tiles = acceptance_tiles(counts, &[share], &[dist]);
        // A state that gave up copies of a tile holds fewer than
        // the cell began with, and drew none of them.
        tiles.retain(|&t| {
            let t = t as usize;
            counts[t].saturating_sub(self.held[t]) < self.cap[t]
        });
        tiles
    }
}

/// What measures a cell's distance, as the odds caches know it:
/// cells with the same tiles, share and shape id have the same
/// odds against the same wall.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ShapeId {
    /// [`PlainShape`]: any blocks at all.
    Plain,
    /// Exactly the block of these tiles, as
    /// [`ConstrainedShape::of_block`] asks for it.
    ///
    /// [`ConstrainedShape::of_block`]: super::yaku::ConstrainedShape::of_block
    Block([u8; 34]),
    /// The blocks every one of a set of yaku allows in a
    /// context, with the blocks this cell must supply, as
    /// [`ConstrainedShape::intersect`] builds it.
    ///
    /// [`ConstrainedShape::intersect`]: super::yaku::ConstrainedShape::intersect
    Yaku(Vec<Yaku>, Vec<[u8; 34]>, Context),
    /// [`PlainWithin`] with this cap.
    Within([u8; 34]),
}

/// One cell of a joint question: the tiles it holds, the share
/// it is to reach, and the shape that measures how far it is.
pub struct ShapedCell<'a> {
    pub id: ShapeId,
    pub shape: &'a mut dyn GoalShape,
    pub counts: [u8; 34],
    pub share: (u8, u8),
}

/// Every state a cell reaches by keeping the tiles that advance
/// it, and by giving up tiles it can spare, as a graph, so that a
/// shape is asked about each state once however often the draws
/// pass through it.
///
/// A spare is a tile a state holds beyond what its share needs
/// once its distance is drawn: `size + distance − tiles of the
/// share` of them. A state with one can give up a tile without
/// moving further from its share. Keeping a tile lowers the
/// distance by one and adds a tile, so a cell's spares never grow;
/// a cell with none has a graph of draws alone.
struct CellGraph {
    /// Each state's distance from the share; state 0 is the cell
    /// as held.
    dist: Vec<u8>,
    /// The draws that advance each state, and the states they
    /// lead to.
    next: Vec<Vec<(u8, u32)>>,
    /// Every tile type some state accepts: the cell's pool.
    pool: [bool; 34],
    /// Tiles each state holds.
    size: Vec<u8>,
    /// The states each state becomes by giving up one tile it can
    /// spare, built only once a question holds the cell to the
    /// hand's size (see [`Self::with_sheds`]), and never for a cell
    /// with no spare: a state without an entry gives up nothing.
    sheds: Vec<Vec<u32>>,
    /// Tiles the share holds complete.
    whole: u8,
    /// Whether the cell holds a tile it can spare, under a shape
    /// that does not hold the hand's room itself. Keeping a tile
    /// adds one and shortens the cell by one, so the cell as held
    /// decides it for every state.
    spares: bool,
    /// Each state's tiles, and the state of each set of tiles,
    /// while there are states left to explore: kept only by a cell
    /// with spares whose sheds are not yet built.
    states: Vec<[u8; 34]>,
    index: AHashMap<[u8; 34], u32>,
    /// The cell as held, and its share.
    counts: [u8; 34],
    share: (u8, u8),
}

impl CellGraph {
    /// The graph of `counts` toward `share`, never drawing more
    /// copies of a tile than `live` holds. A cell further out
    /// than its shape's [`GoalShape::exact_limit`] is left one
    /// state that nothing advances, so it scores 0.
    fn new(shape: &mut dyn GoalShape, counts: &[u8; 34], share: (u8, u8), live: &[u8; 34]) -> Self {
        let whole = 3 * share.0 + 2 * share.1;
        let dist = shape.distance(counts, share);
        let size: u8 = counts.iter().sum();
        let mut graph = Self {
            dist: vec![dist],
            next: Vec::new(),
            pool: [false; 34],
            size: vec![size],
            sheds: Vec::new(),
            whole,
            spares: !shape.holds_room() && u16::from(size) + u16::from(dist) > u16::from(whole),
            states: vec![*counts],
            index: AHashMap::from_iter([(*counts, 0)]),
            counts: *counts,
            share,
        };
        if dist > shape.exact_limit() {
            graph.next.push(Vec::new());
            graph.spares = false;
        } else {
            graph.explore(shape, live, false);
        }
        if !graph.spares {
            graph.done_exploring();
        }
        graph
    }

    /// The graph with the states its cell reaches by giving up
    /// spares too, which `shape`, the shape it was built with,
    /// measures.
    fn with_sheds(&mut self, shape: &mut dyn GoalShape, live: &[u8; 34]) {
        if self.spares && self.sheds.len() < self.dist.len() {
            self.explore(shape, live, true);
            self.done_exploring();
        }
    }

    /// Lets go of what only exploring needs.
    fn done_exploring(&mut self) {
        self.states = Vec::new();
        self.index = AHashMap::new();
    }

    /// What `state` becomes by giving up each tile it can spare.
    fn sheds_of(&self, state: u32) -> &[u32] {
        self.sheds.get(state as usize).map_or(&[], Vec::as_slice)
    }

    fn intern(&mut self, held: &[u8; 34], dist: u8) -> u32 {
        if let Some(&at) = self.index.get(held) {
            return at;
        }
        self.dist.push(dist);
        self.size.push(held.iter().sum());
        self.states.push(*held);
        let at = self.states.len() as u32 - 1;
        self.index.insert(*held, at);
        at
    }

    /// Finds the draws of every state not yet asked, and with
    /// `sheds` the spares each can give up, until no state is left
    /// unasked.
    fn explore(&mut self, shape: &mut dyn GoalShape, live: &[u8; 34], sheds: bool) {
        let (counts, share, whole) = (self.counts, self.share, self.whole);
        loop {
            if self.next.len() < self.dist.len() {
                let at = self.next.len();
                let dist = self.dist[at];
                let mut held = self.states[at];
                let mut next = Vec::new();
                let accepted = if dist == 0 {
                    Vec::new()
                } else {
                    shape.acceptance(&mut held, share, dist)
                };
                for tile in accepted {
                    let t = tile as usize;
                    // No state draws a tile type it gave a copy of
                    // up: with monotone distance, the copy would not
                    // shorten it.
                    debug_assert!(held[t] >= counts[t], "drew a tile type it gave up");
                    if held[t].saturating_sub(counts[t]) >= live[t] {
                        continue;
                    }
                    held[t] += 1;
                    let to = self.intern(&held, shape.distance(&held, share));
                    held[t] -= 1;
                    self.pool[t] = true;
                    next.push((tile, to));
                }
                self.next.push(next);
            } else if sheds && self.sheds.len() < self.dist.len() {
                let at = self.sheds.len();
                let dist = self.dist[at];
                let mut held = self.states[at];
                let mut gives = Vec::new();
                if u16::from(self.size[at]) + u16::from(dist) > u16::from(whole) {
                    for t in 0..34 {
                        if held[t] == 0 {
                            continue;
                        }
                        held[t] -= 1;
                        if shape.distance(&held, share) == dist {
                            // Nor gives up a tile type it drew a copy
                            // of: that copy shortened it, and losing
                            // one would lengthen it again.
                            debug_assert!(held[t] < counts[t], "gave up a tile type it drew");
                            gives.push(self.intern(&held, dist));
                        }
                        held[t] += 1;
                    }
                }
                self.sheds.push(gives);
            } else {
                break;
            }
        }
        // A run's memo packs each state into 24 bits, one value of
        // which stands for any complete state of a cell.
        assert!(
            self.dist.len() < DONE as usize,
            "{} states",
            self.dist.len()
        );
    }
}

/// The state a run gives a cell once it is complete, when no
/// other cell of the run shares its pool: such a cell's future is
/// the same whichever tiles completed it, a spare it still holds
/// costs nothing to give up, and the copies it kept are of tiles
/// no other cell wants, so forgetting which they were loses
/// nothing. A cell whose pool is shared keeps its state, since
/// the copies it kept are copies another cell cannot draw.
const DONE: u32 = (1 << 24) - 1;

/// One run of the completion recursion over the joint state of
/// some cells, drawing from a pool of `wall` tiles that shrinks
/// by one with each draw, kept or thrown. It answers for every
/// number of draws from `lo` to `hi` at once: a state's memo
/// holds its odds for each number of draws it may have left.
///
/// The memo is keyed by the states and the draws already taken,
/// which fix the wall, rather than by the draws left too: a
/// scalar memo keyed by (states, taken, left) holds the same
/// values but makes a hash lookup of each, several times as many
/// as here, and measured slower.
///
/// The states also fix the live counts, which is what makes them
/// a sound key. A cell's state is its tiles as held plus the
/// copies it drew less the tiles it gave up, and no state both
/// drew and gave up copies of one tile type (see
/// [`GoalShape::holds_room`]), so the copies it drew are the
/// tiles it holds over its first state. A complete cell collapses
/// to [`DONE`] only when no other cell of the run draws on its
/// pool, so the copies it forgets are ones nobody else wants.
///
/// A draw that advances a cell is kept, and one several cells
/// want goes to whichever leaves the better odds over the draws
/// the pool has left; everything else is thrown. A thrown tile
/// is not struck from `live`, since which tile it was is not
/// tracked, so the tiles that would advance the cells can come
/// to outnumber the pool; they are then taken to be all of it.
///
/// The cells hold at most `cap` tiles between draws. A kept tile
/// that leaves them over it without completing them puts out a
/// tile one of them can spare, whichever leaves the best odds.
struct Run<'a> {
    cells: &'a [&'a CellGraph],
    wall: f64,
    lo: u8,
    hi: u8,
    /// Most tiles the cells may hold between draws; `u8::MAX`
    /// when nothing holds them.
    cap: u8,
    /// Whether each cell's pool is its own, so that its complete
    /// states are one.
    alone: Vec<bool>,
    /// Where each joint state's odds start in `odds`, by the
    /// states and the draws already taken.
    memo: AHashMap<u128, usize>,
    /// The odds of each memoized state after `taken` draws, for
    /// each number of draws left in [`Self::left`]`(taken)`, in
    /// order: the odds with `left` draws left are at the state's
    /// start plus `left − first`.
    odds: Vec<f64>,
}

impl Run<'_> {
    /// The draws left a state reached after `taken` draws is
    /// asked about: the first and the last.
    const fn left(&self, taken: u8) -> (u8, u8) {
        (self.lo.saturating_sub(taken), self.hi - taken)
    }

    /// Tiles the cells in states `ids` hold, and the draws they
    /// still owe.
    fn holding(&self, ids: &[u32]) -> (u8, u32) {
        ids.iter()
            .zip(self.cells)
            .fold((0, 0), |(held, owed), (&s, cell)| {
                if s == DONE {
                    (held + cell.whole, owed)
                } else {
                    let at = s as usize;
                    (held + cell.size[at], owed + u32::from(cell.dist[at]))
                }
            })
    }

    /// Folds into `best`, for each number of draws left, the odds
    /// of the cells just moved to `ids`, `taken` draws in, once the
    /// tile that moved them is drawn: where they now hold more than
    /// the cap without being complete, the best of giving up each
    /// tile one of them can spare. False if none can, so that the
    /// tile cannot be kept.
    fn fold_next(
        &mut self,
        ids: &mut [u32],
        live: &mut [u8; 34],
        taken: u8,
        best: &mut [f64; MAX_DRAWS],
    ) -> bool {
        let (first, last) = self.left(taken);
        let next_first = self.left(taken + 1).0;
        let (held, owed) = self.holding(ids);
        let mut nexts: TinyVec<[usize; 16]> = TinyVec::new();
        if owed > 0 && held > self.cap {
            let cells = self.cells;
            for at in 0..ids.len() {
                let from = ids[at];
                if from == DONE {
                    continue;
                }
                for &to in cells[at].sheds_of(from) {
                    ids[at] = to;
                    nexts.push(self.reach(ids, live, taken + 1));
                }
                ids[at] = from;
            }
            // A cell holding no spare holds its share's tiles less
            // the draws it owes, and the cap is at least the tiles
            // of the shares less one (see [`room`]), so cells over it
            // hold a spare. That takes a monotone distance (see
            // [`GoalShape::holds_room`]). Were it broken, the hand
            // could not hold the tile, and it is thrown.
            debug_assert!(!nexts.is_empty(), "over the cap with nothing to give up");
            if nexts.is_empty() {
                return false;
            }
        } else {
            nexts.push(self.reach(ids, live, taken + 1));
        }
        for next in nexts {
            for (left, b) in
                (first.max(1)..=last).zip(&mut best[usize::from(first.max(1) - first)..])
            {
                *b = b.max(self.odds[next + usize::from(left - 1 - next_first)]);
            }
        }
        true
    }

    /// Where the odds of the cells in states `ids`, `taken`
    /// draws in, start in `self.odds`; see [`Self::left`].
    fn reach(&mut self, ids: &mut [u32], live: &mut [u8; 34], taken: u8) -> usize {
        let key = ids
            .iter()
            .fold(u128::from(taken), |key, &s| key << 24 | u128::from(s));
        if let Some(&at) = self.memo.get(&key) {
            return at;
        }
        let cells = self.cells;
        let owed = self.holding(ids).1;
        let (first, last) = self.left(taken);
        let span = usize::from(last - first) + 1;
        let mut res = [0_f64; MAX_DRAWS];
        let res = &mut res[..span];
        if owed == 0 {
            res.fill(1.);
        } else if owed <= u32::from(last) {
            // Each tile that advances some cell, with the states
            // it can lead to.
            let mut moves: TinyVec<[(u8, u8, u32); 48]> = TinyVec::new();
            for (at, cell) in cells.iter().enumerate() {
                if ids[at] == DONE {
                    continue;
                }
                for &(tile, to) in &cell.next[ids[at] as usize] {
                    // Every tile a state accepts is in the pool:
                    // the pool is complete by construction.
                    if live[tile as usize] > 0 {
                        let to = if self.alone[at] && cell.dist[to as usize] == 0 {
                            DONE
                        } else {
                            to
                        };
                        moves.push((tile, at as u8, to));
                    }
                }
            }
            moves.sort_unstable();
            let mut weight = 0.;
            for (i, &(tile, ..)) in moves.iter().enumerate() {
                if i == 0 || moves[i - 1].0 != tile {
                    weight += f64::from(live[tile as usize]);
                }
            }
            let wall = (self.wall - f64::from(taken)).max(weight).max(1.);
            // One more draw in, the odds for `left − 1` draws
            // left are at `left − 1 − next_first`.
            let next_first = self.left(taken + 1).0;
            let mut at = 0;
            // A tile no cell can keep, for want of a tile to give up,
            // is thrown with the rest; see `fold_next`.
            let mut thrown = 0.;
            while at < moves.len() {
                let tile = moves[at].0;
                let mut best = [0_f64; MAX_DRAWS];
                let mut kept = false;
                while at < moves.len() && moves[at].0 == tile {
                    let (_, cell, to) = moves[at];
                    let cell = usize::from(cell);
                    let from = ids[cell];
                    ids[cell] = to;
                    live[tile as usize] -= 1;
                    kept |= self.fold_next(ids, live, taken, &mut best);
                    live[tile as usize] += 1;
                    ids[cell] = from;
                    at += 1;
                }
                let p = f64::from(live[tile as usize]) / wall;
                if !kept {
                    thrown += p;
                    continue;
                }
                for (r, b) in res.iter_mut().zip(&best) {
                    *r += p * b;
                }
            }
            let stay = 1. - weight / wall + thrown;
            if stay > 0. {
                let next = self.reach(ids, live, taken + 1);
                for (left, r) in
                    (first.max(1)..=last).zip(&mut res[usize::from(first.max(1) - first)..])
                {
                    *r += stay * self.odds[next + usize::from(left - 1 - next_first)];
                }
            }
        }
        let at = self.odds.len();
        self.odds.extend_from_slice(res);
        self.memo.insert(key, at);
        at
    }

    /// The odds from the cells as held, before any draw, for each
    /// number of draws from `lo` to `hi`: while they hold more
    /// than the cap — a hand that throws before it draws — the
    /// best of giving up each tile one of them can spare.
    fn start(&mut self, ids: &mut [u32], live: &mut [u8; 34]) -> Vec<f64> {
        let span = usize::from(self.hi - self.lo) + 1;
        if self.holding(ids).0 <= self.cap {
            let at = self.reach(ids, live, 0);
            return self.odds[at..at + span].to_vec();
        }
        let mut best = vec![0_f64; span];
        let mut gave = false;
        let cells = self.cells;
        for at in 0..ids.len() {
            let from = ids[at];
            for &to in cells[at].sheds_of(from) {
                gave = true;
                ids[at] = to;
                for (b, odds) in best.iter_mut().zip(self.start(ids, live)) {
                    *b = b.max(odds);
                }
            }
            ids[at] = from;
        }
        // As in `fold_next`: cells over the cap hold a spare, so one
        // can always go. Were none to, the cells would draw as held.
        debug_assert!(gave, "over the cap before drawing with nothing to give up");
        if !gave {
            let at = self.reach(ids, live, 0);
            return self.odds[at..at + span].to_vec();
        }
        best
    }
}

/// The most draws a run is asked about, plus one.
const MAX_DRAWS: usize = 32;

/// The most cells a run is asked about: a run's memo packs each
/// cell's state into 24 bits beside the draws taken, in 128. A
/// hand has five blocks, so no question has more open cells.
const MAX_CELLS: usize = 5;

/// Odds `cells` all complete within each number of draws from
/// `lo` to `hi`, from a pool of `wall` tiles, holding at most
/// `cap` tiles between draws, and the recursion states that took.
fn run(
    cells: &[&CellGraph],
    live: &[u8; 34],
    wall: f64,
    lo: u8,
    hi: u8,
    cap: u8,
) -> (Vec<f64>, usize) {
    assert!(lo <= hi && usize::from(hi) < MAX_DRAWS);
    assert!(cells.len() <= MAX_CELLS, "{} cells", cells.len());
    let alone = (0..cells.len())
        .map(|i| {
            (0..cells.len()).all(|j| {
                i == j
                    || !cells[i]
                        .pool
                        .iter()
                        .zip(&cells[j].pool)
                        .any(|(&a, &b)| a && b)
            })
        })
        .collect();
    let mut run = Run {
        cells,
        wall,
        lo,
        hi,
        cap,
        alone,
        memo: AHashMap::new(),
        odds: Vec::new(),
    };
    let odds = run.start(&mut vec![0; cells.len()], &mut live.clone());
    (odds, run.memo.len())
}

/// `n` choose `k`, as a float: the split's counts outgrow
/// integers long before they lose precision that matters.
fn choose(n: f64, k: usize) -> f64 {
    (0..k)
        .fold(1., |acc, i| acc * (n - i as f64) / (i as f64 + 1.))
        .max(0.)
}

/// Where the cells measured against one shape are, by their tiles
/// and share.
type CellsOfShape = AHashMap<([u8; 34], (u8, u8)), usize>;

/// What the scorer remembers about one wall's live counts.
#[derive(Default)]
struct Tables {
    cells: Vec<CellGraph>,
    /// Each cell's place in `cells`, by shape and then by its
    /// tiles and share.
    index: AHashMap<ShapeId, CellsOfShape>,
    /// One cell's odds over the whole wall, by cell, wall size
    /// and draws.
    alone: AHashMap<(usize, u16, u8), f64>,
    /// A component's odds after `n` draws into its pool, for
    /// each `n` asked so far, by its cells in order.
    parts: AHashMap<Vec<usize>, Vec<f64>>,
    /// Cells' odds when the hand holds them to a size, by the
    /// cells in order, the tiles they may hold, wall size and
    /// draws.
    held: AHashMap<(Vec<usize>, u8, u16, u8), f64>,
    /// Recursion states evaluated, as a measure of the work done.
    work: usize,
}

impl Tables {
    fn cell(&mut self, cell: &mut ShapedCell<'_>, live: &[u8; 34]) -> usize {
        let key = (cell.counts, cell.share);
        if let Some(&at) = self.index.get(&cell.id).and_then(|cells| cells.get(&key)) {
            return at;
        }
        self.cells
            .push(CellGraph::new(cell.shape, &cell.counts, cell.share, live));
        let at = self.cells.len() - 1;
        self.index
            .entry(cell.id.clone())
            .or_default()
            .insert(key, at);
        at
    }

    /// Odds the cells `ats` all complete within `draws` draws
    /// from the whole wall, holding at most `cap` tiles between
    /// draws: one recursion over all of them, since the room they
    /// share couples every one of them to the rest.
    fn held(&mut self, ats: &[usize], live: &[u8; 34], unseen: u16, draws: u8, cap: u8) -> f64 {
        let mut members = ats.to_vec();
        members.sort_unstable();
        let key = (members, cap, unseen, draws);
        if let Some(&hit) = self.held.get(&key) {
            return hit;
        }
        let cells: Vec<&CellGraph> = key.0.iter().map(|&m| &self.cells[m]).collect();
        let (odds, work) = run(&cells, live, f64::from(unseen), draws, draws, cap);
        self.work += work;
        self.held.insert(key, odds[0]);
        odds[0]
    }

    fn alone(&mut self, at: usize, live: &[u8; 34], unseen: u16, draws: u8) -> f64 {
        if let Some(&hit) = self.alone.get(&(at, unseen, draws)) {
            return hit;
        }
        let (odds, work) = run(
            &[&self.cells[at]],
            live,
            f64::from(unseen),
            draws,
            draws,
            u8::MAX,
        );
        let odds = odds[0];
        self.work += work;
        self.alone.insert((at, unseen, draws), odds);
        odds
    }

    /// Odds the cells `ats` all complete within `draws` draws.
    ///
    /// Cells whose pools overlap compete for the same tiles and
    /// are one component, scored by one recursion over their
    /// joint state; components draw from disjoint tiles, so they
    /// interact only through how many of the draws land in each
    /// pool. Those counts are multivariate hypergeometric, which
    /// makes the odds
    /// `Σ ∏ᵢ C(Qᵢ, nᵢ)·Pᵢ(nᵢ) · C(N − ΣQ, D − Σn) / C(N, D)`
    /// over the ways `n` of dividing the `D` draws, where `Pᵢ(n)`
    /// is component `i`'s odds after `n` draws from its `Qᵢ`
    /// tiles, drawn in a random order.
    fn split(&mut self, ats: &[usize], live: &[u8; 34], unseen: u16, draws: u8) -> f64 {
        let mut components = DSU::new(ats.len());
        for i in 0..ats.len() {
            for j in i + 1..ats.len() {
                let (a, b) = (&self.cells[ats[i]].pool, &self.cells[ats[j]].pool);
                if a.iter().zip(b).any(|(&x, &y)| x && y) {
                    components.union(i, j);
                }
            }
        }
        let d = usize::from(draws);
        let mut poly = vec![0.; d + 1];
        poly[0] = 1.;
        let mut pooled = 0.;
        for r in 0..ats.len() {
            let mut members: Vec<usize> = (0..ats.len())
                .filter(|&i| components.find(i) == r)
                .map(|i| ats[i])
                .collect();
            if members.is_empty() {
                continue;
            }
            members.sort_unstable();
            let size: f64 = (0..34)
                .filter(|&t| members.iter().any(|&m| self.cells[m].pool[t]))
                .map(|t| f64::from(live[t]))
                .sum();
            pooled += size;
            let mut have = self.parts.remove(&members).unwrap_or_default();
            if have.len() <= d {
                let cells: Vec<&CellGraph> = members.iter().map(|&m| &self.cells[m]).collect();
                let (odds, work) = run(&cells, live, size, 0, draws, u8::MAX);
                self.work += work;
                have = odds;
            }
            let mut product = vec![0.; d + 1];
            for (a, &p) in poly.iter().enumerate() {
                for (b, &odds) in have.iter().enumerate().take(d + 1 - a) {
                    product[a + b] += p * choose(size, b) * odds;
                }
            }
            poly = product;
            self.parts.insert(members, have);
        }
        let rest = f64::from(unseen) - pooled;
        let total: f64 = poly
            .iter()
            .enumerate()
            .map(|(a, &p)| p * choose(rest, d - a))
            .sum();
        total / choose(f64::from(unseen), d)
    }
}

thread_local! {
    /// The scorers' tables, by live counts. Odds depend on
    /// nothing else a scorer is asked, so every scorer of the
    /// same wall shares them: the groups of one tree, the
    /// enumeration that orders their plans and the pass that
    /// prices them all ask about the same cells.
    static TABLES: RefCell<AHashMap<[u8; 34], Rc<RefCell<Tables>>>> =
        RefCell::new(AHashMap::new());
}

/// Live counts whose tables are kept before they are all let
/// go: a hand asks about a few dozen walls, and a session about
/// many hands.
const KEPT_WALLS: usize = 64;

/// The most tiles the open cells `open` may hold between draws
/// in a hand holding `held`, when the hand's size can hold them at
/// all: `None` when they hold no tile to spare, when they could
/// not come to hold more than the hand does before they complete,
/// or when they are further than [`HELD_LIMIT`] tiles out.
///
/// Only the last is a choice of what to answer. Under the first
/// two the hand's size never binds, so the split, which is
/// cheaper, gives the held odds exactly.
///
/// `whole` is the tiles of every share asked and `base` those of
/// the complete cells, which hold just their share once they give
/// up a spare for nothing. The cap is the hand's size, or what the
/// shares need less one if more — a goal asks for more tiles than
/// the hand holds only when named outright — less `base`: a cell
/// with no spare then always fits beside the others, so cells
/// over the cap always hold a tile to give up.
fn room(held: u8, open: &[&CellGraph], whole: u8, base: u8, owed: u8) -> Option<u8> {
    let held = held.max(whole.saturating_sub(1));
    let sizes: u16 = open.iter().map(|cell| u16::from(cell.size[0])).sum();
    let can_outgrow = u16::from(base) + sizes + u16::from(owed) > u16::from(held) + 1;
    let spares = open.iter().any(|cell| cell.spares);
    (owed <= HELD_LIMIT && spares && can_outgrow).then(|| held.saturating_sub(base))
}

/// Odds that cells reach their shares within the draws left,
/// together.
///
/// The cells share one stream of draws, from a wall that
/// shrinks by one with each draw; a tile that advances a cell is
/// kept, and the rest are thrown. The hand holds
/// [`Draws::held`] tiles between draws, so once its cut tiles
/// are gone each tile it keeps but the last puts out a spare: a
/// tile one of the cells can do without, whichever leaves the
/// best odds. A plan that keeps spare tiles inside its cells — a
/// group read for fewer blocks than its tiles, a class of honours
/// waiting to pair — pays for them as the hand fills.
///
/// The odds are exact for that play (see [`Tables::split`] and
/// [`Run`]), with two simplifications: a tile two cells both want
/// goes to the cell that is better given the draws its pool will
/// still receive, which a player cannot know, and a thrown tile
/// is not struck from the live counts. Against the joint
/// recursion over every cell at once — which has only the second
/// — the first reads at most about 1.5% high, and against an
/// exact search of the same play over a real hand the second
/// reads at most 1.5% low. Further than [`HELD_LIMIT`] tiles from
/// complete the hand is not held to its size. None of its tiles
/// is held on speculation, so a cell several draws out reads low.
///
/// Odds depend only on the wall, so every scorer of the same
/// live counts shares one set of caches.
pub struct PlanScorer {
    live: [u8; 34],
    unseen: u16,
    horizon: u8,
    held: u8,
    tables: Rc<RefCell<Tables>>,
}

impl PlanScorer {
    /// A scorer of `draws`. Their `unseen` is every tile you might
    /// still draw, which is not the sum of `live` when a goal has
    /// marked tiles unusable; see [`unseen_of`].
    pub fn new(draws: &Draws) -> Self {
        let live = &draws.live;
        let tables = TABLES.with(|all| {
            let mut all = all.borrow_mut();
            if all.len() >= KEPT_WALLS && !all.contains_key(live) {
                all.clear();
            }
            Rc::clone(all.entry(*live).or_default())
        });
        Self {
            live: *live,
            unseen: draws.unseen.max(1),
            horizon: draws.horizon,
            held: draws.held,
            tables,
        }
    }

    /// The copies of each tile the scorer's wall holds.
    pub const fn live(&self) -> &[u8; 34] {
        &self.live
    }

    /// Odds that every cell of `plan` over `nodes` reaches its
    /// share; see [`Self::joint`].
    pub fn completion(&mut self, nodes: &[Node], plan: &Plan) -> f64 {
        let mut plain = vec![PlainShape; nodes.len()];
        let mut cells: Vec<ShapedCell<'_>> = plain
            .iter_mut()
            .zip(nodes)
            .zip(&plan.shares)
            .map(|((shape, node), &share)| ShapedCell {
                id: ShapeId::Plain,
                shape,
                counts: node.counts(),
                share,
            })
            .collect();
        self.joint(&mut cells)
    }

    /// Odds that every one of `cells` reaches its share, together,
    /// within the draws left or the draws they owe, whichever is
    /// more.
    ///
    /// Within the draws left this is the chance they complete.
    /// Cells owing more than that cannot complete, and are scored
    /// over exactly the draws they owe — the chance that every
    /// draw advances them — which still puts the closer and the
    /// wider of them first; a caller marks them out of reach by
    /// their distance.
    pub fn joint(&mut self, cells: &mut [ShapedCell<'_>]) -> f64 {
        self.joint_over(cells, true)
    }

    /// [`Self::joint`], over the draws left even where the cells
    /// owe more unless `stretch` is set.
    fn joint_over(&mut self, cells: &mut [ShapedCell<'_>], stretch: bool) -> f64 {
        let mut tables = self.tables.borrow_mut();
        let mut open = Vec::with_capacity(cells.len());
        // The tiles of every share asked, and those of the complete
        // ones, which hold just their share once they give up any
        // spare, for nothing.
        let (mut whole, mut base) = (0_u8, 0_u8);
        // The open cells' places among `cells`.
        let mut asked = Vec::with_capacity(cells.len());
        for (i, cell) in cells.iter_mut().enumerate() {
            let at = tables.cell(cell, &self.live);
            let graph = &tables.cells[at];
            whole += graph.whole;
            if graph.dist[0] == 0 {
                base += graph.whole;
                continue;
            }
            if graph.next[0].is_empty() {
                return 0.;
            }
            open.push(at);
            asked.push(i);
        }
        let owed: u8 = open.iter().map(|&at| tables.cells[at].dist[0]).sum();
        let draws = if stretch {
            self.horizon.max(owed)
        } else {
            self.horizon
        };
        let draws = draws.min(u8::try_from(self.unseen).unwrap_or(u8::MAX));
        let graphs: Vec<&CellGraph> = open.iter().map(|&at| &tables.cells[at]).collect();
        if let Some(cap) = room(self.held, &graphs, whole, base, owed) {
            for (&at, &i) in open.iter().zip(&asked) {
                tables.cells[at].with_sheds(cells[i].shape, &self.live);
            }
            return tables.held(&open, &self.live, self.unseen, draws, cap);
        }
        match open.as_slice() {
            [] => 1.,
            &[at] => tables.alone(at, &self.live, self.unseen, draws),
            ats => tables.split(ats, &self.live, self.unseen, draws),
        }
    }

    /// See [`cell_wait_equivalent`].
    pub fn wait_equivalent(&mut self, counts: &[u8; 34], share: (u8, u8)) -> f64 {
        let odds = self.odds(counts, share);
        wait_width(odds, f64::from(self.unseen), self.horizon)
    }

    /// The raw odds of one cell reaching `share` within the
    /// draws left: those of a plan of that one cell. Prefer
    /// [`Self::wait_equivalent`] for anything a person reads.
    pub fn odds(&mut self, counts: &[u8; 34], share: (u8, u8)) -> f64 {
        self.joint_over(
            &mut [ShapedCell {
                id: ShapeId::Plain,
                shape: &mut PlainShape,
                counts: *counts,
                share,
            }],
            false,
        )
    }

    /// Recursion states the scorer's tables have evaluated.
    #[cfg(test)]
    fn work(&self) -> usize {
        self.tables.borrow().work
    }

    /// The odds of `plan` from one recursion over the joint state
    /// of every cell, the whole wall its pool, over the draws
    /// [`Self::joint`] takes: what the split factorises, less its
    /// one piece of hindsight.
    #[cfg(test)]
    fn whole_joint(&self, nodes: &[Node], plan: &Plan) -> f64 {
        let graphs: Vec<CellGraph> = nodes
            .iter()
            .zip(&plan.shares)
            .map(|(node, &share)| {
                let mut graph = CellGraph::new(&mut PlainShape, &node.counts(), share, &self.live);
                graph.with_sheds(&mut PlainShape, &self.live);
                graph
            })
            .collect();
        let whole: u8 = graphs.iter().map(|g| g.whole).sum();
        let base: u8 = graphs
            .iter()
            .filter(|g| g.dist[0] == 0)
            .map(|g| g.whole)
            .sum();
        let cells: Vec<&CellGraph> = graphs.iter().filter(|g| g.dist[0] > 0).collect();
        let owed: u8 = cells.iter().map(|g| g.dist[0]).sum();
        let cap = room(self.held, &cells, whole, base, owed).unwrap_or(u8::MAX);
        let draws = self.horizon.max(owed);
        run(
            &cells,
            &self.live,
            f64::from(self.unseen),
            draws,
            draws,
            cap,
        )
        .0[0]
    }
}

/// Odds that `counts` reaches `share` within the draws left,
/// measured against an arbitrary [`GoalShape`]: one cell over
/// the whole wall, as [`PlanScorer`] scores a plan of one cell.
///
/// It is what a goal with no plan tree — a yaku whose blocks are
/// constrained, a form — is scored with, and what the plain
/// goal is scored with when the two must be compared on the same
/// footing.
pub fn shape_completion(
    shape: &mut dyn GoalShape,
    counts: &[u8; 34],
    share: (u8, u8),
    draws: &Draws,
) -> f64 {
    let (live, horizon) = (&draws.live, draws.horizon);
    let dist = shape.distance(counts, share);
    if dist == 0 {
        return 1.;
    }
    // Asked further out than the draws left, the graph of every
    // state on the way would be built for nothing.
    if dist > horizon || dist > shape.exact_limit() {
        return 0.;
    }
    let mut graph = CellGraph::new(shape, counts, share, live);
    let cap = room(draws.held, &[&graph], graph.whole, 0, dist).unwrap_or(u8::MAX);
    if cap < u8::MAX {
        graph.with_sheds(shape, live);
    }
    run(
        &[&graph],
        live,
        f64::from(draws.unseen.max(1)),
        horizon,
        horizon,
        cap,
    )
    .0[0]
}

/// The number of live copies `c` a cell one draw from its share
/// would need to complete with `odds` within `horizon` draws from
/// a wall of `unseen` tiles that shrinks with each draw — the
/// inverse of `1 − ∏ⱼ (1 − c / (unseen − j))` — found by
/// bisection, since that rises with `c`.
fn wait_width(odds: f64, unseen: f64, horizon: u8) -> f64 {
    if odds <= 0. || horizon == 0 {
        return 0.;
    }
    if odds >= 1. {
        return unseen;
    }
    let reach = |c: f64| {
        let miss: f64 = (0..horizon)
            .map(|j| {
                // Draw the whole wall and no copy is missed.
                let wall = unseen - f64::from(j);
                if wall <= 0. {
                    0.
                } else {
                    (1. - c / wall).max(0.)
                }
            })
            .product();
        1. - miss
    };
    let (mut lo, mut hi) = (0., unseen);
    for _ in 0..60 {
        let mid = (lo + hi) / 2.;
        if reach(mid) < odds {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    (lo + hi) / 2.
}

/// A cell's completion odds expressed as the width of a
/// one-draw-away wait with the same odds over the draws left.
///
/// The raw probability is hard to read: it means nothing
/// without knowing the horizon. Inverting it onto the
/// tile-count scale players already use fixes that. A cell
/// one draw from its share with four live copies reads as
/// exactly 4.0, so the unit is calibrated against the familiar
/// four-tile kanchan and eight-tile ryanmen; a cell further out
/// is quoted in the same currency, which is what makes `15m`
/// (3.2, its `3m` bridging into a ryankan) legibly better than
/// `19s` (2.0).
pub fn cell_wait_equivalent(counts: &[u8; 34], share: (u8, u8), draws: &Draws) -> f64 {
    PlanScorer::new(draws).wait_equivalent(counts, share)
}

/// [`cell_wait_equivalent`] for the tiles of one node.
pub fn node_wait_equivalent(node: &Node, share: (u8, u8), draws: &Draws) -> f64 {
    cell_wait_equivalent(&counts_of(&node_tiles(node)), share, draws)
}

/// Tiles in a hand between draws. Below this the hand is a
/// fragment: it cannot hold a yaku, so it has no value to rank.
pub const FULL_HAND: u8 = 13;

/// Default (mentsu, pair) goal for a shape of `count` tiles: as
/// many mentsu as fit, plus a pair when the remainder allows
/// working toward one.
pub fn default_goal(count: u8) -> (u8, u8) {
    let mg = (count / 3).min(4);
    let pg = u8::from(!count.is_multiple_of(3));
    (mg, pg)
}

/// Why a hand cannot be read toward a goal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HandError {
    /// It holds no tiles.
    Empty,
    /// It holds more tiles than a hand can: this many.
    TooMany(u8),
    /// The goal needs more tiles than the hand can hold after a
    /// draw.
    GoalTooBig { mg: u8, pg: u8, count: u8 },
}

impl std::fmt::Display for HandError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match *self {
            Self::Empty => write!(f, "the hand is empty"),
            Self::TooMany(count) => write!(f, "got {count} tiles; a hand holds at most 14"),
            Self::GoalTooBig { mg, pg, count } => write!(
                f,
                "a goal of {mg} mentsu + {pg} pair needs {} tiles, but a {count}-tile \
                 hand holds at most {} after a draw",
                3 * mg + 2 * pg,
                count + 1
            ),
        }
    }
}

/// The (mentsu, pair) goal `tehai` is read toward: `mg` and `pg`
/// where given, [`default_goal`] for its size where not, checked
/// against what the hand can hold.
pub fn hand_goal(tehai: &[u8; 34], mg: Option<u8>, pg: Option<u8>) -> Result<(u8, u8), HandError> {
    let count: u8 = tehai.iter().sum();
    if count == 0 {
        return Err(HandError::Empty);
    }
    if count > 14 {
        return Err(HandError::TooMany(count));
    }
    let (default_mg, default_pg) = default_goal(count);
    let (mg, pg) = (mg.unwrap_or(default_mg), pg.unwrap_or(default_pg));
    // One tile over the hand is the most it can hold after a draw.
    if 3 * mg + 2 * pg > count + 1 {
        return Err(HandError::GoalTooBig { mg, pg, count });
    }
    Ok((mg, pg))
}

/// Draws left after turn `turn` (1-18) of a hand's 18: none on
/// the last.
pub const fn draws_left(turn: u8) -> u8 {
    18_u8.saturating_sub(turn)
}

/// The draws a hand has left to complete in: what the wall still
/// holds, and how many draws there are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Draws {
    /// Copies of each tile type the hand can still draw and use.
    pub live: [u8; 34],
    /// Tiles not yet seen. Held apart from `live` because a goal
    /// that cannot use some tiles zeroes their live count, and
    /// those tiles are still in the wall.
    pub unseen: u16,
    /// Draws left in the hand.
    pub horizon: u8,
    /// Whether the hand holds a tile over its draws (3k+2 tiles):
    /// it throws one before it draws again, so a reading of it
    /// must name a tile it can throw now.
    pub discard_first: bool,
    /// Tiles the hand holds between draws: thirteen for a whole
    /// hand, one fewer than it holds when it must throw first.
    /// Every question about the hand's cells holds them to this
    /// many but at the draw that completes them; see
    /// [`PlanScorer`].
    pub held: u8,
}

impl Draws {
    /// The draws of a hand holding `tehai`, with every copy it
    /// does not hold still live: what a [`Situation`] that knows
    /// nothing else gives. An analysis of a real hand reads its
    /// draws from its `Situation` ([`Situation::draws`]), which
    /// knows what else is out of the wall.
    ///
    /// [`Situation`]: super::situation::Situation
    /// [`Situation::draws`]: super::situation::Situation::draws
    pub fn for_hand(tehai: &[u8; 34], horizon: u8) -> Self {
        let mut live = [0_u8; 34];
        for (l, &c) in live.iter_mut().zip(tehai.iter()) {
            *l = 4_u8.saturating_sub(c);
        }
        let tiles: u8 = tehai.iter().sum();
        Self {
            live,
            unseen: unseen_of(&live),
            horizon,
            discard_first: tiles % 3 == 2,
            held: if tiles % 3 == 2 { tiles - 1 } else { tiles },
        }
    }

    /// `horizon` draws from a wall of `live` copies, every one of
    /// which can be drawn and used, with no hand around them to
    /// hold the cells to a size.
    pub fn of_wall(live: &[u8; 34], horizon: u8) -> Self {
        Self {
            live: *live,
            unseen: unseen_of(live),
            horizon,
            discard_first: false,
            held: u8::MAX,
        }
    }

    /// The same draws for a goal that can use only `live`.
    pub const fn with_live(self, live: [u8; 34]) -> Self {
        Self { live, ..self }
    }
}

/// Tiles you might still draw, when every remaining copy is one
/// you could use. Callers whose `live` has been masked — a goal
/// that forbids some tiles zeroes them — must pass the true wall
/// size instead, or every draw looks likelier than it is.
pub fn unseen_of(live: &[u8; 34]) -> u16 {
    live.iter().map(|&c| u16::from(c)).sum()
}

/// Order of two scored plans serving the same goal, best first:
/// exact plans before slack ones, then plan quality.
fn plan_cmp(a: &(f64, Plan), b: &(f64, Plan)) -> Ordering {
    a.1.slack
        .cmp(&b.1.slack)
        .then_with(|| plan_quality_cmp(a, b))
}

/// Quality order of two scored plans over the same cells,
/// better first: likeliest to complete, then a canonical
/// comparison of the shares themselves so the order is total
/// and reproducible.
///
/// The score subsumes what acceptance and balance were
/// measuring — a wider cell completes sooner, and so usually
/// does a plan that spreads its deficit — but it overrules them
/// where they were wrong. A single cell two draws from its
/// share with twenty copies to make a taatsu and eight to
/// finish it beats two separate kanchans at four copies each,
/// which the old leximin key ranked the other way.
fn plan_quality_cmp(a: &(f64, Plan), b: &(f64, Plan)) -> Ordering {
    scores_cmp(a.0, b.0)
        .then_with(|| {
            // Plans that cannot complete in the draws left all
            // score zero; the wider of them is still the better
            // place to be.
            if a.0 == 0. && b.0 == 0. {
                b.1.acceptance_count.cmp(&a.1.acceptance_count)
            } else {
                Ordering::Equal
            }
        })
        .then_with(|| a.1.shares.cmp(&b.1.shares))
}

/// Higher score first, with near-ties treated as ties: plans
/// that are genuinely equivalent should reach the canonical
/// tiebreak rather than being ordered by float noise.
fn scores_cmp(a: f64, b: f64) -> Ordering {
    if (a - b).abs() <= 1e-12 * a.abs().max(b.abs()).max(1.) {
        return Ordering::Equal;
    }
    b.partial_cmp(&a).unwrap_or(Ordering::Equal)
}

#[allow(clippy::too_many_arguments)]
fn plan_dfs(
    candidates: &[Vec<PlanCandidate>],
    idx: usize,
    remaining: (u8, u8),
    budget: u8,
    max_slack: u8,
    cell_cap: u8,
    shares: &mut Vec<(u8, u8)>,
    dists: &mut Vec<u8>,
    goal: (u8, u8),
    live: &[u8; 34],
    out: &mut Vec<Plan>,
) {
    if idx == candidates.len() {
        // The budget includes `max_slack` tiles beyond the
        // goal's optimal distance; whatever is left unspent
        // below that allowance is the plan's slack.
        if remaining == (0, 0) && budget <= max_slack {
            let acc: BTreeSet<u8> = candidates
                .iter()
                .zip(shares.iter())
                .flat_map(|(cands, share)| {
                    cands
                        .iter()
                        .find(|c| c.share == *share)
                        .map_or(&[] as &[u8], |c| &c.acceptance)
                        .iter()
                        .copied()
                })
                .collect();
            let acceptance: Vec<u8> = acc.into_iter().collect();
            let acceptance_count = weigh(&acceptance, live);
            out.push(Plan {
                goal,
                shares: shares.clone(),
                dists: dists.clone(),
                slack: max_slack - budget,
                acceptance,
                acceptance_count,
                promotions: Vec::new(),
                promotion_count: 0,
            });
        }
        return;
    }
    for c in &candidates[idx] {
        let (m, p) = c.share;
        // Beyond the joint budget, each cell is individually
        // capped at the goal's optimal distance: a slack plan
        // may not concentrate more distance in one cell than
        // the whole shape is from the goal (exact plans satisfy
        // this trivially), which rules out degenerate lumps
        // like a lone taatsu claiming two mentsu.
        if m > remaining.0 || p > remaining.1 || c.dist > budget || c.dist > cell_cap {
            continue;
        }
        shares.push((m, p));
        dists.push(c.dist);
        plan_dfs(
            candidates,
            idx + 1,
            (remaining.0 - m, remaining.1 - p),
            budget - c.dist,
            max_slack,
            cell_cap,
            shares,
            dists,
            goal,
            live,
            out,
        );
        shares.pop();
        dists.pop();
    }
}

pub fn decompose_suit(counts: &[u8], is_jihai: bool, offset: u8) -> Vec<(u8, u8, Partition)> {
    let costs = shanten::get_suit_costs(counts);
    let mut all_partitions = BTreeSet::new();
    let mut current_counts = counts.to_vec();
    backtrack(
        &mut current_counts,
        0,
        0,
        0,
        0,
        &mut vec![],
        &mut all_partitions,
        is_jihai,
        offset,
    );

    let mut results = vec![];
    for pg in 0..=1 {
        for mg in 0..=4 {
            let target = costs[5 * pg as usize + mg as usize];
            if target == u8::MAX {
                continue;
            }
            for p in &all_partitions {
                if p.cost_for_goal(mg, pg) == target {
                    results.push((mg, pg, p.clone()));
                }
            }
        }
    }
    results
}

impl Ord for Partition {
    fn cmp(&self, other: &Self) -> Ordering {
        self.blocks.cmp(&other.blocks)
    }
}
impl PartialOrd for Partition {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

#[allow(clippy::too_many_arguments)]
fn backtrack(
    counts: &mut [u8],
    m: u8,
    p: u8,
    t: u8,
    i: u8,
    current_blocks: &mut Vec<Block>,
    results: &mut BTreeSet<Partition>,
    is_jihai: bool,
    offset: u8,
) {
    let first = (0..counts.len()).find(|&idx| counts[idx] > 0);
    if first.is_none() {
        let mut blocks = current_blocks.clone();
        blocks.sort();
        results.insert(Partition { blocks, m, p, t, i });
        return;
    }
    let first = first.unwrap();
    let g = |idx: usize| offset + idx as u8;

    if counts[first] >= 3 {
        counts[first] -= 3;
        current_blocks.push(Block::Kotsu(g(first)));
        backtrack(
            counts,
            m + 1,
            p,
            t,
            i,
            current_blocks,
            results,
            is_jihai,
            offset,
        );
        current_blocks.pop();
        counts[first] += 3;
    }
    if !is_jihai
        && first <= 6
        && counts[first] > 0
        && counts[first + 1] > 0
        && counts[first + 2] > 0
    {
        counts[first] -= 1;
        counts[first + 1] -= 1;
        counts[first + 2] -= 1;
        current_blocks.push(Block::Shuntsu(g(first)));
        backtrack(
            counts,
            m + 1,
            p,
            t,
            i,
            current_blocks,
            results,
            is_jihai,
            offset,
        );
        current_blocks.pop();
        counts[first] += 1;
        counts[first + 1] += 1;
        counts[first + 2] += 1;
    }
    if counts[first] >= 2 {
        counts[first] -= 2;
        current_blocks.push(Block::Pair(g(first)));
        backtrack(
            counts,
            m,
            p + 1,
            t,
            i,
            current_blocks,
            results,
            is_jihai,
            offset,
        );
        current_blocks.pop();
        counts[first] += 2;
    }
    if !is_jihai {
        if first <= 7 && counts[first] > 0 && counts[first + 1] > 0 {
            counts[first] -= 1;
            counts[first + 1] -= 1;
            let b = if first == 0 || first == 7 {
                Block::Penchan(g(first), g(first + 1))
            } else {
                Block::Ryanmen(g(first), g(first + 1))
            };
            current_blocks.push(b);
            backtrack(
                counts,
                m,
                p,
                t + 1,
                i,
                current_blocks,
                results,
                is_jihai,
                offset,
            );
            current_blocks.pop();
            counts[first] += 1;
            counts[first + 1] += 1;
        }
        if first <= 6 && counts[first] > 0 && counts[first + 2] > 0 {
            counts[first] -= 1;
            counts[first + 2] -= 1;
            current_blocks.push(Block::Kanchan(g(first), g(first + 2)));
            backtrack(
                counts,
                m,
                p,
                t + 1,
                i,
                current_blocks,
                results,
                is_jihai,
                offset,
            );
            current_blocks.pop();
            counts[first] += 1;
            counts[first + 2] += 1;
        }
    }
    counts[first] -= 1;
    current_blocks.push(Block::Isolated(g(first)));
    backtrack(
        counts,
        m,
        p,
        t,
        i + 1,
        current_blocks,
        results,
        is_jihai,
        offset,
    );
    current_blocks.pop();
    counts[first] += 1;
}

struct DSU {
    parent: Vec<usize>,
}
impl DSU {
    fn new(n: usize) -> Self {
        Self {
            parent: (0..n).collect(),
        }
    }
    fn find(&mut self, i: usize) -> usize {
        if self.parent[i] == i {
            i
        } else {
            self.parent[i] = self.find(self.parent[i]);
            self.parent[i]
        }
    }
    fn union(&mut self, i: usize, j: usize) {
        let root_i = self.find(i);
        let root_j = self.find(j);
        if root_i != root_j {
            self.parent[root_i] = root_j;
        }
    }
}

/// Tiles as copies of each tile type.
pub fn counts_of(tiles: &[u8]) -> [u8; 34] {
    let mut counts = [0_u8; 34];
    for &t in tiles {
        counts[t as usize] += 1;
    }
    counts
}

/// Copies of each tile type as a sorted list of tiles; the
/// inverse of [`counts_of`].
pub fn tiles_of(counts: &[u8; 34]) -> Vec<u8> {
    (0..34_u8)
        .flat_map(|t| std::iter::repeat_n(t, counts[t as usize] as usize))
        .collect()
}

/// How multi-interpretation (entangled) groups present their
/// views.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ViewStyle {
    /// One view per shanten-optimal interpretation. Canonical:
    /// no heuristic choices are involved.
    #[default]
    Flat,
    /// Cluster interpretations that agree on sub-shape
    /// boundaries and factor the agreement out, so common
    /// blocks appear once and disagreements become nested
    /// groups. Ties between equally valid clusterings are
    /// broken by a greedy heuristic (see `greedy_clustering`);
    /// clients that want to choose their own tie-break can stay
    /// on `Flat` and use `enumerate_clusterings` +
    /// `apply_clustering` instead.
    Refined,
}

pub fn analyze_hand(tiles: &[u8; 34], mg: u8, pg: u8) -> TileGroup {
    analyze_hand_styled(tiles, mg, pg, ViewStyle::Flat)
}

pub fn analyze_hand_styled(tiles: &[u8; 34], mg: u8, pg: u8, style: ViewStyle) -> TileGroup {
    analyze_hand_slack(tiles, mg, pg, style, 0)
}

/// [`analyze_hand_styled`] with a slack budget: interpretations
/// up to `slack` tiles over the optimal distance also join the
/// structure. They entangle tiles that the optimal reading
/// would freeze into fixed blocks (giving flexible shapes like
/// 344567899s a group of their own), surface as upgrade goal
/// shares, and feed slack plans in [`enumerate_plans_multi`].
/// Slack never compounds: the budget is per root-to-leaf path,
/// so everything below an upgrade commitment is exact.
pub fn analyze_hand_slack(
    tiles: &[u8; 34],
    mg: u8,
    pg: u8,
    style: ViewStyle,
    slack: u8,
) -> TileGroup {
    analyze_hand_with_live(tiles, mg, pg, style, slack, &live_counts(tiles))
}

/// [`analyze_hand_slack`] with the remaining copies supplied
/// rather than derived from `tiles`.
///
/// Two callers need this. One holds more tiles than it is
/// analysing — a sub-hand's live counts must account for the
/// whole hand — and one is analysing a hand under a restriction
/// that also binds its future draws: zeroing the live count of a
/// tile the goal cannot use stops it being counted as
/// acceptance, which is what makes a yaku goal mean "reach this
/// with tiles the yaku allows" rather than "reach this from
/// these tiles".
pub fn analyze_hand_with_live(
    tiles: &[u8; 34],
    mg: u8,
    pg: u8,
    style: ViewStyle,
    slack: u8,
    live: &[u8; 34],
) -> TileGroup {
    let suit_res = [
        decompose_suit(&tiles[0..9], false, 0),
        decompose_suit(&tiles[9..18], false, 9),
        decompose_suit(&tiles[18..27], false, 18),
        decompose_suit(&tiles[27..34], true, 27),
    ];
    // Cheapest total cost per block multiset: the same blocks
    // can arise from several share assignments with different
    // costs, and only the cheapest reading determines whether
    // the interpretation fits the slack budget.
    let mut interpretation_costs: HashMap<Vec<Block>, u8> = HashMap::new();
    let mut min_total_cost = u8::MAX;

    for m_p in &suit_res[0] {
        for p_p in &suit_res[1] {
            for s_p in &suit_res[2] {
                for z_p in &suit_res[3] {
                    if m_p.0 + p_p.0 + s_p.0 + z_p.0 != mg || m_p.1 + p_p.1 + s_p.1 + z_p.1 != pg {
                        continue;
                    }
                    let total_cost = m_p.2.cost_for_goal(m_p.0, m_p.1)
                        + p_p.2.cost_for_goal(p_p.0, p_p.1)
                        + s_p.2.cost_for_goal(s_p.0, s_p.1)
                        + z_p.2.cost_for_goal(z_p.0, z_p.1);
                    min_total_cost = min_total_cost.min(total_cost);
                    if total_cost > min_total_cost.saturating_add(slack) {
                        continue;
                    }
                    let mut blocks = Vec::new();
                    blocks.extend(m_p.2.blocks.clone());
                    blocks.extend(p_p.2.blocks.clone());
                    blocks.extend(s_p.2.blocks.clone());
                    blocks.extend(z_p.2.blocks.clone());
                    blocks.sort();
                    let entry = interpretation_costs.entry(blocks).or_insert(total_cost);
                    *entry = (*entry).min(total_cost);
                }
            }
        }
    }
    let interpretations: BTreeSet<Vec<Block>> = interpretation_costs
        .into_iter()
        .filter(|&(_, cost)| cost <= min_total_cost + slack)
        .map(|(blocks, _)| blocks)
        .collect();

    let mut global_tiles = Vec::new();
    for (t, &c) in tiles.iter().enumerate() {
        for _ in 0..c {
            global_tiles.push(t as u8);
        }
    }
    let goals = vec![(mg, pg)];
    let nodes = build_tile_group(
        global_tiles.clone(),
        interpretations.into_iter().collect(),
        &goals,
        &[],
        live,
        style,
    );

    if nodes.len() == 1
        && let Node::Group(tg) = &nodes[0]
    {
        return *tg.clone();
    }
    let stats = shape_stats_with_live(tiles, &goals, live);
    let root_view = View {
        nodes,
        goals: goals.clone(),
        upgrade_goals: Vec::new(),
        acceptance: stats.acceptance.clone(),
        acceptance_count: stats.acceptance_count,
    };
    TileGroup {
        tiles: global_tiles,
        goals,
        upgrade_goals: Vec::new(),
        stats,
        views: vec![root_view],
    }
}

fn block_tally(blocks: &[Block]) -> (u8, u8, u8, u8) {
    let (mut m, mut p, mut t, mut i) = (0_u8, 0_u8, 0_u8, 0_u8);
    for b in blocks {
        match b {
            Block::Shuntsu(_) | Block::Kotsu(_) => m += 1,
            Block::Pair(_) => p += 1,
            Block::Ryanmen(..) | Block::Kanchan(..) | Block::Penchan(..) => t += 1,
            Block::Isolated(_) => i += 1,
        }
    }
    (m, p, t, i)
}

/// The goal shares an interpretation serves, classified by path
/// slack: a share lands in the first list when serving it costs
/// no slack at all (an exact share reached at the shape's
/// optimal distance), and in the second when it costs exactly
/// one tile — an exact share served one over the optimum, or an
/// upgrade share served exactly. Upgrade shares served over the
/// optimum would need two tiles of slack and are dropped.
fn interpretation_goal_shares(
    blocks: &[Block],
    counts: &[u8; 34],
    goals: &[(u8, u8)],
    upgrade_goals: &[(u8, u8)],
) -> GoalShares {
    let (m, p, t, i) = block_tally(blocks);
    let mut exact = Vec::new();
    let mut upgrades = Vec::new();
    for (&(mg, pg), goal_slack) in goals
        .iter()
        .map(|g| (g, 0_u8))
        .chain(upgrade_goals.iter().map(|g| (g, 1_u8)))
    {
        // The tally counts blocks, not tiles, so it cannot see
        // that two pairs are two pairs of the *same* tile:
        // 1111m tallies as two pairs and is charged one draw
        // each to make them kotsu, which would want six copies
        // of a tile that has four. Where it comes back under
        // the exact distance it has done exactly that, and an
        // interpretation whose own cost is unknown cannot be
        // called optimal for anything — so its share is
        // dropped rather than guessed at.
        let Some(serve_excess) =
            block_tally_cost(m, p, t, i, mg, pg).checked_sub(shape_distance(counts, mg, pg))
        else {
            continue;
        };
        match goal_slack + serve_excess {
            0 => exact.push((mg, pg)),
            1 => upgrades.push((mg, pg)),
            _ => {}
        }
    }
    (exact, upgrades)
}

/// Acceptance of a single interpretation: tiles that upgrade
/// one of its blocks in a way that lowers the interpretation's
/// cost toward some goal it is optimal for.
fn interpretation_acceptance(
    blocks: &[Block],
    counts: &[u8; 34],
    goals: &[(u8, u8)],
    live: &[u8; 34],
) -> (Vec<u8>, u8) {
    let (m, p, t, i) = block_tally(blocks);

    let mut acc = BTreeSet::new();
    for &(mg, pg) in goals {
        let dist = shape_distance(counts, mg, pg);
        if dist == 0 {
            continue;
        }
        let base = block_tally_cost(m, p, t, i, mg, pg);
        if base != dist {
            // This interpretation is not optimal for this goal
            // share; upgrades toward it don't reflect the view.
            continue;
        }
        for b in blocks {
            for u in b.upgrades() {
                if live[u.tile as usize] == 0 {
                    continue;
                }
                let cost = block_tally_cost(
                    (m as i8 + u.dm) as u8,
                    (p as i8 + u.dp) as u8,
                    (t as i8 + u.dt) as u8,
                    (i as i8 + u.di) as u8,
                    mg,
                    pg,
                );
                if cost < base {
                    acc.insert(u.tile);
                }
            }
        }
    }
    let acc: Vec<u8> = acc.into_iter().collect();
    let count = weigh(&acc, live);
    (acc, count)
}

/// Maps tile-type multiset to concrete tile instances so blocks
/// from different interpretations can be compared by which
/// copies they consume. Instance assignment is canonical:
/// interpretations keep their blocks sorted and copies are
/// handed out greedily in that order.
struct InstanceMap {
    flat_idx: HashMap<u8, Vec<usize>>,
    instance_to_type: Vec<u8>,
}

impl InstanceMap {
    fn new(tiles: &[u8]) -> Self {
        let counts = counts_of(tiles);
        let mut sorted_tiles = tiles.to_vec();
        sorted_tiles.sort_unstable();
        let mut unique_tiles = sorted_tiles;
        unique_tiles.dedup();

        let mut flat_idx: HashMap<u8, Vec<usize>> = HashMap::new();
        let mut instance_to_type = vec![0_u8; tiles.len()];
        let mut curr = 0;
        for &t in &unique_tiles {
            let mut instances = Vec::new();
            for _ in 0..counts[t as usize] {
                instances.push(curr);
                instance_to_type[curr] = t;
                curr += 1;
            }
            flat_idx.insert(t, instances);
        }
        Self {
            flat_idx,
            instance_to_type,
        }
    }

    const fn total(&self) -> usize {
        self.instance_to_type.len()
    }

    /// Connected components of tile instances after linking the
    /// tiles inside every block of every given interpretation.
    /// Components are sorted by their first instance.
    fn union_components(&self, interps: &[&Vec<Block>]) -> Vec<Vec<usize>> {
        let mut dsu = DSU::new(self.total());
        for p in interps {
            let mut used = HashMap::new();
            for b in *p {
                let b_tiles = b.tiles();
                let first_flat = self.flat_idx[&b_tiles[0]][*used.entry(b_tiles[0]).or_insert(0)];
                for &t in &b_tiles {
                    let f = self.flat_idx[&t][*used.entry(t).or_insert(0)];
                    dsu.union(first_flat, f);
                    *used.entry(t).or_insert(0) += 1;
                }
            }
        }
        let mut components: HashMap<usize, Vec<usize>> = HashMap::new();
        for i in 0..self.total() {
            let root = dsu.find(i);
            components.entry(root).or_default().push(i);
        }
        let mut list: Vec<_> = components.into_values().collect();
        list.sort_by_key(|c| c[0]);
        list
    }

    /// The blocks of `interp` whose instances fall inside `comp`.
    fn blocks_in_component(&self, interp: &[Block], comp: &[usize]) -> Vec<Block> {
        let mut blocks = Vec::new();
        let mut used = HashMap::new();
        for b in interp {
            let b_tiles = b.tiles();
            let first_instance = self.flat_idx[&b_tiles[0]][*used.entry(b_tiles[0]).or_insert(0)];
            if comp.contains(&first_instance) {
                blocks.push(b.clone());
            }
            for &t in &b_tiles {
                *used.entry(t).or_insert(0) += 1;
            }
        }
        blocks.sort();
        blocks
    }

    fn component_tiles(&self, comp: &[usize]) -> Vec<u8> {
        let mut tiles: Vec<u8> = comp.iter().map(|&i| self.instance_to_type[i]).collect();
        tiles.sort_unstable();
        tiles
    }
}

fn build_tile_group(
    tiles: Vec<u8>,
    interpretations: Vec<Vec<Block>>,
    goals: &[(u8, u8)],
    upgrade_goals: &[(u8, u8)],
    live: &[u8; 34],
    style: ViewStyle,
) -> Vec<Node> {
    if interpretations.is_empty() {
        return vec![];
    }
    let interpretations: Vec<Vec<Block>> = interpretations
        .into_iter()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    if interpretations.len() == 1 && interpretations[0].len() == 1 {
        return vec![Node::Block(interpretations[0][0].clone())];
    }

    let counts = counts_of(&tiles);
    let imap = InstanceMap::new(&tiles);
    let interp_refs: Vec<&Vec<Block>> = interpretations.iter().collect();
    let components = imap.union_components(&interp_refs);

    if components.len() > 1 {
        let mut nodes = Vec::new();
        for comp in &components {
            let comp_tiles = imap.component_tiles(comp);
            let comp_interp: BTreeSet<Vec<Block>> = interpretations
                .iter()
                .map(|p| imap.blocks_in_component(p, comp))
                .collect();
            let comp_counts = counts_of(&comp_tiles);
            let (comp_goals, comp_upgrades) =
                component_goal_shares(&counts, goals, upgrade_goals, &comp_counts);
            nodes.extend(build_tile_group(
                comp_tiles,
                comp_interp.into_iter().collect(),
                &comp_goals,
                &comp_upgrades,
                live,
                style,
            ));
        }
        return nodes;
    }

    if interpretations.len() == 1 {
        let mut view_node = Vec::new();
        for b in &interpretations[0] {
            view_node.push(Node::Block(b.clone()));
        }
        view_node.sort_by_key(|n| match n {
            Node::Block(b) => b.sort_key(),
            _ => (0, 0),
        });
        return view_node;
    }

    let clustering = match style {
        ViewStyle::Flat => (0..interpretations.len()).map(|i| vec![i]).collect(),
        ViewStyle::Refined => greedy_clustering(&interpretations, &imap),
    };
    let views = clustered_views(
        &interpretations,
        &clustering,
        &imap,
        &counts,
        goals,
        upgrade_goals,
        live,
        style,
    );

    let stats = shape_stats_with_live(&counts, goals, live);
    vec![Node::Group(Box::new(TileGroup {
        tiles,
        goals: goals.to_vec(),
        upgrade_goals: upgrade_goals.to_vec(),
        stats,
        views,
    }))]
}

/// Whether the merged cluster still factors into independent
/// sub-shapes; returns the component count when it does.
fn merged_component_count(
    interpretations: &[Vec<Block>],
    imap: &InstanceMap,
    a: &[usize],
    b: &[usize],
) -> Option<usize> {
    let members: Vec<&Vec<Block>> = a
        .iter()
        .chain(b.iter())
        .map(|&i| &interpretations[i])
        .collect();
    let n = imap.union_components(&members).len();
    (n > 1).then_some(n)
}

/// Greedily clusters interpretations of a fully entangled group.
/// Repeatedly merges the pair of clusters whose union keeps the
/// most factored-out components (ties: smaller merged cluster,
/// then lowest interpretation indices), until no merge leaves
/// more than one component. The result is one maximal clustering;
/// see `enumerate_clusterings` for all of them.
fn greedy_clustering(interpretations: &[Vec<Block>], imap: &InstanceMap) -> Vec<Vec<usize>> {
    let mut clusters: Vec<Vec<usize>> = (0..interpretations.len()).map(|i| vec![i]).collect();
    loop {
        let mut best: Option<(usize, usize, usize, usize)> = None;
        for i in 0..clusters.len() {
            for j in (i + 1)..clusters.len() {
                let Some(n_comps) =
                    merged_component_count(interpretations, imap, &clusters[i], &clusters[j])
                else {
                    continue;
                };
                let size = clusters[i].len() + clusters[j].len();
                let better = match best {
                    None => true,
                    Some((bn, bs, bi, bj)) => {
                        n_comps > bn
                            || (n_comps == bn && (size < bs || (size == bs && (i, j) < (bi, bj))))
                    }
                };
                if better {
                    best = Some((n_comps, size, i, j));
                }
            }
        }
        let Some((_, _, i, j)) = best else { break };
        let merged = clusters.remove(j);
        clusters[i].extend(merged);
        clusters[i].sort_unstable();
    }
    clusters.sort_by_key(|c| c[0]);
    clusters
}

/// Materializes a clustering of interpretations into views. A
/// singleton cluster renders as its flat block list; a larger
/// cluster factors out the components its members agree on and
/// recurses into each (producing nested groups where members
/// still disagree). A view's acceptance is the union of its
/// member interpretations' acceptances.
#[allow(clippy::too_many_arguments)]
fn clustered_views(
    interpretations: &[Vec<Block>],
    clustering: &[Vec<usize>],
    imap: &InstanceMap,
    counts: &[u8; 34],
    goals: &[(u8, u8)],
    upgrade_goals: &[(u8, u8)],
    live: &[u8; 34],
    style: ViewStyle,
) -> Vec<View> {
    let mut views = Vec::new();
    for cluster in clustering {
        let mut acc = BTreeSet::new();
        let mut served = BTreeSet::new();
        let mut served_upgrades = BTreeSet::new();
        for &m in cluster {
            let (exact, upgrades) =
                interpretation_goal_shares(&interpretations[m], counts, goals, upgrade_goals);
            // Acceptance advances the member toward shares it
            // serves without slack; a member serving only at
            // slack 1 shows its exact progress toward those
            // shares instead.
            let acc_shares = if exact.is_empty() { &upgrades } else { &exact };
            let (a, _) = interpretation_acceptance(&interpretations[m], counts, acc_shares, live);
            acc.extend(a);
            served.extend(exact);
            served_upgrades.extend(upgrades);
        }
        let acceptance: Vec<u8> = acc.into_iter().collect();
        let acceptance_count = weigh(&acceptance, live);
        let view_goals: Vec<(u8, u8)> = served.iter().copied().collect();
        let view_upgrades: Vec<(u8, u8)> = served_upgrades
            .into_iter()
            .filter(|s| !served.contains(s))
            .collect();

        let nodes = if cluster.len() == 1 {
            let mut nodes: Vec<Node> = interpretations[cluster[0]]
                .iter()
                .map(|b| Node::Block(b.clone()))
                .collect();
            nodes.sort_by_key(|n| match n {
                Node::Block(b) => b.sort_key(),
                _ => (0, 0),
            });
            nodes
        } else {
            let members: Vec<&Vec<Block>> = cluster.iter().map(|&i| &interpretations[i]).collect();
            let mut nodes = Vec::new();
            for comp in &imap.union_components(&members) {
                let comp_tiles = imap.component_tiles(comp);
                let comp_interp: BTreeSet<Vec<Block>> = members
                    .iter()
                    .map(|p| imap.blocks_in_component(p, comp))
                    .collect();
                let comp_counts = counts_of(&comp_tiles);
                let (comp_goals, comp_upgrades) =
                    component_goal_shares(counts, goals, upgrade_goals, &comp_counts);
                nodes.extend(build_tile_group(
                    comp_tiles,
                    comp_interp.into_iter().collect(),
                    &comp_goals,
                    &comp_upgrades,
                    live,
                    style,
                ));
            }
            nodes
        };
        views.push(View {
            nodes,
            goals: view_goals,
            upgrade_goals: view_upgrades,
            acceptance,
            acceptance_count,
        });
    }
    // Better views first: broader acceptance wins.
    views.sort_by(|a, b| b.acceptance_count.cmp(&a.acceptance_count));
    views
}

/// The interpretations of a flat multi-view group, recovered
/// from its views. Returns `None` if any view contains a nested
/// group (i.e. the group was already refined).
fn flat_interpretations(tg: &TileGroup) -> Option<Vec<Vec<Block>>> {
    tg.views
        .iter()
        .map(|v| {
            let mut blocks = Vec::with_capacity(v.nodes.len());
            for node in &v.nodes {
                match node {
                    Node::Block(b) => blocks.push(b.clone()),
                    Node::Class(tiles) => blocks.extend(tiles.iter().map(|&t| Block::Isolated(t))),
                    Node::Group(_) => return None,
                }
            }
            blocks.sort();
            Some(blocks)
        })
        .collect()
}

/// All maximal clusterings of a flat group's views. Each
/// clustering is a partition of view indices; every
/// non-singleton cluster still factors into more than one
/// independent component, and no two clusters can be merged
/// without collapsing to a single component. Several maximal
/// clusterings exist exactly when the tie the `Refined` style
/// breaks greedily is real, letting a client pick its own
/// winner via `apply_clustering`. Returns an empty list for
/// groups that are not flat multi-view groups.
///
/// This is deliberately a separate entry point so the (worst
/// case exponential) enumeration only runs when a client asks
/// for it.
pub fn enumerate_clusterings(tg: &TileGroup) -> Vec<Vec<Vec<usize>>> {
    let Some(interpretations) = flat_interpretations(tg) else {
        return vec![];
    };
    let k = interpretations.len();
    if !(2..=64).contains(&k) {
        return vec![];
    }
    let imap = InstanceMap::new(&tg.tiles);
    let mut enumerator = ClusteringEnumerator {
        interpretations: &interpretations,
        imap: &imap,
        valid_cache: HashMap::new(),
        results: Vec::new(),
    };
    enumerator.grow(0, &mut Vec::new());

    let mut results: Vec<Vec<Vec<usize>>> = enumerator
        .results
        .iter()
        .map(|clusters| {
            clusters
                .iter()
                .map(|&mask| (0..k).filter(|i| mask & (1 << i) != 0).collect())
                .collect()
        })
        .collect();
    results.sort();
    results
}

/// Enumerates every partition of interpretation indices into
/// valid clusters exactly once (elements are placed in index
/// order, so each partition has a unique construction path),
/// keeping the maximal ones. Cluster validity is downward
/// closed — removing a member never entangles a cluster that
/// factored — which makes the incremental validity check while
/// growing both sound and complete.
struct ClusteringEnumerator<'a> {
    interpretations: &'a [Vec<Block>],
    imap: &'a InstanceMap,
    valid_cache: HashMap<u64, bool>,
    results: Vec<Vec<u64>>,
}

impl ClusteringEnumerator<'_> {
    /// Whether this member set may form one cluster: singletons
    /// always, larger sets only if they still factor into more
    /// than one component.
    fn valid(&mut self, mask: u64) -> bool {
        if mask.count_ones() <= 1 {
            return true;
        }
        if let Some(&v) = self.valid_cache.get(&mask) {
            return v;
        }
        let members: Vec<&Vec<Block>> = (0..self.interpretations.len())
            .filter(|i| mask & (1 << i) != 0)
            .map(|i| &self.interpretations[i])
            .collect();
        let v = self.imap.union_components(&members).len() > 1;
        self.valid_cache.insert(mask, v);
        v
    }

    fn grow(&mut self, next: usize, clusters: &mut Vec<u64>) {
        if next == self.interpretations.len() {
            let mut maximal = true;
            'pairs: for i in 0..clusters.len() {
                for j in (i + 1)..clusters.len() {
                    if self.valid(clusters[i] | clusters[j]) {
                        maximal = false;
                        break 'pairs;
                    }
                }
            }
            if maximal {
                self.results.push(clusters.clone());
            }
            return;
        }
        let bit = 1_u64 << next;
        for idx in 0..clusters.len() {
            let grown = clusters[idx] | bit;
            if self.valid(grown) {
                clusters[idx] = grown;
                self.grow(next + 1, clusters);
                clusters[idx] &= !bit;
            }
        }
        clusters.push(bit);
        self.grow(next + 1, clusters);
        clusters.pop();
    }
}

/// Rebuilds a flat multi-view group's views according to a
/// caller-chosen `clustering` of its view indices (e.g. one of
/// `enumerate_clusterings`' results). Nested groups produced for
/// intra-cluster disagreements are built with `ViewStyle::Flat`
/// so the caller can keep applying its own clustering choices
/// level by level. `live` supplies remaining-copy weights for
/// acceptance counts (pass `4 - hand_count` per tile type, or
/// derive it from the group alone if no hand context exists).
/// Returns the group unchanged if it is not a flat multi-view
/// group.
pub fn apply_clustering(tg: &TileGroup, clustering: &[Vec<usize>], live: &[u8; 34]) -> TileGroup {
    let Some(interpretations) = flat_interpretations(tg) else {
        return tg.clone();
    };
    if interpretations.len() < 2 {
        return tg.clone();
    }
    let counts = counts_of(&tg.tiles);
    let imap = InstanceMap::new(&tg.tiles);
    let views = clustered_views(
        &interpretations,
        clustering,
        &imap,
        &counts,
        &tg.goals,
        &tg.upgrade_goals,
        live,
        ViewStyle::Flat,
    );
    TileGroup {
        tiles: tg.tiles.clone(),
        goals: tg.goals.clone(),
        upgrade_goals: tg.upgrade_goals.clone(),
        stats: tg.stats.clone(),
        views,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hand::hand;
    use crate::{must_tile, tu8};

    fn tile_names(tiles: &[u8]) -> Vec<String> {
        tiles.iter().map(|&i| must_tile!(i).to_string()).collect()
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
    fn a_block_is_read_off_its_tiles() {
        let block = |s: &str| Block::from_tiles(&tiles_of(&hand(s).unwrap()));
        assert_eq!(block("555m"), Some(Block::Kotsu(4)));
        assert_eq!(block("345m"), Some(Block::Shuntsu(2)));
        assert_eq!(block("55m"), Some(Block::Pair(4)));
        assert_eq!(block("46m"), Some(Block::Kanchan(3, 5)));
        assert_eq!(block("12m"), Some(Block::Penchan(0, 1)));
        assert_eq!(block("89m"), Some(Block::Penchan(7, 8)));
        assert_eq!(block("45m"), Some(Block::Ryanmen(3, 4)));
        assert_eq!(block("5m"), Some(Block::Isolated(4)));
        assert_eq!(block("4567m"), None);
        assert_eq!(block("334m"), None);
        assert_eq!(block("16m"), None);
        assert_eq!(block("12z"), None);
        assert_eq!(block("9m1p"), None);
        assert_eq!(block("8m1p"), None);
        assert_eq!(block("123z"), None);
    }

    #[test]
    fn combined_ryanmen_run_has_two_views_and_union_acceptance() {
        let tiles = hand("23456m").unwrap();
        let root = analyze_hand(&tiles, 2, 0);
        assert_eq!(
            root.views.len(),
            2,
            "23456m should have two interpretations"
        );
        assert_eq!(root.stats.distance, 1);
        // The combined shape accepts 1m, 4m and 7m...
        assert_eq!(root.stats.acceptance, tu8![1m, 4m, 7m]);
        // ...while each committed interpretation accepts only two
        // of them.
        for view in &root.views {
            assert_eq!(view.acceptance.len(), 2);
            assert!(
                view.acceptance
                    .iter()
                    .all(|t| root.stats.acceptance.contains(t))
            );
        }
    }

    #[test]
    fn cross_suit_pair_ambiguity_is_visible_in_acceptance() {
        // 45666p77z at goal (2, 1): the second mentsu can come
        // from 45p (draw 3p/6p) or by promoting either pair to a
        // kotsu (draw 6p/7z), keeping the other as the pair.
        let tiles = hand("45666p77z").unwrap();
        let root = analyze_hand(&tiles, 2, 1);
        assert_eq!(root.stats.distance, 1);
        assert_eq!(
            tile_names(&root.stats.acceptance),
            vec!["3p", "6p", "C"],
            "fixed cost model must keep the 456p+66p+77z interpretation"
        );
    }

    #[test]
    fn structural_split() {
        let tiles = hand("123789m").unwrap();
        let root = analyze_hand(&tiles, 2, 0);
        assert_eq!(root.views[0].nodes.len(), 2);
        assert_eq!(root.stats.distance, 0);
        assert!(root.stats.acceptance.is_empty());
    }

    #[test]
    fn plans_enumerate_joint_goal_splits() {
        // 34789m77p2355779s at (4, 1), dist 3. The root children
        // are 34m, [789m], 77p and 2355779s; their goal shares
        // are entangled: e.g. 77p taking the pair forces the
        // souzu block into a pure-mentsu share.
        let tiles = hand("34789m77p2355779s").unwrap();
        let root = analyze_hand(&tiles, 4, 1);
        assert_eq!(root.stats.distance, 3);
        let plans = enumerate_plans(&root.views[0].nodes, &root.goals);
        let mut shares: Vec<Vec<(u8, u8)>> = plans.iter().map(|p| p.shares.clone()).collect();
        shares.sort();
        assert_eq!(
            shares,
            vec![
                // 34m, 789m, 77p, 2355779s
                vec![(0, 0), (1, 0), (0, 1), (3, 0)],
                vec![(0, 0), (1, 0), (1, 0), (2, 1)],
                vec![(1, 0), (1, 0), (0, 0), (2, 1)],
                vec![(1, 0), (1, 0), (0, 1), (2, 0)],
                vec![(1, 0), (1, 0), (1, 0), (1, 1)],
            ]
        );
        for p in &plans {
            assert_eq!(p.goal, (4, 1));
            assert_eq!(p.dists.iter().sum::<u8>(), 3);
            // Committed acceptance advances the plan, so it must
            // be a nonempty subset of the group's acceptance.
            assert!(!p.acceptance.is_empty());
            assert!(
                p.acceptance
                    .iter()
                    .all(|t| root.stats.acceptance.contains(t))
            );
        }
        // Plans come likeliest-to-complete first within a goal.
        let mut scorer = PlanScorer::new(&Draws::for_hand(&tiles, DEFAULT_PLAN_HORIZON));
        let scores: Vec<f64> = plans
            .iter()
            .map(|p| scorer.completion(&root.views[0].nodes, p))
            .collect();
        assert!(scores.windows(2).all(|w| w[0] >= w[1]), "{scores:?}");
    }

    #[test]
    fn wide_concentrated_cell_outranks_a_balanced_split() {
        // 24m667p249s11267z at (4, 1). Two plans tie on
        // acceptance: one asks 667p alone for two mentsu (three
        // draws, but wide at every step), the other spreads the
        // same deficit across 667p and the lone 9s. Completion
        // prefers the concentrated one, reversing the balance
        // key it replaced.
        let tiles = hand("24m667p249s11267z").unwrap();
        let root = analyze_hand_styled(&tiles, 4, 1, ViewStyle::Refined);
        let plans = enumerate_plans(&root.views[0].nodes, &root.goals);
        let lead = plans
            .iter()
            .find(|p| p.goal != (0, 0))
            .expect("the hand has plans");
        // The leading plan concentrates the whole deficit in one
        // cell...
        assert_eq!(lead.dists.iter().max(), Some(&3));
        // ...over an equally wide plan that spreads it.
        assert!(
            plans.iter().any(|p| p.goal == lead.goal
                && p.acceptance_count == lead.acceptance_count
                && p.dists.iter().max() < Some(&3)),
            "no equally wide balanced plan to outrank"
        );
    }

    #[test]
    fn component_goal_shares_allow_pair_or_mentsu_only() {
        // 2344556m123p789s1z at goal (4, 1) is tenpai, waiting
        // on 2m/5m (22m+345m+456m or 234m+456m+55m) or 1z (pair
        // from the honor). The manzu component may deliver just
        // its two mentsu or the pair as well, so it has both
        // (2, 0) and (2, 1) as valid goal shares.
        let tiles = hand("2344556m123p789s1z").unwrap();
        let root = analyze_hand(&tiles, 4, 1);
        assert_eq!(root.stats.distance, 1);
        assert_eq!(tile_names(&root.stats.acceptance), vec!["2m", "5m", "E"]);

        let manzu_group = root.views[0]
            .nodes
            .iter()
            .filter_map(|n| match n {
                Node::Group(tg) => Some(tg),
                _ => None,
            })
            .find(|tg| tg.tiles.contains(&tu8!(5m)))
            .expect("manzu ambiguity should form a group");
        assert_eq!(manzu_group.goals, vec![(2, 0), (2, 1)]);
        assert_eq!(tile_names(&manzu_group.stats.acceptance), vec!["2m", "5m"]);
    }

    #[test]
    fn component_goal_shares_skip_splits_counting_a_fifth_copy() {
        // 1111p at goal (1, 1) is 2 away (111p plus a pair from
        // nothing, or 11p plus 23p). Cut 111p | 1p, the 1p alone
        // reads 1 from a pair that needs a fifth 1p, so 111p's
        // mentsu share (1, 0) sums to 1, under the parent: no
        // plan can read that split, so it is no share at all.
        let parent = hand("1111p").unwrap();
        let comp = hand("111p").unwrap();
        assert_eq!(shape_distance(&parent, 1, 1), 2);
        assert_eq!(
            component_goal_shares(&parent, &[(1, 1)], &[(1, 1)], &comp),
            (vec![(0, 1), (1, 1)], vec![])
        );
    }

    #[test]
    fn nested_group_gets_goal_share_from_context() {
        // 3456778m at goal (2, 1): 345m is a settled mentsu and
        // 6778m must supply one mentsu plus the pair.
        let tiles = hand("3456778m").unwrap();
        let root = analyze_hand(&tiles, 2, 1);
        assert_eq!(root.stats.distance, 1);
        assert_eq!(tile_names(&root.stats.acceptance), vec!["7m"]);

        let sub = root.views[0]
            .nodes
            .iter()
            .find_map(|n| match n {
                Node::Group(tg) => Some(tg),
                _ => None,
            })
            .expect("6778m should form a nested group");
        assert_eq!(sub.goals, vec![(1, 1)]);
        assert_eq!(sub.stats.distance, 1);
        assert_eq!(tile_names(&sub.stats.acceptance), vec!["7m"]);
        assert_eq!(sub.views.len(), 2);
    }

    #[test]
    fn second_order_improvement_tiles() {
        // A lone kanchan 46m accepts only 5m, but drawing 3m or
        // 7m upgrades it into a two-sided complex shape, so those
        // count as improvements.
        let counts = hand("46m").unwrap();
        let stats = shape_stats(&counts, &[(1, 0)]);
        assert_eq!(stats.distance, 1);
        assert_eq!(tile_names(&stats.acceptance), vec!["5m"]);
        assert!(stats.improvements.contains(&tu8!(3m)));
        assert!(stats.improvements.contains(&tu8!(7m)));
    }

    #[test]
    fn ryanmen_beats_kanchan_on_acceptance() {
        let kanchan = shape_stats(&hand("46m").unwrap(), &[(1, 0)]);
        let ryanmen = shape_stats(&hand("45m").unwrap(), &[(1, 0)]);
        assert!(ryanmen.acceptance_count > kanchan.acceptance_count);
    }

    #[test]
    fn views_are_sorted_by_acceptance() {
        let tiles = hand("23456m").unwrap();
        let root = analyze_hand(&tiles, 2, 0);
        for pair in root.views.windows(2) {
            assert!(pair[0].acceptance_count >= pair[1].acceptance_count);
        }
    }

    #[test]
    fn jihai_only_shapes() {
        let tiles = hand("1122z").unwrap();
        let root = analyze_hand(&tiles, 1, 1);
        assert_eq!(root.stats.distance, 1);
        assert_eq!(tile_names(&root.stats.acceptance), vec!["E", "S"]);
    }

    #[test]
    fn block_upgrades_use_global_indices() {
        let ukeire = Block::Ryanmen(tu8!(4p), tu8!(5p)).ukeire();
        assert!(ukeire.contains(&tu8!(3p)));
        assert!(ukeire.contains(&tu8!(6p)));
        let ukeire = Block::Isolated(tu8!(E)).ukeire();
        assert_eq!(ukeire.into_iter().collect::<Vec<_>>(), tu8![E,]);
    }

    #[test]
    fn refined_views_factor_common_blocks() {
        // 2344556m at (2, 1) has three interpretations; two of
        // them share [234m] and only disagree about 4556m, so
        // refinement folds them into one view with a nested
        // group, while the third ((2m)[345m][456m]) overlaps
        // both and stays flat.
        let tiles = hand("2344556m").unwrap();
        let root = analyze_hand_styled(&tiles, 2, 1, ViewStyle::Refined);
        assert_eq!(root.views.len(), 2);

        let clustered = root
            .views
            .iter()
            .find(|v| v.nodes.iter().any(|n| matches!(n, Node::Group(_))))
            .expect("one refined view should contain a nested group");
        assert!(
            clustered
                .nodes
                .iter()
                .any(|n| matches!(n, Node::Block(Block::Shuntsu(t)) if *t == tu8!(2m))),
            "the shared [234m] block should be factored out"
        );
        let sub = clustered
            .nodes
            .iter()
            .find_map(|n| match n {
                Node::Group(tg) => Some(tg),
                _ => None,
            })
            .unwrap();
        assert_eq!(counts_of(&sub.tiles), counts_of(&hand_tiles("4556m")));
        assert_eq!(sub.views.len(), 2);

        // Flat mode still exposes one view per interpretation.
        let flat = analyze_hand_styled(&tiles, 2, 1, ViewStyle::Flat);
        assert_eq!(flat.views.len(), 3);

        // Refinement re-arranges presentation only: the union of
        // view acceptances must not change.
        let acc_union = |tg: &TileGroup| {
            let mut set = BTreeSet::new();
            for v in &tg.views {
                set.extend(v.acceptance.iter().copied());
            }
            set
        };
        assert_eq!(acc_union(&root), acc_union(&flat));
        assert_eq!(root.stats, flat.stats);
    }

    #[test]
    fn refined_views_still_partition_tiles() {
        for (hand_str, mg, pg) in [
            ("1112345678999m", 4, 1),
            ("2344556m123p789s1z", 4, 1),
            ("2245667m789p11s", 4, 0),
            ("11223344556677m", 4, 1),
        ] {
            let tiles = hand(hand_str).unwrap();
            let root = analyze_hand_styled(&tiles, mg, pg, ViewStyle::Refined);
            assert_views_partition(&root);
        }
    }

    #[test]
    fn refined_nine_gates_is_compact() {
        let tiles = hand("1112345678999m").unwrap();
        let flat = analyze_hand_styled(&tiles, 4, 1, ViewStyle::Flat);
        let refined = analyze_hand_styled(&tiles, 4, 1, ViewStyle::Refined);
        assert!(flat.views.len() >= 10);
        assert!(
            refined.views.len() < flat.views.len(),
            "refinement should compress {} flat views, got {}",
            flat.views.len(),
            refined.views.len()
        );
        assert!(
            refined
                .views
                .iter()
                .any(|v| v.nodes.iter().any(|n| matches!(n, Node::Group(_))))
        );
    }

    #[test]
    fn enumerate_and_apply_clusterings() {
        // 2344556m at (2, 1): the only mergeable pair is the two
        // interpretations sharing [234m], so exactly one maximal
        // clustering exists, and applying it reproduces the
        // Refined tree.
        let tiles = hand("2344556m").unwrap();
        let flat = analyze_hand_styled(&tiles, 2, 1, ViewStyle::Flat);
        let clusterings = enumerate_clusterings(&flat);
        assert_eq!(clusterings.len(), 1);
        let clustering = &clusterings[0];
        assert_eq!(clustering.len(), 2);
        assert!(clustering.iter().any(|c| c.len() == 2));

        let live = live_counts(&counts_of(&flat.tiles));
        let refined = apply_clustering(&flat, clustering, &live);
        assert_eq!(
            refined,
            analyze_hand_styled(&tiles, 2, 1, ViewStyle::Refined)
        );

        // Nine gates has genuinely ambiguous clusterings — that
        // is the tie the greedy heuristic breaks.
        let tiles = hand("1112345678999m").unwrap();
        let flat = analyze_hand_styled(&tiles, 4, 1, ViewStyle::Flat);
        let clusterings = enumerate_clusterings(&flat);
        assert!(
            clusterings.len() > 1,
            "expected multiple maximal clusterings, got {}",
            clusterings.len()
        );
        for clustering in &clusterings {
            let mut indices: Vec<usize> = clustering.iter().flatten().copied().collect();
            indices.sort_unstable();
            assert_eq!(indices, (0..flat.views.len()).collect::<Vec<_>>());
            let refined = apply_clustering(&flat, clustering, &live);
            assert_views_partition(&refined);
        }
    }

    #[test]
    fn slack_interpretations_entangle_flexible_runs() {
        let tiles = hand("3478p344567899s").unwrap();
        // Exactly one shanten-optimal reading exists, so without
        // slack the souzu freezes into fixed blocks.
        let exact = analyze_hand_slack(&tiles, 4, 1, ViewStyle::Refined, 0);
        assert_eq!(exact.views.len(), 1);
        assert!(
            exact.views[0]
                .nodes
                .iter()
                .all(|n| matches!(n, Node::Block(_)))
        );

        // With slack the near-optimal readings re-entangle the
        // run into a group carrying upgrade shares: three mentsu
        // (with or without the pair) at one extra tile.
        let root = analyze_hand_slack(&tiles, 4, 1, ViewStyle::Refined, 1);
        let souzu = root.views[0]
            .nodes
            .iter()
            .find_map(|n| match n {
                Node::Group(tg) if tg.tiles.len() == 9 => Some(tg),
                _ => None,
            })
            .expect("souzu run should form a group");
        assert_eq!(souzu.goals, vec![(2, 1)]);
        assert!(souzu.upgrade_goals.contains(&(3, 0)));
        assert!(souzu.upgrade_goals.contains(&(3, 1)));
        assert!(!souzu.upgrade_goals.contains(&(0, 0)));
    }

    #[test]
    fn slack_plans_explain_improvements() {
        let tiles = hand("3478p344567899s").unwrap();
        let root = analyze_hand_slack(&tiles, 4, 1, ViewStyle::Refined, 1);
        let lists: Vec<&[Node]> = root.views.iter().map(|v| v.nodes.as_slice()).collect();
        let draws = Draws::for_hand(&tiles, DEFAULT_PLAN_HORIZON);
        let per_view = enumerate_plans_multi(&lists, &root.goals, &draws, 1);

        let imp: BTreeSet<u8> = root.stats.improvements.iter().copied().collect();
        let exact_acc: BTreeSet<u8> = per_view
            .iter()
            .flatten()
            .filter(|p| p.slack == 0)
            .flat_map(|p| p.acceptance.iter().copied())
            .collect();

        let mut promotion_union = BTreeSet::new();
        let mut slack_plans = 0;
        for plan in per_view.iter().flatten() {
            if plan.slack == 0 {
                assert!(plan.promotions.is_empty());
                assert_eq!(plan.dists.iter().sum::<u8>(), root.stats.distance);
                continue;
            }
            slack_plans += 1;
            assert_eq!(plan.slack, 1);
            assert_eq!(plan.dists.iter().sum::<u8>(), root.stats.distance + 1);
            // Every promotion is an improvement tile no exact
            // plan accepts.
            assert!(!plan.promotions.is_empty());
            for t in &plan.promotions {
                assert!(imp.contains(t), "promotion {t} is not an improvement");
                assert!(!exact_acc.contains(t), "promotion {t} already accepted");
            }
            promotion_union.extend(plan.promotions.iter().copied());
        }
        assert!(slack_plans > 0, "expected upside plans to survive");
        // Greedy coverage: each kept slack plan earned at least
        // one promotion tile of its own.
        assert!(promotion_union.len() >= slack_plans);
    }

    #[test]
    fn slack_views_still_partition_tiles() {
        for (hand_str, mg, pg) in [
            ("3478p344567899s", 4, 1),
            ("3478p1344567899s", 4, 1),
            ("34789m77p2355779s", 4, 1),
            ("1112345678999m", 4, 1),
        ] {
            let tiles = hand(hand_str).unwrap();
            let root = analyze_hand_slack(&tiles, mg, pg, ViewStyle::Refined, 1);
            assert_views_partition(&root);
        }
    }

    #[test]
    fn enumerate_clusterings_is_lazy_and_safe_on_refined_groups() {
        let tiles = hand("2344556m").unwrap();
        let refined = analyze_hand_styled(&tiles, 2, 1, ViewStyle::Refined);
        // A refined group contains nested groups, so it is not a
        // valid enumeration target.
        assert!(enumerate_clusterings(&refined).is_empty());
    }

    fn hand_tiles(hand_str: &str) -> Vec<u8> {
        let counts = hand(hand_str).unwrap();
        let mut tiles = Vec::new();
        for (t, &c) in counts.iter().enumerate() {
            for _ in 0..c {
                tiles.push(t as u8);
            }
        }
        tiles
    }

    fn assert_views_partition(tg: &TileGroup) {
        for view in &tg.views {
            let mut got: Vec<u8> = Vec::new();
            for node in &view.nodes {
                match node {
                    Node::Block(b) => got.extend(b.tiles()),
                    Node::Class(tiles) => got.extend(tiles),
                    Node::Group(sub) => {
                        got.extend(sub.tiles.iter().copied());
                        assert_views_partition(sub);
                    }
                }
            }
            got.sort_unstable();
            let mut want = tg.tiles.clone();
            want.sort_unstable();
            assert_eq!(got, want);
        }
    }

    #[test]
    fn views_partition_group_tiles() {
        let tiles = hand("2344556m123p789s1z").unwrap();
        let root = analyze_hand(&tiles, 4, 1);
        fn check(tg: &TileGroup) {
            for view in &tg.views {
                let mut got: Vec<u8> = Vec::new();
                for node in &view.nodes {
                    match node {
                        Node::Block(b) => got.extend(b.tiles()),
                        Node::Class(tiles) => got.extend(tiles),
                        Node::Group(sub) => {
                            got.extend(sub.tiles.iter().copied());
                            check(sub);
                        }
                    }
                }
                got.sort_unstable();
                let mut want = tg.tiles.clone();
                want.sort_unstable();
                assert_eq!(got, want);
            }
        }
        check(&root);
    }

    /// The odds of `cells` (tiles, share) of `hand` completing
    /// together on turn 6, with room for every tile they keep: the
    /// closed forms these check are about how cells share the
    /// draws, and 135m79p, five tiles, would otherwise throw one
    /// of them before it draws.
    fn joint_odds(hand_str: &str, cells: &[(&[u8], (u8, u8))]) -> f64 {
        let draws = with_room(Draws::for_hand(&hand(hand_str).unwrap(), draws_left(6)));
        let mut scorer = PlanScorer::new(&draws);
        let mut plain = vec![PlainShape; cells.len()];
        let mut cells: Vec<ShapedCell<'_>> = cells
            .iter()
            .zip(&mut plain)
            .map(|(&(tiles, share), shape)| ShapedCell {
                id: ShapeId::Plain,
                shape,
                counts: counts_of(tiles),
                share,
            })
            .collect();
        scorer.joint(&mut cells)
    }

    /// `n` choose `k`, exactly.
    fn binom(n: u64, k: u64) -> f64 {
        (0..k).fold(1., |acc, i| acc * (n - i) as f64 / (i + 1) as f64)
    }

    #[test]
    fn cells_that_share_no_tile_complete_by_inclusion_exclusion() {
        // 135m wants 2m or 4m (eight copies), 79p a 7p or 9p for
        // its pair (six): both in twelve draws from 131 tiles.
        let odds = joint_odds(
            "135m79p",
            &[(&tu8![1m, 3m, 5m], (1, 0)), (&tu8![7p, 9p], (0, 1))],
        );
        let miss = |copies: u64| binom(131 - copies, 12) / binom(131, 12);
        let expected = 1. - miss(8) - miss(6) + miss(14);
        assert!((expected - 0.232_955).abs() < 1e-6, "{expected}");
        assert!((odds - expected).abs() < 1e-9, "{odds}");
    }

    #[test]
    fn cells_waiting_on_the_same_tile_share_its_copies() {
        // In 22m6688p79s, (68p) (68p) both wait on the four 7p: two
        // of them in twelve draws from 128.
        let both = joint_odds(
            "22m6688p79s",
            &[(&tu8![6p, 8p], (1, 0)), (&tu8![6p, 8p], (1, 0))],
        );
        let expected: f64 = (2..=4)
            .map(|k| binom(4, k) * binom(124, 12 - k) / binom(128, 12))
            .sum();
        assert!((expected - 0.043_704).abs() < 1e-6, "{expected}");
        assert!((both - expected).abs() < 1e-9, "{both}");
        // (66p) (88p) want one of the two 6p and one of the two 8p.
        let pairs = joint_odds(
            "22m6688p79s",
            &[(&tu8![6p, 6p], (1, 0)), (&tu8![8p, 8p], (1, 0))],
        );
        let miss = |copies: u64| binom(128 - copies, 12) / binom(128, 12);
        let expected = 1. - miss(2) - miss(2) + miss(4);
        assert!((expected - 0.029_949).abs() < 1e-6, "{expected}");
        assert!((pairs - expected).abs() < 1e-9, "{pairs}");
    }

    #[test]
    fn a_plan_of_one_open_cell_has_that_cells_odds() {
        let tiles = hand("12345678m99m11p5s").unwrap();
        let root = analyze_hand(&tiles, 4, 1);
        let draws = Draws::for_hand(&tiles, draws_left(6));
        let mut scorer = PlanScorer::new(&draws);
        let mut seen = 0;
        for view in &root.views {
            for plan in enumerate_plans_with_live(&view.nodes, &root.goals, &draws.live) {
                let open: Vec<usize> = (0..plan.dists.len())
                    .filter(|&i| plan.dists[i] > 0)
                    .collect();
                let &[at] = open.as_slice() else {
                    continue;
                };
                let cell = scorer.odds(&view.nodes[at].counts(), plan.shares[at]);
                assert_eq!(
                    scorer.completion(&view.nodes, &plan).to_bits(),
                    cell.to_bits()
                );
                seen += 1;
            }
        }
        assert!(seen > 0);
    }

    /// Calls `f` on every exact plan of the tree of `tg`, nested
    /// ones included, as the plan view lists them.
    fn each_plan(
        tg: &TileGroup,
        committed: Option<(u8, u8)>,
        tree: crate::algo::plan_view::TreeOpts,
        f: &mut impl FnMut(&[Node], &Plan),
    ) {
        let views = tree.plan_views(tg, committed);
        let goals = committed.map_or_else(|| tg.goals.clone(), |s| vec![s]);
        for (view, list) in views.iter().zip(tree.plans(&views, &goals)) {
            for plan in list.iter().filter(|p| p.goal != (0, 0)) {
                f(&view.nodes, plan);
                let row = crate::algo::value::Row::new(&view.nodes, plan, tree);
                for sub in row.subtrees(&crate::algo::value::Outside::default(), None) {
                    each_plan(sub.group, Some(sub.share), row.below, f);
                }
            }
        }
    }

    /// The plan tree of `hand_str` as the plan view reads it on
    /// `turn`.
    fn plan_tree(hand_str: &str, turn: u8) -> (TileGroup, crate::algo::plan_view::TreeOpts) {
        let tiles = hand(hand_str).unwrap();
        let (mg, pg) = hand_goal(&tiles, None, None).unwrap();
        let root = analyze_hand_slack(&tiles, mg, pg, ViewStyle::Refined, 0);
        let draws = Draws::for_hand(&tiles, draws_left(turn));
        (root, crate::algo::plan_view::TreeOpts::new(draws, false, 0))
    }

    #[test]
    fn the_split_reads_at_most_a_little_above_the_whole_joint() {
        // The split hands a tile two cells want to the one better
        // off given the draws its pool will still receive, which
        // the whole joint recursion cannot see; nothing else
        // differs. So it is never lower, and only a little higher.
        let mut worst: f64 = 1.;
        for hand_str in [
            "135m79p",
            "22m6688p79s",
            "12345678m99m11p5s",
            "679m35678p99s235z",
            "133788m7899p12s17z",
            "34789m77p2355779s",
            "345m345p34s678p99s",
            "23445m234p33667s",
            "1345678m2456p9s11z",
            "3m123456p2278s11z",
            "123m789m123p99p35s",
            "12345m79m234p55s3p",
            "23456m345p11234s7z",
        ] {
            for turn in [6, 12] {
                let (root, tree) = plan_tree(hand_str, turn);
                let d = tree.draws;
                let mut scorer = PlanScorer::new(&d);
                each_plan(&root, None, tree, &mut |nodes, plan| {
                    let split = scorer.completion(nodes, plan);
                    let whole = scorer.whole_joint(nodes, plan);
                    assert!(
                        split >= whole * (1. - 1e-9),
                        "{hand_str}: {split} < {whole}"
                    );
                    if whole > 0. {
                        worst = worst.max(split / whole);
                    }
                });
            }
        }
        assert!((1.001..=1.015).contains(&worst), "{worst}");
    }

    #[test]
    fn scoring_the_widest_tree_stays_cheap() {
        // 2566m159p17s2346z has the most plans in the corpus;
        // scoring all of them, on turn 1, is the worst case for
        // the split's components. Counted in recursion states, so
        // the pin does not depend on the machine.
        let (root, tree) = plan_tree("2566m159p17s2346z", 1);
        let d = tree.draws;
        let mut scorer = PlanScorer::new(&d);
        let before = scorer.work();
        let mut plans = 0;
        each_plan(&root, None, tree, &mut |nodes, plan| {
            scorer.completion(nodes, plan);
            plans += 1;
        });
        let work = scorer.work() - before;
        assert!(plans > 1000, "{plans}");
        // 14,824 states for 4,290 plans when this was written.
        assert!(work < 20_000, "{plans} plans, {work} states");
    }

    #[test]
    fn a_four_copy_wait_reads_four_whatever_the_draws_left() {
        // 13m waits on the four 2m. The wait-width inverts the
        // same shrinking wall the odds are drawn from, so it is
        // calibrated at every horizon, not only at one.
        let tehai = hand("13m456p789s11z").unwrap();
        let draws = Draws::for_hand(&tehai, 0);
        let counts = counts_of(&tu8![1m, 3m]);
        for turn in [1, 6, 12] {
            let draws = Draws {
                horizon: draws_left(turn),
                ..draws
            };
            let wait = cell_wait_equivalent(&counts, (1, 0), &draws);
            assert!((wait - 4.).abs() < 1e-6, "turn {turn}: {wait}");
        }
    }

    #[test]
    fn a_spare_taatsu_can_be_the_pair() {
        // One draw pairs either tile of a taatsu, the same as a
        // lone tile; the tally used to charge it as a pair from
        // nothing.
        assert_eq!(block_tally_cost(0, 0, 1, 0, 0, 1), 1);
        // Three mentsu, two taatsu: one taatsu seeds the fourth
        // mentsu and the other the pair.
        assert_eq!(block_tally_cost(3, 0, 2, 0, 4, 1), 2);
        // A taatsu the mentsu need is not taken for the pair.
        assert_eq!(block_tally_cost(2, 0, 2, 1, 4, 1), 3);
        let pairs_on: Vec<u8> = Block::Kanchan(tu8!(4m), tu8!(6m))
            .upgrades()
            .iter()
            .filter(|u| u.dp == 1)
            .map(|u| u.tile)
            .collect();
        assert_eq!(pairs_on, tu8![4m, 6m]);

        // So beside a complete hand, a taatsu's own view serves
        // the pair, accepting both of its tiles.
        let root = analyze_hand(&hand("334455m2367p789s").unwrap(), 4, 1);
        let taatsu = root.views[0]
            .nodes
            .iter()
            .find_map(|n| match n {
                Node::Group(tg) if tg.tiles == tu8![2p, 3p] => Some(tg),
                _ => None,
            })
            .expect("23p should form a group");
        let whole = taatsu
            .views
            .iter()
            .find(|v| v.nodes.len() == 1)
            .expect("23p read whole");
        assert!(whole.goals.contains(&(0, 1)));
        assert!(whole.acceptance.contains(&tu8!(2p)) && whole.acceptance.contains(&tu8!(3p)));
    }

    #[test]
    fn plans_that_cannot_complete_are_scored_over_the_draws_they_owe() {
        // With one draw left, or none, no plan of 135m79p can
        // complete. Each is scored on the chance that every draw
        // it owes advances it, which keeps the order the draws
        // left would give it: two one-tile cells wanting eight
        // and six copies, then one wanting a 2m-or-4m and an 8p,
        // then one cell two draws out.
        let tiles = hand("135m79p").unwrap();
        let root = analyze_hand(&tiles, 1, 1);
        let lists: Vec<&[Node]> = root.views.iter().map(|v| v.nodes.as_slice()).collect();
        // With room for every tile the plans keep: held, the hand
        // of five throws before it draws, which costs the leader one
        // of its spares and puts the plan that cuts 79p first.
        let order = |turn: u8| -> Vec<(Vec<(u8, u8)>, f64)> {
            let draws = with_room(Draws::for_hand(&tiles, draws_left(turn)));
            let mut scorer = PlanScorer::new(&draws);
            let mut scored: Vec<(Vec<(u8, u8)>, f64)> = Vec::new();
            for (nodes, plans) in
                lists
                    .iter()
                    .zip(enumerate_plans_multi(&lists, &root.goals, &draws, 0))
            {
                for plan in plans.iter().filter(|p| p.goal != (0, 0)) {
                    scored.push((plan.shares.clone(), scorer.completion(nodes, plan)));
                }
            }
            scored.sort_by(|a, b| b.1.total_cmp(&a.1));
            scored
        };
        assert_eq!(draws_left(18), 0);
        let late = order(17);
        assert_eq!(late.len(), 3, "{late:?}");
        assert_eq!(
            late.iter().map(|(s, _)| s.clone()).collect::<Vec<_>>(),
            order(6).iter().map(|(s, _)| s.clone()).collect::<Vec<_>>()
        );
        assert_eq!(late, order(18));
        // Held, the hand of five throws before it draws: the leader
        // gives up a spare, and the plan that cuts 79p, whose throws
        // cost nothing, leads instead, on every turn.
        let held = |turn: u8| -> Vec<(u8, u8)> {
            let draws = Draws::for_hand(&tiles, draws_left(turn));
            let mut scorer = PlanScorer::new(&draws);
            let mut best: Option<(f64, Vec<(u8, u8)>)> = None;
            for (nodes, plans) in
                lists
                    .iter()
                    .zip(enumerate_plans_multi(&lists, &root.goals, &draws, 0))
            {
                for plan in plans.iter().filter(|p| p.goal != (0, 0)) {
                    let odds = scorer.completion(nodes, plan);
                    if best.as_ref().is_none_or(|(b, _)| odds > *b) {
                        best = Some((odds, plan.shares.clone()));
                    }
                }
            }
            best.unwrap().1
        };
        assert!(!late[0].0.contains(&(0, 0)), "{late:?}");
        assert_eq!(held(6), vec![(1, 1), (0, 0)]);
        assert_eq!(held(17), held(6));
        // The leader owes two tiles, one of eight copies and one of
        // six, in either order, from 131.
        let both = 2. * 8. * 6. / (131. * 130.);
        assert!((late[0].1 - both).abs() < 1e-12, "{late:?}");
    }

    #[test]
    fn no_block_is_built_from_nothing() {
        // With slack, 334455m could hand one [345m] a mentsu and a
        // pair, the pair from two draws of a tile the hand lacks:
        // every tile is then "acceptance", no cell can show the
        // pair, and the rows differ only in which [345m] it was.
        // A block takes at most one block of a share, and a group
        // a share only some reading of it seeds.
        fn check(tg: &TileGroup, live: &[u8; 34]) {
            let lists: Vec<&[Node]> = tg.views.iter().map(|v| v.nodes.as_slice()).collect();
            let goals: Vec<(u8, u8)> = tg.goals.iter().chain(&tg.upgrade_goals).copied().collect();
            let per_view = enumerate_plans_multi(
                &lists,
                &goals,
                &Draws::of_wall(live, DEFAULT_PLAN_HORIZON),
                1,
            );
            for (nodes, plans) in lists.iter().zip(&per_view) {
                for plan in plans {
                    for (node, &(m, p)) in nodes.iter().zip(&plan.shares) {
                        if let Node::Block(b) = node {
                            assert!(m + p <= 1, "{b:?} took {:?}", (m, p));
                        }
                    }
                }
            }
            for v in &tg.views {
                for n in &v.nodes {
                    if let Node::Group(sub) = n {
                        check(sub, live);
                    }
                }
            }
        }
        let tiles = hand("334455m2367p789s").unwrap();
        check(
            &analyze_hand_slack(&tiles, 4, 1, ViewStyle::Refined, 1),
            &live_counts(&tiles),
        );

        // A shape with fewer tiles than its goal has blocks cannot
        // seed them all and still has its plan: a yaku that keeps
        // one tile of the hand reads it toward the whole goal.
        let plans = enumerate_plans(&[Node::Block(Block::Isolated(tu8!(3m)))], &[(4, 1)]);
        assert_eq!(plans.len(), 1);
    }

    #[test]
    fn four_copies_of_a_tile_are_not_two_pairs_worth_of_kotsu() {
        // 1111 2222m tallies as four pairs, and the tally
        // charges one draw to turn each into a kotsu — six
        // copies of a tile that has four. The claim came back
        // under the exact distance, and the subtraction that
        // assumed it never could underflowed.
        //
        // The hand itself is unremarkable: 111m, 123m and 22m
        // is one draw away, on any of the four 3m.
        let tiles = hand("11112222m").unwrap();
        let root = analyze_hand(&tiles, 2, 1);
        assert_eq!(root.stats.distance, 1);
        assert_eq!(root.stats.acceptance, vec![2]);

        // And the 14-tile version is simply four runs and a
        // pair, which it had been crashing on rather than
        // saying.
        let tiles = hand("11112222333344m").unwrap();
        assert_eq!(analyze_hand(&tiles, 4, 1).stats.distance, 0);
    }

    /// The draws of `hand_str` on `turn` with room for every tile
    /// the cells keep: the scorer as it was before the hand held
    /// its size.
    fn with_room(draws: Draws) -> Draws {
        Draws {
            held: u8::MAX,
            ..draws
        }
    }

    #[test]
    fn a_spare_honour_costs_its_wait_once_the_hand_is_full() {
        // 123p456p789p45m12z has one plan, (45m) [123p][456p][789p]
        // 12z→1p:1, and no tile to cut: its first kept tile puts out
        // a tile. If an honour pairs first, the other honour goes
        // for nothing and 36m×8 is the wait; if 36m comes first, an
        // honour goes and the other's three copies are. Searched
        // here on those copies alone, with none of the scorer's
        // machinery: 123 tiles unseen, the wall shrinking by one
        // with each draw.
        fn held(draws: u8) -> f64 {
            // (honour paired, 36m in) as the state.
            fn go(paired: bool, run: bool, taken: u8, draws: u8) -> f64 {
                if paired && run {
                    return 1.;
                }
                if taken == draws {
                    return 0.;
                }
                let wall = f64::from(123 - taken);
                let (pair, mentsu) = match (paired, run) {
                    (false, false) => (6., 8.),
                    (true, false) => (0., 8.),
                    // 36m came first: one honour was thrown.
                    _ => (3., 0.),
                };
                let stay = (wall - pair - mentsu) / wall;
                let pairs = pair / wall * go(true, run, taken + 1, draws);
                let runs = mentsu / wall * go(paired, true, taken + 1, draws);
                let stays = stay * go(paired, run, taken + 1, draws);
                pairs + runs + stays
            }
            go(false, false, 0, draws)
        }
        let tiles = hand("123p456p789p45m12z").unwrap();
        let odds = |draws: &Draws| {
            let cells = [
                (counts_of(&tu8![4m, 5m]), (1, 0)),
                (counts_of(&tu8![1p, 2p, 3p]), (1, 0)),
                (counts_of(&tu8![4p, 5p, 6p]), (1, 0)),
                (counts_of(&tu8![7p, 8p, 9p]), (1, 0)),
                (counts_of(&tu8![E, S]), (0, 1)),
            ];
            let mut plain = [PlainShape; 5];
            let mut cells: Vec<ShapedCell<'_>> = cells
                .iter()
                .zip(&mut plain)
                .map(|(&(counts, share), shape)| ShapedCell {
                    id: ShapeId::Plain,
                    shape,
                    counts,
                    share,
                })
                .collect();
            PlanScorer::new(draws).joint(&mut cells)
        };
        for (turn, expected, roomy) in [(6, 0.196_648, 0.256_303), (12, 0.059_273, 0.078_388)] {
            let draws = Draws::for_hand(&tiles, draws_left(turn));
            let searched = held(draws.horizon);
            assert!((searched - expected).abs() < 1e-6, "{searched}");
            let plan = odds(&draws);
            assert!((plan - searched).abs() < 1e-9, "turn {turn}: {plan}");
            let whole = shape_completion(&mut PlainShape, &tiles, (4, 1), &draws);
            assert!((whole - searched).abs() < 1e-9, "turn {turn}: {whole}");
            let roomier = odds(&with_room(draws));
            assert!((roomier - roomy).abs() < 1e-6, "turn {turn}: {roomier}");
        }
    }

    /// The chance a hand of real tiles completes toward `goal` in
    /// `left` draws, drawn from `live` and struck as they come, when
    /// it keeps a draw only if the draw shortens it and, holding one
    /// tile over its size, throws whichever tile leaves the best
    /// chance among those it can lose without lengthening. The held
    /// play, searched over hands directly with nothing but
    /// [`shape_distance`].
    fn held_play(
        tiles: &mut [u8; 34],
        live: &mut [u8; 34],
        unseen: u16,
        left: u8,
        goal: (u8, u8),
        memo: &mut AHashMap<([u8; 34], [u8; 34], u8), f64>,
    ) -> f64 {
        let dist = shape_distance(tiles, goal.0, goal.1);
        if dist == 0 {
            return 1.;
        }
        if dist > left {
            return 0.;
        }
        if let Some(&hit) = memo.get(&(*tiles, *live, left)) {
            return hit;
        }
        let mut odds = 0.;
        for t in 0..34 {
            if live[t] == 0 {
                continue;
            }
            let p = f64::from(live[t]) / f64::from(unseen);
            live[t] -= 1;
            tiles[t] += 1;
            let after = shape_distance(tiles, goal.0, goal.1);
            let v = if after >= dist {
                tiles[t] -= 1;
                let v = held_play(tiles, live, unseen - 1, left - 1, goal, memo);
                tiles[t] += 1;
                v
            } else if after == 0 {
                1.
            } else {
                throw_best(tiles, live, unseen - 1, left - 1, goal, memo)
            };
            tiles[t] -= 1;
            live[t] += 1;
            odds += p * v;
        }
        memo.insert((*tiles, *live, left), odds);
        odds
    }

    /// [`held_play`] from a hand one tile over its size: the best
    /// tile to throw of those whose loss keeps its distance.
    fn throw_best(
        tiles: &mut [u8; 34],
        live: &mut [u8; 34],
        unseen: u16,
        left: u8,
        goal: (u8, u8),
        memo: &mut AHashMap<([u8; 34], [u8; 34], u8), f64>,
    ) -> f64 {
        let dist = shape_distance(tiles, goal.0, goal.1);
        let mut best = 0_f64;
        for u in 0..34 {
            if tiles[u] == 0 {
                continue;
            }
            tiles[u] -= 1;
            if shape_distance(tiles, goal.0, goal.1) == dist {
                best = best.max(held_play(tiles, live, unseen, left, goal, memo));
            }
            tiles[u] += 1;
        }
        best
    }

    /// What [`held_plan`] remembers: the odds of its cells' tiles,
    /// by the wall and the draws left.
    type PlanMemo = AHashMap<(Vec<[u8; 34]>, [u8; 34], u8), f64>;

    /// [`held_play`] for a plan: the cells as real tiles with their
    /// shares, and the hand's cut tiles outside them, thrown first.
    /// A draw is kept if it shortens some cell, into whichever cell
    /// leaves the best chance, and thrown otherwise; cells holding
    /// more than `cap` tiles without being complete give up the tile,
    /// of those a cell can lose without lengthening, that leaves the
    /// best chance.
    fn held_plan(
        cells: &mut [([u8; 34], (u8, u8))],
        live: &mut [u8; 34],
        unseen: u16,
        left: u8,
        cap: u8,
        memo: &mut PlanMemo,
    ) -> f64 {
        let dist = |cell: &([u8; 34], (u8, u8))| shape_distance(&cell.0, cell.1.0, cell.1.1);
        let owed: u8 = cells.iter().map(dist).sum();
        if owed == 0 {
            return 1.;
        }
        if owed > left {
            return 0.;
        }
        let key = (cells.iter().map(|c| c.0).collect::<Vec<_>>(), *live, left);
        if let Some(&hit) = memo.get(&key) {
            return hit;
        }
        let mut odds = 0.;
        for t in 0..34 {
            if live[t] == 0 {
                continue;
            }
            let p = f64::from(live[t]) / f64::from(unseen);
            live[t] -= 1;
            let mut best: Option<f64> = None;
            for c in 0..cells.len() {
                let before = dist(&cells[c]);
                cells[c].0[t] += 1;
                if dist(&cells[c]) < before {
                    let held: u8 = cells.iter().map(|c| c.0.iter().sum::<u8>()).sum();
                    let v = if cells.iter().all(|c| dist(c) == 0) {
                        1.
                    } else if held > cap {
                        give_best(cells, live, unseen - 1, left - 1, cap, memo)
                    } else {
                        held_plan(cells, live, unseen - 1, left - 1, cap, memo)
                    };
                    best = Some(best.map_or(v, |b: f64| b.max(v)));
                }
                cells[c].0[t] -= 1;
            }
            let v = match best {
                Some(v) => v,
                None => held_plan(cells, live, unseen - 1, left - 1, cap, memo),
            };
            live[t] += 1;
            odds += p * v;
        }
        memo.insert(key, odds);
        odds
    }

    /// [`held_plan`] from cells one tile over their room: the best
    /// tile to give up of those whose loss keeps its cell's distance.
    fn give_best(
        cells: &mut [([u8; 34], (u8, u8))],
        live: &mut [u8; 34],
        unseen: u16,
        left: u8,
        cap: u8,
        memo: &mut PlanMemo,
    ) -> f64 {
        let mut best = 0_f64;
        for c in 0..cells.len() {
            let (counts, share) = cells[c];
            let dist = shape_distance(&counts, share.0, share.1);
            for (u, &held) in counts.iter().enumerate() {
                if held == 0 {
                    continue;
                }
                cells[c].0[u] -= 1;
                if shape_distance(&cells[c].0, share.0, share.1) == dist {
                    best = best.max(held_plan(cells, live, unseen, left, cap, memo));
                }
                cells[c].0[u] += 1;
            }
        }
        best
    }

    #[test]
    fn root_plans_are_the_held_play_searched_over_real_hands() {
        // As the whole-hand test, for every root plan: its cells
        // searched as real tiles, the cut ones thrown first. The
        // scorer's one simplification, not striking a thrown tile
        // from the wall, measured under 5e-7 at four draws on 164
        // hands; a modelling error moves odds by percents.
        for hand_str in ["234m567p11s45s668p", "679m35678p99s235z", "1224466788899m"] {
            let (root, tree) = plan_tree(hand_str, 14);
            let draws = tree.draws;
            let mut scorer = PlanScorer::new(&draws);
            let views = tree.plan_views(&root, None);
            let mut checked = 0;
            for (view, plans) in views.iter().zip(tree.plans(&views, &root.goals)) {
                for plan in plans.iter().filter(|p| p.goal != (0, 0)) {
                    let odds = scorer.completion(&view.nodes, plan);
                    let mut cells: Vec<([u8; 34], (u8, u8))> = view
                        .nodes
                        .iter()
                        .zip(&plan.shares)
                        .filter(|(_, s)| **s != (0, 0))
                        .map(|(n, &s)| (n.counts(), s))
                        .collect();
                    let mut live = draws.live;
                    let exact = held_plan(
                        &mut cells,
                        &mut live,
                        draws.unseen,
                        draws.horizon,
                        draws.held,
                        &mut AHashMap::new(),
                    );
                    assert!(
                        (odds - exact).abs() <= 1e-6 * exact,
                        "{hand_str} {:?}: {odds} vs {exact}",
                        plan.shares
                    );
                    checked += 1;
                }
            }
            assert!(checked > 1, "{hand_str}");
        }
    }

    /// The best chance any play has to complete four mentsu and a
    /// pair in `left` draws: every draw kept or thrown and every
    /// tile thrown, chosen with nothing held back.
    fn free_play(
        tiles: &mut [u8; 34],
        live: &mut [u8; 34],
        unseen: u16,
        left: u8,
        memo: &mut AHashMap<([u8; 34], [u8; 34], u8), f64>,
    ) -> f64 {
        if shape_distance(tiles, 4, 1) > left {
            return 0.;
        }
        if let Some(&hit) = memo.get(&(*tiles, *live, left)) {
            return hit;
        }
        let mut odds = 0.;
        for t in 0..34 {
            if live[t] == 0 {
                continue;
            }
            let p = f64::from(live[t]) / f64::from(unseen);
            live[t] -= 1;
            tiles[t] += 1;
            let v = if shape_distance(tiles, 4, 1) == 0 {
                1.
            } else if left == 1 {
                0.
            } else {
                let mut best = 0_f64;
                for u in 0..34 {
                    if tiles[u] > 0 {
                        tiles[u] -= 1;
                        best = best.max(free_play(tiles, live, unseen - 1, left - 1, memo));
                        tiles[u] += 1;
                    }
                }
                best
            };
            tiles[t] -= 1;
            live[t] += 1;
            odds += p * v;
        }
        memo.insert((*tiles, *live, left), odds);
        odds
    }

    #[test]
    fn whole_hand_odds_are_the_held_play_searched_over_real_hands() {
        // Four draws, the last turns but one: few enough for the
        // direct search. The scorer does not strike thrown tiles from
        // the wall, which four draws leave no room to matter.
        for hand_str in [
            "234m567p11s45s668p",
            "123p456p789p45m12z",
            "1112223346679m",
            "1224466788899m",
            "12345678m99m11p5s",
            "34789m77p2355779s",
        ] {
            let mut tiles = hand(hand_str).unwrap();
            let draws = Draws::for_hand(&tiles, 4);
            let odds = shape_completion(&mut PlainShape, &tiles, (4, 1), &draws);
            let mut live = draws.live;
            let mut memo = AHashMap::new();
            let exact = if tiles.iter().sum::<u8>() == 14 {
                throw_best(
                    &mut tiles,
                    &mut live,
                    draws.unseen,
                    draws.horizon,
                    (4, 1),
                    &mut memo,
                )
            } else {
                held_play(
                    &mut tiles,
                    &mut live,
                    draws.unseen,
                    draws.horizon,
                    (4, 1),
                    &mut memo,
                )
            };
            assert!(
                (odds / exact - 1.).abs() < 1e-6,
                "{hand_str}: {odds} vs {exact}"
            );
        }
    }

    #[test]
    fn no_odds_beat_the_best_possible_play() {
        // Three draws. Before the hand held its size, the first hand
        // read 2.2% here against a best possible 1.8%.
        for hand_str in ["1112223346679m", "234m567p11s45s668p", "123p456p789p45m12z"] {
            let (root, tree) = plan_tree(hand_str, 15);
            let mut tiles = hand(hand_str).unwrap();
            let draws = tree.draws;
            let mut live = draws.live;
            let best = free_play(
                &mut tiles,
                &mut live,
                draws.unseen,
                draws.horizon,
                &mut AHashMap::new(),
            );
            let whole = shape_completion(&mut PlainShape, &tiles, (4, 1), &draws);
            assert!(whole <= best + 1e-12, "{hand_str}: {whole} > {best}");
            let roomy = shape_completion(&mut PlainShape, &tiles, (4, 1), &with_room(draws));
            if hand_str == "1112223346679m" {
                assert!(roomy > best, "{roomy} vs {best}");
            }
            let mut scorer = PlanScorer::new(&draws);
            let views = tree.plan_views(&root, None);
            for (view, plans) in views.iter().zip(tree.plans(&views, &root.goals)) {
                for plan in plans.iter().filter(|p| p.goal != (0, 0)) {
                    let odds = scorer.completion(&view.nodes, plan);
                    assert!(
                        odds <= best + 1e-12,
                        "{hand_str} {:?}: {odds} > {best}",
                        plan.shares
                    );
                }
            }
        }
    }

    #[test]
    fn a_hand_is_held_within_six_tiles_of_complete_and_split_beyond() {
        // Both hands have plans keeping spare tiles in their cells.
        // Six tiles out the hand holds its size and those plans read
        // lower than with room to spare; seven out it does not.
        let root_odds = |hand_str: &str, room: bool| -> Vec<f64> {
            let (root, tree) = plan_tree(hand_str, 6);
            let draws = if room {
                with_room(tree.draws)
            } else {
                tree.draws
            };
            let mut scorer = PlanScorer::new(&draws);
            let views = tree.plan_views(&root, None);
            let mut odds = Vec::new();
            for (view, plans) in views.iter().zip(tree.plans(&views, &root.goals)) {
                for plan in plans.iter().filter(|p| p.goal != (0, 0)) {
                    odds.push(scorer.completion(&view.nodes, plan));
                }
            }
            odds
        };
        let six = "466m14p23458s1347z";
        let seven = "14m1468p2259s136z";
        assert_eq!(analyze_hand(&hand(six).unwrap(), 4, 1).stats.distance, 6);
        assert_eq!(analyze_hand(&hand(seven).unwrap(), 4, 1).stats.distance, 7);
        let (held, roomy) = (root_odds(six, false), root_odds(six, true));
        assert!(held.iter().zip(&roomy).any(|(h, r)| h < &(r * 0.95)));
        assert!(
            held.iter()
                .zip(&roomy)
                .all(|(h, r)| h <= &(r * (1. + 1e-12)))
        );
        assert_eq!(root_odds(seven, false), root_odds(seven, true));
    }

    #[test]
    fn holding_a_hand_six_tiles_out_stays_cheap() {
        // The dealt hand six tiles out with the largest joint run
        // measured, on turn 1, its root plans and every nested one.
        // Counted in recursion states, so the pin does not depend on
        // the machine.
        let (root, tree) = plan_tree("27m5p1345578s257z", 1);
        let mut scorer = PlanScorer::new(&tree.draws);
        let before = scorer.work();
        each_plan(&root, None, tree, &mut |nodes, plan| {
            scorer.completion(nodes, plan);
        });
        // 259,864 states when pinned.
        let work = scorer.work() - before;
        assert!(work < 400_000, "{work}");
    }
}
