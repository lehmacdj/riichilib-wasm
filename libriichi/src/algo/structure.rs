use crate::algo::shanten;
use std::cmp::Ordering;
use std::collections::HashSet;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Block {
    Shuntsu(u8),     // 0..6 (represents tiles i, i+1, i+2)
    Kotsu(u8),       // 0..8 or 0..6
    Pair(u8),        // 0..8 or 0..6
    Ryanmen(u8, u8), // (i, i+1)
    Kanchan(u8, u8), // (i, i+2)
    Penchan(u8, u8), // (0,1) or (7,8)
    Isolated(u8),    // 0..8 or 0..6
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

    /// Returns (first_tile, type_rank) for canonical ordering.
    const fn sort_key(&self) -> (u8, u8) {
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

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Group {
    pub tiles: Vec<u8>, // Global indices 0..34
    pub interpretations: Vec<Vec<Block>>,
}

impl Group {
    pub fn is_combined(&self) -> bool {
        self.interpretations.len() > 1
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Decomposition {
    pub groups: Vec<Group>,
    pub suit_goals: [(u8, u8); 4],
}

impl Block {
    pub fn ukeire(&self, is_jihai: bool) -> HashSet<u8> {
        let mut res = HashSet::new();
        match self {
            Block::Shuntsu(_) | Block::Kotsu(_) => {}
            Block::Pair(t) => {
                res.insert(*t);
            }
            Block::Ryanmen(a, b) => {
                if *a > 0 {
                    res.insert(a - 1);
                }
                if *b < 8 {
                    res.insert(b + 1);
                }
            }
            Block::Kanchan(a, _) => {
                res.insert(a + 1);
            }
            Block::Penchan(a, b) => {
                if *a == 0 {
                    res.insert(b + 1);
                } else {
                    res.insert(a - 1);
                }
            }
            Block::Isolated(t) => {
                res.insert(*t);
                if !is_jihai {
                    if *t > 0 {
                        res.insert(t - 1);
                    }
                    if *t < 8 {
                        res.insert(t + 1);
                    }
                    if *t > 1 {
                        res.insert(t - 2);
                    }
                    if *t < 7 {
                        res.insert(t + 2);
                    }
                }
            }
        }
        res
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Partition {
    pub blocks: Vec<Block>,
    pub m: u8,
    pub p: u8,
    pub t: u8,
    pub i: u8,
}

impl Partition {
    pub fn cost_for_goal(&self, mg: u8, pg: u8) -> u8 {
        let mut m_needed = mg as i32;
        let mut p_needed = pg as i32;
        let mut cost = 0;

        m_needed -= self.m as i32;

        let mut p_left = self.p as i32;
        if p_needed > 0 && p_left > 0 {
            p_needed = 0;
            p_left -= 1;
        }
        let t_from_p = p_left;
        let t_total = self.t as i32 + t_from_p;
        cost += t_from_p;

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

pub fn decompose_suit(counts: &[u8], is_jihai: bool) -> Vec<(u8, u8, Partition)> {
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
) {
    let first = (0..counts.len()).find(|&idx| counts[idx] > 0);
    if first.is_none() {
        let mut blocks = current_blocks.clone();
        blocks.sort();
        results.insert(Partition { blocks, m, p, t, i });
        return;
    }
    let first = first.unwrap();

    if counts[first] >= 3 {
        counts[first] -= 3;
        current_blocks.push(Block::Kotsu(first as u8));
        backtrack(counts, m + 1, p, t, i, current_blocks, results, is_jihai);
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
        current_blocks.push(Block::Shuntsu(first as u8));
        backtrack(counts, m + 1, p, t, i, current_blocks, results, is_jihai);
        current_blocks.pop();
        counts[first] += 1;
        counts[first + 1] += 1;
        counts[first + 2] += 1;
    }

    if counts[first] >= 2 {
        counts[first] -= 2;
        current_blocks.push(Block::Pair(first as u8));
        backtrack(counts, m, p + 1, t, i, current_blocks, results, is_jihai);
        current_blocks.pop();
        counts[first] += 2;
    }

    if !is_jihai {
        if first <= 7 && counts[first] > 0 && counts[first + 1] > 0 {
            counts[first] -= 1;
            counts[first + 1] -= 1;
            let block = if first == 0 || first == 7 {
                Block::Penchan(first as u8, (first + 1) as u8)
            } else {
                Block::Ryanmen(first as u8, (first + 1) as u8)
            };
            current_blocks.push(block);
            backtrack(counts, m, p, t + 1, i, current_blocks, results, is_jihai);
            current_blocks.pop();
            counts[first] += 1;
            counts[first + 1] += 1;
        }
        if first <= 6 && counts[first] > 0 && counts[first + 2] > 0 {
            counts[first] -= 1;
            counts[first + 2] -= 1;
            current_blocks.push(Block::Kanchan(first as u8, (first + 2) as u8));
            backtrack(counts, m, p, t + 1, i, current_blocks, results, is_jihai);
            current_blocks.pop();
            counts[first] += 1;
            counts[first + 2] += 1;
        }
    }

    counts[first] -= 1;
    current_blocks.push(Block::Isolated(first as u8));
    backtrack(counts, m, p, t, i + 1, current_blocks, results, is_jihai);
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

fn group_partitions(
    counts: &[u8],
    optimal_partitions: &[Vec<Block>],
    suit_offset: u8,
) -> Vec<Group> {
    if optimal_partitions.is_empty() {
        return vec![];
    }

    let total_instances: usize = counts.iter().map(|&c| c as usize).sum();
    let mut flat_idx = vec![vec![]; counts.len()];
    let mut curr = 0;
    for (i, &c) in counts.iter().enumerate() {
        for _ in 0..c {
            flat_idx[i].push(curr);
            curr += 1;
        }
    }

    let mut dsu = DSU::new(total_instances);
    for p in optimal_partitions {
        let mut used = vec![0; counts.len()];
        for b in p {
            let b_tiles = b.tiles();
            if b_tiles.is_empty() {
                continue;
            }
            let first_flat = flat_idx[b_tiles[0] as usize][used[b_tiles[0] as usize]];
            for &t in &b_tiles {
                let f = flat_idx[t as usize][used[t as usize]];
                dsu.union(first_flat, f);
                used[t as usize] += 1;
            }
        }
    }

    let mut group_map: std::collections::HashMap<usize, Vec<usize>> =
        std::collections::HashMap::new();
    for i in 0..total_instances {
        let root = dsu.find(i);
        group_map.entry(root).or_default().push(i);
    }

    let mut final_groups = vec![];
    for instance_indices in group_map.values() {
        let mut group_tiles = vec![0u8; 34];
        let mut instance_set = std::collections::HashSet::new();
        for &idx in instance_indices {
            instance_set.insert(idx);
            let mut found = false;
            for (t_idx, instances) in flat_idx.iter().enumerate() {
                if instances.contains(&idx) {
                    group_tiles[suit_offset as usize + t_idx] += 1;
                    found = true;
                    break;
                }
            }
            assert!(found);
        }

        let mut group_interpretations = HashSet::new();
        for p in optimal_partitions {
            let mut used = vec![0; counts.len()];
            let mut group_blocks = vec![];
            for b in p {
                let b_tiles = b.tiles();
                let b_instances: Vec<_> = b_tiles
                    .iter()
                    .map(|&t| {
                        let f = flat_idx[t as usize][used[t as usize]];
                        used[t as usize] += 1;
                        f
                    })
                    .collect();

                if b_instances.iter().all(|idx| instance_set.contains(idx)) {
                    group_blocks.push(b.clone());
                }
            }
            group_blocks.sort();
            group_interpretations.insert(group_blocks);
        }

        let mut tiles_list = vec![];
        for (t, &c) in group_tiles.iter().enumerate() {
            for _ in 0..c {
                tiles_list.push(t as u8);
            }
        }

        let mut interpretations: Vec<_> = group_interpretations.into_iter().collect();
        interpretations.sort_by(|a, b| a.cmp(b));

        final_groups.push(Group {
            tiles: tiles_list,
            interpretations,
        });
    }

    final_groups
}

pub fn analyze_hand(tiles: &[u8; 34], mg: u8, pg: u8) -> Vec<Decomposition> {
    let global_shanten = shanten::calc_best_for_goal(tiles, mg, pg);

    let m_res = decompose_suit(&tiles[0..9], false);
    let p_res = decompose_suit(&tiles[9..18], false);
    let s_res = decompose_suit(&tiles[18..27], false);
    let z_res = decompose_suit(&tiles[27..34], true);

    let mut decompositions = HashSet::new();

    for m_p in &m_res {
        for p_p in &p_res {
            for s_p in &s_res {
                for z_p in &z_res {
                    let total_m = m_p.0 + p_p.0 + s_p.0 + z_p.0;
                    let total_p = m_p.1 + p_p.1 + s_p.1 + z_p.1;

                    if total_m == mg && total_p == pg {
                        let total_cost = m_p.2.cost_for_goal(m_p.0, m_p.1)
                            + p_p.2.cost_for_goal(p_p.0, p_p.1)
                            + s_p.2.cost_for_goal(s_p.0, s_p.1)
                            + z_p.2.cost_for_goal(z_p.0, z_p.1);

                        if (total_cost as i8) - 1 == global_shanten {
                            // Find all optimal partitions for these suit-goals
                            let mut suit_groups = vec![];
                            let suits_data = [
                                (&tiles[0..9], &m_res, m_p.0, m_p.1, 0u8),
                                (&tiles[9..18], &p_res, p_p.0, p_p.1, 9),
                                (&tiles[18..27], &s_res, s_p.0, s_p.1, 18),
                                (&tiles[27..34], &z_res, z_p.0, z_p.1, 27),
                            ];

                            for (counts, res, smg, spg, offset) in suits_data {
                                let optimal: Vec<_> = res
                                    .iter()
                                    .filter(|(r_mg, r_pg, _)| *r_mg == smg && *r_pg == spg)
                                    .map(|(_, _, p)| p.blocks.clone())
                                    .collect();
                                suit_groups.extend(group_partitions(counts, &optimal, offset));
                            }
                            suit_groups.sort_by(|a, b| a.tiles.cmp(&b.tiles));
                            decompositions.insert(Decomposition {
                                groups: suit_groups,
                                suit_goals: [
                                    (m_p.0, m_p.1),
                                    (p_p.0, p_p.1),
                                    (s_p.0, s_p.1),
                                    (z_p.0, z_p.1),
                                ],
                            });
                        }
                    }
                }
            }
        }
    }

    let mut results: Vec<_> = decompositions.into_iter().collect();
    results.sort_by(|a, b| {
        let a_tiles: Vec<_> = a.groups.iter().map(|g| &g.tiles).collect();
        let b_tiles: Vec<_> = b.groups.iter().map(|g| &g.tiles).collect();
        a_tiles.cmp(&b_tiles)
    });
    results
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hand::hand;

    #[test]
    fn test_23456m_combined() {
        let tiles = hand("23456m").unwrap();
        let results = analyze_hand(&tiles, 1, 1);
        let found = results.iter().any(|d| {
            d.groups
                .iter()
                .any(|g| g.tiles == vec![1, 2, 3, 4, 5] && g.is_combined())
        });
        assert!(found, "23456m should be recognized as a combined group");
    }

    #[test]
    fn test_22334p_separated() {
        // Use a 13-tile hand where 22334p doesn't need to contain a pair.
        // 123m 22334p 789s 11z
        let tiles = hand("123m22334p789s11z").unwrap();
        let results = analyze_hand(&tiles, 4, 1);

        let found_p234 = results
            .iter()
            .any(|d| d.groups.iter().any(|g| g.tiles == vec![10, 11, 12]));
        let found_p23 = results
            .iter()
            .any(|d| d.groups.iter().any(|g| g.tiles == vec![10, 11]));
        assert!(found_p234, "234p should be a separate group");
        assert!(found_p23, "23p should be a separate group");
    }

    #[test]
    fn analyze_hand_tenpai() {
        let tiles = hand("1112345678999m").unwrap();
        let results = analyze_hand(&tiles, 4, 1);
        assert!(!results.is_empty());
    }

    #[test]
    fn ukeire_ryanmen() {
        let block = Block::Ryanmen(3, 4);
        let uke = block.ukeire(false);
        assert!(uke.contains(&2));
        assert!(uke.contains(&5));
        assert_eq!(uke.len(), 2);
    }
}
