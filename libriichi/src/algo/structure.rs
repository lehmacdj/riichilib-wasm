use crate::algo::shanten;
use serde::Serialize;
use std::cmp::Ordering;
use std::collections::{BTreeSet, HashMap};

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
/// interpretation.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
pub struct View {
    pub nodes: Vec<Node>,
    pub acceptance: Vec<u8>,
    pub acceptance_count: u8,
}

/// A set of tiles together with every shanten-optimal way to
/// interpret them. `goals` holds the valid (mentsu, pair) shares
/// this group may contribute to its parent; several shares can
/// be valid at once (e.g. a group that can supply the hand's
/// pair or leave it to another group).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
pub struct TileGroup {
    pub tiles: Vec<u8>,
    pub goals: Vec<(u8, u8)>,
    pub stats: ShapeStats,
    pub views: Vec<View>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
pub enum Node {
    Group(Box<TileGroup>),
    Block(Block),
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
/// serve as taatsu (1 tile from a kotsu); unused blocks cost
/// nothing.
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

    let acceptance = acceptance_tiles(&mut counts, goals, &dists);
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

/// Valid (mentsu, pair) goal shares a component may contribute:
/// allocations (a, b) such that the component pursuing (a, b)
/// and the rest of the parent pursuing the remainder together
/// achieve the parent's optimal distance for some parent goal.
pub fn component_goals(
    parent_counts: &[u8; 34],
    parent_goals: &[(u8, u8)],
    comp_counts: &[u8; 34],
) -> Vec<(u8, u8)> {
    let mut rest = *parent_counts;
    for (r, &c) in rest.iter_mut().zip(comp_counts.iter()) {
        *r -= c;
    }

    let mut shares = BTreeSet::new();
    for &(mg, pg) in parent_goals {
        let parent_dist = shape_distance(parent_counts, mg, pg);
        for a in 0..=mg {
            for b in 0..=pg {
                let d = shape_distance(comp_counts, a, b) + shape_distance(&rest, mg - a, pg - b);
                if d == parent_dist {
                    shares.insert((a, b));
                }
            }
        }
    }
    shares.into_iter().collect()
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

fn counts_of(tiles: &[u8]) -> [u8; 34] {
    let mut counts = [0_u8; 34];
    for &t in tiles {
        counts[t as usize] += 1;
    }
    counts
}

pub fn analyze_hand(tiles: &[u8; 34], mg: u8, pg: u8) -> TileGroup {
    let suit_res = [
        decompose_suit(&tiles[0..9], false, 0),
        decompose_suit(&tiles[9..18], false, 9),
        decompose_suit(&tiles[18..27], false, 18),
        decompose_suit(&tiles[27..34], true, 27),
    ];
    let mut optimal_interpretations = BTreeSet::new();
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
                    if total_cost < min_total_cost {
                        min_total_cost = total_cost;
                        optimal_interpretations.clear();
                    }
                    if total_cost == min_total_cost {
                        let mut blocks = Vec::new();
                        blocks.extend(m_p.2.blocks.clone());
                        blocks.extend(p_p.2.blocks.clone());
                        blocks.extend(s_p.2.blocks.clone());
                        blocks.extend(z_p.2.blocks.clone());
                        blocks.sort();
                        optimal_interpretations.insert(blocks);
                    }
                }
            }
        }
    }

    let mut global_tiles = Vec::new();
    for (t, &c) in tiles.iter().enumerate() {
        for _ in 0..c {
            global_tiles.push(t as u8);
        }
    }
    let goals = vec![(mg, pg)];
    let live = live_counts(tiles);
    let nodes = build_tile_group(
        global_tiles.clone(),
        optimal_interpretations.into_iter().collect(),
        &goals,
        &live,
    );

    if nodes.len() == 1
        && let Node::Group(tg) = &nodes[0]
    {
        return *tg.clone();
    }
    let stats = shape_stats_with_live(tiles, &goals, &live);
    let root_view = View {
        nodes,
        acceptance: stats.acceptance.clone(),
        acceptance_count: stats.acceptance_count,
    };
    TileGroup {
        tiles: global_tiles,
        goals,
        stats,
        views: vec![root_view],
    }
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
    let (mut m, mut p, mut t, mut i) = (0_u8, 0_u8, 0_u8, 0_u8);
    for b in blocks {
        match b {
            Block::Shuntsu(_) | Block::Kotsu(_) => m += 1,
            Block::Pair(_) => p += 1,
            Block::Ryanmen(..) | Block::Kanchan(..) | Block::Penchan(..) => t += 1,
            Block::Isolated(_) => i += 1,
        }
    }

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

fn build_tile_group(
    tiles: Vec<u8>,
    interpretations: Vec<Vec<Block>>,
    goals: &[(u8, u8)],
    live: &[u8; 34],
) -> Vec<Node> {
    if interpretations.is_empty() {
        return vec![];
    }
    if interpretations.len() == 1 && interpretations[0].len() == 1 {
        return vec![Node::Block(interpretations[0][0].clone())];
    }

    let total_instances = tiles.len();
    let mut flat_idx: HashMap<u8, Vec<usize>> = HashMap::new();
    let mut instance_to_type = vec![0_u8; total_instances];
    let mut curr = 0;
    let mut sorted_tiles = tiles.clone();
    sorted_tiles.sort();
    let mut unique_tiles = sorted_tiles.clone();
    unique_tiles.dedup();
    let counts = counts_of(&tiles);
    for &t in &unique_tiles {
        let count = counts[t as usize] as usize;
        let mut instances = Vec::new();
        for _ in 0..count {
            instances.push(curr);
            instance_to_type[curr] = t;
            curr += 1;
        }
        flat_idx.insert(t, instances);
    }

    let mut global_dsu = DSU::new(total_instances);
    for p in &interpretations {
        let mut used = HashMap::new();
        for b in p {
            let b_tiles = b.tiles();
            let first_flat = flat_idx[&b_tiles[0]][*used.entry(b_tiles[0]).or_insert(0)];
            for &t in &b_tiles {
                let f = flat_idx[&t][*used.entry(t).or_insert(0)];
                global_dsu.union(first_flat, f);
                *used.entry(t).or_insert(0) += 1;
            }
        }
    }

    let mut components: HashMap<usize, Vec<usize>> = HashMap::new();
    for i in 0..total_instances {
        let root = global_dsu.find(i);
        components.entry(root).or_default().push(i);
    }

    if components.len() > 1 {
        let mut partition: Vec<_> = components.into_values().collect();
        partition.sort_by_key(|c| c[0]);
        let mut nodes = Vec::new();
        for comp in partition {
            let mut comp_tiles = Vec::new();
            for &idx in &comp {
                comp_tiles.push(instance_to_type[idx]);
            }
            comp_tiles.sort();
            let mut comp_interp = BTreeSet::new();
            for p in &interpretations {
                let mut comp_blocks = Vec::new();
                let mut used = HashMap::new();
                for b in p {
                    let b_tiles = b.tiles();
                    let first_instance =
                        flat_idx[&b_tiles[0]][*used.entry(b_tiles[0]).or_insert(0)];
                    if comp.contains(&first_instance) {
                        comp_blocks.push(b.clone());
                    }
                    for &t in &b_tiles {
                        *used.entry(t).or_insert(0) += 1;
                    }
                }
                comp_blocks.sort();
                comp_interp.insert(comp_blocks);
            }
            let comp_counts = counts_of(&comp_tiles);
            let comp_goals = component_goals(&counts, goals, &comp_counts);
            nodes.extend(build_tile_group(
                comp_tiles,
                comp_interp.into_iter().collect(),
                &comp_goals,
                live,
            ));
        }
        return nodes;
    }

    let mut sorted_block_sets: Vec<_> = interpretations
        .into_iter()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    sorted_block_sets.sort();
    if sorted_block_sets.len() == 1 {
        let mut view_node = Vec::new();
        for b in &sorted_block_sets[0] {
            view_node.push(Node::Block(b.clone()));
        }
        view_node.sort_by_key(|n| match n {
            Node::Block(b) => b.sort_key(),
            _ => (0, 0),
        });
        return view_node;
    }

    let mut views = Vec::new();
    for p in sorted_block_sets {
        let (acceptance, acceptance_count) = interpretation_acceptance(&p, &counts, goals, live);
        let mut nodes = Vec::new();
        for b in &p {
            nodes.push(Node::Block(b.clone()));
        }
        nodes.sort_by_key(|n| match n {
            Node::Block(b) => b.sort_key(),
            _ => (0, 0),
        });
        views.push(View {
            nodes,
            acceptance,
            acceptance_count,
        });
    }
    // Better views first: broader acceptance wins.
    views.sort_by(|a, b| b.acceptance_count.cmp(&a.acceptance_count));

    let stats = shape_stats_with_live(&counts, goals, live);
    vec![Node::Group(Box::new(TileGroup {
        tiles,
        goals: goals.to_vec(),
        stats,
        views,
    }))]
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
    fn views_partition_group_tiles() {
        let tiles = hand("2344556m123p789s1z").unwrap();
        let root = analyze_hand(&tiles, 4, 1);
        fn check(tg: &TileGroup) {
            for view in &tg.views {
                let mut got: Vec<u8> = Vec::new();
                for node in &view.nodes {
                    match node {
                        Node::Block(b) => got.extend(b.tiles()),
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
}
