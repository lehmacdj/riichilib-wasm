use crate::algo::shanten;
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
            Block::Penchan(a, _) => {
                if *a == 0 {
                    res.insert(2);
                } else {
                    res.insert(6);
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

        // Use mentsu
        m_needed -= self.m as i32;

        // Use pairs
        let mut p_left = self.p as i32;
        if p_needed > 0 && p_left > 0 {
            p_needed = 0;
            p_left -= 1;
        }
        // Extra pairs become tatsus
        let t_from_p = p_left;
        let t_total = self.t as i32 + t_from_p;
        cost += t_from_p; // Each pair used as tatsu adds 1 to "tiles needed to become mentsu" (already have 2, need 1)

        // Use tatsus
        let t_used = t_total.min(m_needed.max(0));
        m_needed -= t_used;
        cost += t_used;

        // Use isolated
        let mut i_left = self.i as i32;
        if p_needed > 0 && i_left > 0 {
            p_needed = 0;
            i_left -= 1;
            cost += 1;
        }
        let i_used = i_left.min(m_needed.max(0));
        m_needed -= i_used;
        cost += 2 * i_used;

        // Remaining needs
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
        blocks.sort_by_key(|b| format!("{:?}", b)); // Canonical order
        results.insert(Partition { blocks, m, p, t, i });
        return;
    }
    let first = first.unwrap();

    // Kotsu
    if counts[first] >= 3 {
        counts[first] -= 3;
        current_blocks.push(Block::Kotsu(first as u8));
        backtrack(counts, m + 1, p, t, i, current_blocks, results, is_jihai);
        current_blocks.pop();
        counts[first] += 3;
    }

    // Shuntsu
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

    // Pair
    if counts[first] >= 2 {
        counts[first] -= 2;
        current_blocks.push(Block::Pair(first as u8));
        backtrack(counts, m, p + 1, t, i, current_blocks, results, is_jihai);
        current_blocks.pop();
        counts[first] += 2;
    }

    // Tatsu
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

    // Isolated
    counts[first] -= 1;
    current_blocks.push(Block::Isolated(first as u8));
    backtrack(counts, m, p, t, i + 1, current_blocks, results, is_jihai);
    current_blocks.pop();
    counts[first] += 1;
}

#[derive(Debug, Clone)]
pub struct HandInterpretation {
    pub suits: [(u8, u8, Partition); 4],
}

impl HandInterpretation {
    pub fn get_all_bridges(&self) -> Vec<(usize, Block, Block, Vec<u8>)> {
        let mut all_bridges = vec![];
        for (i, (_mg, _pg, partition)) in self.suits.iter().enumerate() {
            let bridges = detect_bridges(partition, i == 3);
            for (b1, b2, tiles) in bridges {
                all_bridges.push((i, b1, b2, tiles));
            }
        }
        all_bridges
    }
}

pub fn detect_bridges(partition: &Partition, is_jihai: bool) -> Vec<(Block, Block, Vec<u8>)> {
    let mut bridges = vec![];
    for i in 0..partition.blocks.len() {
        for j in i + 1..partition.blocks.len() {
            let u1 = partition.blocks[i].ukeire(is_jihai);
            let u2 = partition.blocks[j].ukeire(is_jihai);

            let mut intersection: Vec<u8> = u1.intersection(&u2).cloned().collect();
            if !intersection.is_empty() {
                intersection.sort();
                bridges.push((
                    partition.blocks[i].clone(),
                    partition.blocks[j].clone(),
                    intersection,
                ));
            }
        }
    }
    bridges
}

pub fn analyze_hand(tiles: &[u8; 34], len_div3: u8) -> Vec<HandInterpretation> {
    let global_shanten = shanten::calc_all(tiles, len_div3);

    let m = decompose_suit(&tiles[0..9], false);
    let p = decompose_suit(&tiles[9..18], false);
    let s = decompose_suit(&tiles[18..27], false);
    let z = decompose_suit(&tiles[27..34], true);

    let mut results = vec![];
    for m_p in &m {
        for p_p in &p {
            for s_p in &s {
                for z_p in &z {
                    let total_m = m_p.0 + p_p.0 + s_p.0 + z_p.0;
                    let total_p = m_p.1 + p_p.1 + s_p.1 + z_p.1;

                    if total_m == len_div3 && total_p == 1 {
                        let total_cost = m_p.2.cost_for_goal(m_p.0, m_p.1)
                            + p_p.2.cost_for_goal(p_p.0, p_p.1)
                            + s_p.2.cost_for_goal(s_p.0, s_p.1)
                            + z_p.2.cost_for_goal(z_p.0, z_p.1);

                        if (total_cost as i8) - 1 == global_shanten {
                            results.push(HandInterpretation {
                                suits: [m_p.clone(), p_p.clone(), s_p.clone(), z_p.clone()],
                            });
                        }
                    }
                }
            }
        }
    }

    let mut seen = HashSet::new();
    results.retain(|item| {
        let key = format!("{:?}", item);
        seen.insert(key)
    });

    results
}
