use crate::algo::shanten;
use serde::Serialize;
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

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

    pub fn sort_key(&self) -> (u8, u8) {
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

    pub fn get_goal(&self) -> (u8, u8) {
        match self {
            Self::Shuntsu(_) | Self::Kotsu(_) => (1, 0),
            Self::Pair(_) => (0, 1),
            _ => (0, 0),
        }
    }

    pub fn ukeire(&self, is_jihai: bool) -> HashSet<u8> {
        let mut res = HashSet::new();
        let tiles = self.tiles();
        if tiles.is_empty() {
            return res;
        }
        let offset = (tiles[0] / 9) * 9;
        let local = |t: u8| t - offset;

        match self {
            Block::Shuntsu(_) | Block::Kotsu(_) => {}
            Block::Pair(t) => {
                res.insert(local(*t));
            }
            Block::Ryanmen(a, b) => {
                let la = local(*a);
                let lb = local(*b);
                if la > 0 {
                    res.insert(la - 1);
                }
                if lb < 8 {
                    res.insert(lb + 1);
                }
            }
            Block::Kanchan(a, _) => {
                res.insert(local(*a) + 1);
            }
            Block::Penchan(a, b) => {
                let la = local(*a);
                let lb = local(*b);
                if la == 0 {
                    res.insert(lb + 1);
                } else {
                    res.insert(la - 1);
                }
            }
            Block::Isolated(t) => {
                let lt = local(*t);
                res.insert(lt);
                if !is_jihai {
                    if lt > 0 {
                        res.insert(lt - 1);
                    }
                    if lt < 8 {
                        res.insert(lt + 1);
                    }
                    if lt > 1 {
                        res.insert(lt - 2);
                    }
                    if lt < 7 {
                        res.insert(lt + 2);
                    }
                }
            }
        }
        res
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

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
pub struct TileGroup {
    pub tiles: Vec<u8>,
    pub goal: (u8, u8),
    pub views: Vec<Vec<Node>>,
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
    p: u8,
    t: u8,
    i: u8,
}

impl Partition {
    pub fn cost_for_goal(&self, mg: u8, pg: u8) -> u8 {
        let mut m_needed = mg as i32 - self.m as i32;
        let mut p_needed = pg as i32;
        let mut cost = 0;

        let mut p_left = self.p as i32;
        if p_needed > 0 && p_left > 0 {
            p_needed = 0;
            p_left -= 1;
        }
        let t_total = self.t as i32 + p_left;
        cost += p_left;

        let t_used = t_total.min(m_needed.max(0));
        m_needed -= t_used;
        cost += t_used;

        let mut i_left = self.i as i32;
        if p_needed > 0 && i_left > 0 {
            p_needed = 0;
            i_left -= 1;
            cost += 1;
        }
        let i_used = i_left.min(m_needed.max(0));
        m_needed -= i_used;
        cost += 2 * i_used;

        if m_needed > 0 {
            cost += 3 * m_needed;
        }
        if p_needed > 0 {
            cost += 2;
        }
        cost as u8
    }
}

pub fn decompose_suit(counts: &[u8], is_jihai: bool, offset: u8) -> Vec<(u8, u8, Partition)> {
    let costs = shanten::get_suit_costs(counts);
    let mut all_partitions = HashSet::new();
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

fn backtrack(
    counts: &mut [u8],
    m: u8,
    p: u8,
    t: u8,
    i: u8,
    current_blocks: &mut Vec<Block>,
    results: &mut HashSet<Partition>,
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

pub fn analyze_hand(tiles: &[u8; 34], mg: u8, pg: u8) -> TileGroup {
    let suit_res = [
        decompose_suit(&tiles[0..9], false, 0),
        decompose_suit(&tiles[9..18], false, 9),
        decompose_suit(&tiles[18..27], false, 18),
        decompose_suit(&tiles[27..34], true, 27),
    ];
    let mut optimal_interpretations = Vec::new();
    let mut min_total_cost = u8::MAX;

    for m_p in &suit_res[0] {
        for p_p in &suit_res[1] {
            for s_p in &suit_res[2] {
                for z_p in &suit_res[3] {
                    if m_p.0 + p_p.0 + s_p.0 + z_p.0 == mg && m_p.1 + p_p.1 + s_p.1 + z_p.1 == pg {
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
                            optimal_interpretations.push(blocks);
                        }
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
    let nodes = build_tile_group(global_tiles.clone(), optimal_interpretations);

    if nodes.len() == 1 {
        if let Node::Group(tg) = &nodes[0] {
            return *tg.clone();
        }
    }
    TileGroup {
        tiles: global_tiles,
        goal: (mg, pg),
        views: vec![nodes],
    }
}

fn build_tile_group(tiles: Vec<u8>, interpretations: Vec<Vec<Block>>) -> Vec<Node> {
    if interpretations.is_empty() {
        return vec![];
    }
    if interpretations.len() == 1 && interpretations[0].len() == 1 {
        return vec![Node::Block(interpretations[0][0].clone())];
    }

    let total_instances = tiles.len();
    let mut flat_idx: HashMap<u8, Vec<usize>> = HashMap::new();
    let mut instance_to_type = vec![0u8; total_instances];
    let mut curr = 0;
    let mut sorted_tiles = tiles.clone();
    sorted_tiles.sort();
    let mut unique_tiles = sorted_tiles.clone();
    unique_tiles.dedup();
    for &t in &unique_tiles {
        let count = sorted_tiles.iter().filter(|&&x| x == t).count();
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
            let mut comp_interp = HashSet::new();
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
            nodes.extend(build_tile_group(
                comp_tiles,
                comp_interp.into_iter().collect(),
            ));
        }
        return nodes;
    }

    let mut sorted_block_sets: Vec<_> = interpretations
        .into_iter()
        .collect::<HashSet<_>>()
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
        let mut view_node = Vec::new();
        for b in &p {
            view_node.push(Node::Block(b.clone()));
        }
        view_node.sort_by_key(|n| match n {
            Node::Block(b) => b.sort_key(),
            _ => (0, 0),
        });
        views.push(view_node);
    }

    let mut m = 0;
    let mut p = 0;
    for b in &views[0] {
        if let Node::Block(block) = b {
            let (bm, bp) = block.get_goal();
            m += bm;
            p += bp;
        }
    }
    vec![Node::Group(Box::new(TileGroup {
        tiles,
        goal: (m, p),
        views,
    }))]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hand::hand;

    #[test]
    fn test_23456m_combined() {
        let tiles = hand("23456m").unwrap();
        let root = analyze_hand(&tiles, 2, 0);
        assert!(root.views[0].iter().any(|n| match n {
            Node::Group(tg) => tg.views.len() > 1,
            _ => false,
        }));
    }

    #[test]
    fn test_cross_suit_dependency() {
        let tiles = hand("45666p77z").unwrap();
        let root = analyze_hand(&tiles, 1, 1);
        assert_eq!(root.views[0].len(), 1);
        if let Node::Group(ref tg) = root.views[0][0] {
            assert!(tg.views.len() > 1);
        } else {
            panic!("Expected Group node");
        }
    }

    #[test]
    fn test_structural_split() {
        let tiles = hand("123789m").unwrap();
        let root = analyze_hand(&tiles, 2, 0);
        assert_eq!(root.views[0].len(), 2);
    }
}
