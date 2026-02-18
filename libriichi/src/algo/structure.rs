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

impl Block {
    /// Returns (first_tile, type_rank) for canonical ordering.
    ///
    /// Blocks are ordered by first tile index, then by block type:
    /// complete blocks (Shuntsu, Kotsu) before partial blocks
    /// (Pair, Ryanmen, Kanchan, Penchan, Isolated).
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
        blocks.sort(); // Canonical order: by first tile, then block type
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hand::hand;

    // -------------------------------------------------------
    // decompose_suit
    // -------------------------------------------------------

    #[test]
    fn decompose_suit_2334m() {
        // 2334m = counts [0,1,1,2,0,0,0,0,0]
        let counts: [u8; 9] = [0, 1, 1, 2, 0, 0, 0, 0, 0];
        let results = decompose_suit(&counts, false);

        // Should find at least one decomposition
        assert!(!results.is_empty());

        // Should contain a shuntsu 234 interpretation
        let has_shuntsu_234 = results
            .iter()
            .any(|(_, _, part)| part.blocks.contains(&Block::Shuntsu(1)));
        assert!(
            has_shuntsu_234,
            "expected a decomposition with shuntsu(1) for 234m"
        );

        // Should contain a ryanmen 34 interpretation
        let has_ryanmen_34 = results
            .iter()
            .any(|(_, _, part)| part.blocks.contains(&Block::Ryanmen(2, 3)));
        assert!(
            has_ryanmen_34,
            "expected a decomposition with ryanmen(2,3) for 34m"
        );
    }

    #[test]
    fn decompose_suit_empty() {
        let counts: [u8; 9] = [0; 9];
        let results = decompose_suit(&counts, false);
        // Empty suit produces one partition (empty blocks) but
        // it appears for every valid (mg, pg) goal with cost 0,
        // i.e. all 10 combos in the cost table.
        assert!(!results.is_empty());
        // Every result should reference the same empty partition
        for (_, _, part) in &results {
            assert!(part.blocks.is_empty());
            assert_eq!(part.m, 0);
            assert_eq!(part.p, 0);
            assert_eq!(part.t, 0);
            assert_eq!(part.i, 0);
        }
    }

    #[test]
    fn decompose_suit_single_tile() {
        // A single 5m tile
        let counts: [u8; 9] = [0, 0, 0, 0, 1, 0, 0, 0, 0];
        let results = decompose_suit(&counts, false);
        assert!(!results.is_empty());
        // Should have an Isolated(4) in some partition
        let has_isolated = results
            .iter()
            .any(|(_, _, part)| part.blocks.contains(&Block::Isolated(4)));
        assert!(has_isolated);
    }

    #[test]
    fn decompose_suit_complete_mentsu() {
        // 111m = [3,0,0,0,0,0,0,0,0]
        let counts: [u8; 9] = [3, 0, 0, 0, 0, 0, 0, 0, 0];
        let results = decompose_suit(&counts, false);
        let has_kotsu = results
            .iter()
            .any(|(_, _, part)| part.blocks.contains(&Block::Kotsu(0)));
        assert!(has_kotsu, "expected kotsu(0) for 111m");
    }

    #[test]
    fn decompose_suit_jihai() {
        // Two east tiles: pair
        let counts: [u8; 7] = [2, 0, 0, 0, 0, 0, 0];
        let results = decompose_suit(&counts, true);
        let has_pair = results
            .iter()
            .any(|(_, _, part)| part.blocks.contains(&Block::Pair(0)));
        assert!(has_pair, "expected pair(0) for 2x east");
        // Jihai should never produce shuntsu/ryanmen/kanchan/penchan
        for (_, _, part) in &results {
            for b in &part.blocks {
                match b {
                    Block::Shuntsu(_)
                    | Block::Ryanmen(_, _)
                    | Block::Kanchan(_, _)
                    | Block::Penchan(_, _) => {
                        panic!("jihai should not have sequential blocks");
                    }
                    _ => {}
                }
            }
        }
    }

    // -------------------------------------------------------
    // cost_for_goal
    // -------------------------------------------------------

    #[test]
    fn cost_for_goal_more_mentsu_than_needed() {
        // Partition with 3 mentsu, 0 pairs, 0 tatsu, 0 isolated
        let part = Partition {
            blocks: vec![Block::Kotsu(0), Block::Shuntsu(1), Block::Shuntsu(4)],
            m: 3,
            p: 0,
            t: 0,
            i: 0,
        };
        // Ask for only 1 mentsu and 1 pair:
        // m_needed = 1 - 3 = -2 (negative, tatsus ignored)
        // p_needed = 1, no pairs available, no isolated ->
        //   cost = 2 (need pair from scratch)
        let cost = part.cost_for_goal(1, 1);
        assert_eq!(cost, 2);

        // Ask for 0 mentsu and 0 pairs: cost should be 0
        let cost = part.cost_for_goal(0, 0);
        assert_eq!(cost, 0);
    }

    #[test]
    fn cost_for_goal_pg0_multiple_pairs() {
        // Partition: 0 mentsu, 3 pairs, 0 tatsu, 0 isolated
        let part = Partition {
            blocks: vec![Block::Pair(0), Block::Pair(3), Block::Pair(6)],
            m: 0,
            p: 3,
            t: 0,
            i: 0,
        };
        // pg=0: all 3 pairs become tatsus (cost +3 for conversion)
        // Then we need mg mentsu from these 3 tatsus
        // mg=3: use 3 tatsus as mentsu, cost = 3 (conversion) +
        //   3 (tatsu->mentsu) = 6
        let cost = part.cost_for_goal(3, 0);
        assert_eq!(cost, 6);

        // mg=1: use 1 tatsu, cost = 3 (conversion) + 1 = 4
        let cost = part.cost_for_goal(1, 0);
        assert_eq!(cost, 4);
    }

    #[test]
    fn cost_for_goal_no_blocks() {
        let part = Partition {
            blocks: vec![],
            m: 0,
            p: 0,
            t: 0,
            i: 0,
        };
        // Need 4 mentsu + 1 pair from scratch
        // 4 * 3 + 2 = 14
        let cost = part.cost_for_goal(4, 1);
        assert_eq!(cost, 14);

        // Need 0 mentsu + 0 pairs = 0
        let cost = part.cost_for_goal(0, 0);
        assert_eq!(cost, 0);

        // Need 1 mentsu + 1 pair = 3 + 2 = 5
        let cost = part.cost_for_goal(1, 1);
        assert_eq!(cost, 5);
    }

    #[test]
    fn cost_for_goal_tatsu_and_isolated() {
        // 1 tatsu, 1 isolated, 0 mentsu, 0 pairs
        let part = Partition {
            blocks: vec![Block::Ryanmen(3, 4), Block::Isolated(7)],
            m: 0,
            p: 0,
            t: 1,
            i: 1,
        };
        // mg=2, pg=1: use tatsu for 1 mentsu (cost 1),
        //   use isolated for pair (cost 1),
        //   need 1 more mentsu from scratch (cost 3)
        //   total = 1 + 1 + 3 = 5
        let cost = part.cost_for_goal(2, 1);
        assert_eq!(cost, 5);
    }

    #[test]
    fn cost_for_goal_isolated_used_for_mentsu() {
        // 2 isolated tiles, no other blocks
        let part = Partition {
            blocks: vec![Block::Isolated(0), Block::Isolated(5)],
            m: 0,
            p: 0,
            t: 0,
            i: 2,
        };
        // mg=1, pg=1: use 1 isolated for pair (cost 1),
        //   use 1 isolated for mentsu (cost 2),
        //   total = 3
        let cost = part.cost_for_goal(1, 1);
        assert_eq!(cost, 3);
    }

    // -------------------------------------------------------
    // analyze_hand — standard hands
    // -------------------------------------------------------

    #[test]
    fn analyze_hand_tenpai() {
        // Tenpai hand: 123m 456p 789s 11z + waiting tile
        // 123m 456p 789s 11z = 12 tiles + pair = tenpai
        // Actually let's use a simpler tenpai: 1112345678999m
        let tiles = hand("1112345678999m").unwrap();
        let results = analyze_hand(&tiles, 4);
        assert!(!results.is_empty(), "tenpai hand should have results");

        // Verify shanten = -1 (tenpai) via calc_all
        let shanten = shanten::calc_all(&tiles, 4);
        assert_eq!(shanten, 0, "should be tenpai (shanten=0)");
    }

    #[test]
    fn analyze_hand_agari() {
        // 123m 456p 789s 11z = 11 tiles, len_div3=3
        // 3 mentsu + pair = complete (agari), shanten=-1
        let tiles = hand("123m456p789s11z").unwrap();
        let tile_count: u8 = tiles.iter().sum();
        let len_div3 = (tile_count - 1) / 3;
        let shanten = shanten::calc_all(&tiles, len_div3);
        assert_eq!(shanten, -1, "should be agari");
        let results = analyze_hand(&tiles, len_div3);
        assert!(!results.is_empty(), "agari hand should have results");
    }

    #[test]
    fn analyze_hand_iishanten() {
        // 123m 456p 3579s 112z = 13 tiles, len_div3=4
        // 2 mentsu + 2 kanchan in souzu + pair + isolated
        // Best: 2m + 2t + 1p, promote 2 tatsus (cost 2),
        //   shanten = 2-1 = 1
        let tiles = hand("123m456p3579s112z").unwrap();
        let tile_count: u8 = tiles.iter().sum();
        assert_eq!(tile_count, 13);
        let len_div3 = (tile_count - 1) / 3;
        let shanten = shanten::calc_all(&tiles, len_div3);
        assert_eq!(shanten, 1, "should be iishanten");
        let results = analyze_hand(&tiles, len_div3);
        assert!(!results.is_empty(), "iishanten hand should have results");
    }

    #[test]
    fn analyze_hand_ryanshanten() {
        // 13m 14p 789s 112z = ryanshanten
        let tiles = hand("13m14p789s112z").unwrap();
        let tile_count: u8 = tiles.iter().sum();
        let len_div3 = (tile_count - 1) / 3;
        let shanten = shanten::calc_all(&tiles, len_div3);
        assert_eq!(shanten, 2, "should be ryanshanten");
        let results = analyze_hand(&tiles, len_div3);
        assert!(!results.is_empty(), "ryanshanten hand should have results");
    }

    // -------------------------------------------------------
    // Regression: all interpretations have correct cost
    // -------------------------------------------------------

    #[test]
    fn all_interpretations_match_shanten() {
        let test_hands = [
            "123m456p789s11z",   // tenpai
            "1112345678999m",    // tenpai junsei
            "13m456p789s1123z",  // iishanten
            "123456m123p12399s", // tenpai
            "19m19p19s1234567z", // kokushi-like
        ];

        for hand_str in &test_hands {
            let tiles = hand(hand_str).unwrap();
            let tile_count: u8 = tiles.iter().sum();
            let len_div3 = (tile_count - 1) / 3;
            let shanten = shanten::calc_all(&tiles, len_div3);
            let results = analyze_hand(&tiles, len_div3);

            for interp in &results {
                let total_cost: u8 = interp
                    .suits
                    .iter()
                    .map(|(mg, pg, part)| part.cost_for_goal(*mg, *pg))
                    .sum();
                assert_eq!(
                    (total_cost as i8) - 1,
                    shanten,
                    "interpretation cost mismatch for hand {}: \
                     total_cost={}, shanten={}",
                    hand_str,
                    total_cost,
                    shanten,
                );
            }
        }
    }

    // -------------------------------------------------------
    // Completeness: no interpretations lost for small cases
    // -------------------------------------------------------

    #[test]
    fn completeness_small_hands() {
        // For small hands, verify that analyze_hand produces at
        // least one result whenever shanten >= 0 (normal form)
        let test_hands = [
            ("11m", 0u8),       // just a pair
            ("123m11z", 1),     // 1 mentsu + pair
            ("123m456p11z", 2), // 2 mentsu + pair
        ];

        for (hand_str, len_div3) in &test_hands {
            let tiles = hand(hand_str).unwrap();
            let shanten = shanten::calc_all(&tiles, *len_div3);
            let results = analyze_hand(&tiles, *len_div3);

            // Normal-form shanten should always yield results
            assert!(
                !results.is_empty(),
                "hand {} (len_div3={}) with shanten={} \
                 should have at least one interpretation",
                hand_str,
                len_div3,
                shanten,
            );
        }
    }

    #[test]
    fn completeness_known_decomposition_count() {
        // 12m = ryanmen(0,1) or penchan(0,1) — depends on
        // position. Index 0,1 => penchan.
        // Also: isolated(0) + isolated(1)
        let counts: [u8; 9] = [1, 1, 0, 0, 0, 0, 0, 0, 0];
        let results = decompose_suit(&counts, false);

        // Collect unique partitions
        let partitions: HashSet<_> = results.iter().map(|(_, _, p)| p.clone()).collect();

        // Should have penchan(0,1) partition and
        // isolated(0)+isolated(1) partition at minimum
        let has_penchan = partitions
            .iter()
            .any(|p| p.blocks.contains(&Block::Penchan(0, 1)));
        let has_two_isolated = partitions.iter().any(|p| {
            p.blocks.contains(&Block::Isolated(0)) && p.blocks.contains(&Block::Isolated(1))
        });
        assert!(has_penchan, "should find penchan(0,1)");
        assert!(has_two_isolated, "should find isolated(0)+isolated(1)");
    }

    // -------------------------------------------------------
    // Block::ukeire
    // -------------------------------------------------------

    #[test]
    fn ukeire_ryanmen() {
        let block = Block::Ryanmen(3, 4);
        let uke = block.ukeire(false);
        assert!(uke.contains(&2));
        assert!(uke.contains(&5));
        assert_eq!(uke.len(), 2);
    }

    #[test]
    fn ukeire_penchan_low() {
        let block = Block::Penchan(0, 1);
        let uke = block.ukeire(false);
        assert!(uke.contains(&2));
        assert_eq!(uke.len(), 1);
    }

    #[test]
    fn ukeire_penchan_high() {
        let block = Block::Penchan(7, 8);
        let uke = block.ukeire(false);
        assert!(uke.contains(&6));
        assert_eq!(uke.len(), 1);
    }

    #[test]
    fn ukeire_kanchan() {
        let block = Block::Kanchan(2, 4);
        let uke = block.ukeire(false);
        assert!(uke.contains(&3));
        assert_eq!(uke.len(), 1);
    }

    #[test]
    fn ukeire_isolated_jihai() {
        let block = Block::Isolated(3);
        let uke = block.ukeire(true);
        // Jihai isolated: only the tile itself
        assert!(uke.contains(&3));
        assert_eq!(uke.len(), 1);
    }

    #[test]
    fn ukeire_isolated_suhai() {
        let block = Block::Isolated(4);
        let uke = block.ukeire(false);
        // 4 itself, 3, 5, 2, 6
        assert!(uke.contains(&4));
        assert!(uke.contains(&3));
        assert!(uke.contains(&5));
        assert!(uke.contains(&2));
        assert!(uke.contains(&6));
        assert_eq!(uke.len(), 5);
    }

    #[test]
    fn ukeire_pair() {
        let block = Block::Pair(5);
        let uke = block.ukeire(false);
        assert!(uke.contains(&5));
        assert_eq!(uke.len(), 1);
    }

    #[test]
    fn ukeire_complete_blocks_empty() {
        // Shuntsu and Kotsu have no ukeire
        assert!(Block::Shuntsu(0).ukeire(false).is_empty());
        assert!(Block::Kotsu(4).ukeire(false).is_empty());
    }
}
