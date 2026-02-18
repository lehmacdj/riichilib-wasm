use riichi::algo::shanten;
use riichi::algo::structure::{Block, analyze_hand};
use riichi::hand::hand;
use std::cmp::Reverse;
use std::collections::HashSet;
use std::env;

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() < 2 {
        println!("Usage: analyze_hand <hand_string>");
        println!("Example: analyze_hand 234456m123p789s11z");
        return;
    }

    let tehai_res = hand(&args[1]);
    if let Err(e) = tehai_res {
        println!("Error parsing hand: {}", e);
        return;
    }
    let tehai = tehai_res.unwrap();

    // Determine len_div3 based on tile count
    let count: u8 = tehai.iter().sum();
    let len_div3 = count / 3;
    let global_shanten = shanten::calc_all(&tehai, len_div3);

    let interpretations = analyze_hand(&tehai, len_div3);
    let (yuukouhai, yuukouda) = get_tile_efficiency(&tehai, count, global_shanten);

    println!("Analyzing: {}", args[1]);
    println!("Total tiles: {}, Goal Mentsu: {}", count, len_div3);
    println!("Hand shanten: {}", global_shanten);
    println!("Yuukouhai (advance shanten): {}", format_tiles(&yuukouhai));
    println!(
        "Yuukouda (discard choices preserving best achievable shanten): {}",
        format_tiles(&yuukouda)
    );
    println!("Found {} optimal interpretation(s):", interpretations.len());

    for (i, interp) in interpretations.iter().enumerate() {
        println!(
            "{}",
            format_interpretation_header(i + 1, global_shanten, yuukouda.len(), interp)
        );
        let total_ukeire = collect_interpretation_ukeire(interp);
        println!(
            "  Block-local ukeire total: {} [{}]",
            total_ukeire.len(),
            format_tiles(&to_sorted_vec(total_ukeire))
        );
        for (s_idx, (mg, pg, partition)) in interp.suits.iter().enumerate() {
            if partition.blocks.is_empty() {
                continue;
            }
            let suit_name = match s_idx {
                0 => "Man",
                1 => "Pin",
                2 => "Sou",
                3 => "Jihai",
                _ => "",
            };
            print!("  {} [Goal M={}, P={}] : ", suit_name, mg, pg);
            for (b_idx, block) in partition.blocks.iter().enumerate() {
                if b_idx > 0 {
                    print!(", ");
                }
                print_block(block, s_idx as u8);
                let ukeire = block_ukeire(block, s_idx as u8);
                if block_annotation_count(block, ukeire.len()).is_some() {
                    print!(" ukeire=[{}]", format_tiles(&ukeire));
                }
            }
            println!("");
        }
    }
}

fn get_tile_efficiency(tiles: &[u8; 34], count: u8, shanten_now: i8) -> (Vec<u8>, Vec<u8>) {
    if count == 14 {
        return get_tile_efficiency_from_discard_states(tiles, count);
    }

    let mut good = vec![];
    if count < 14 {
        for t in 0..34usize {
            if tiles[t] >= 4 {
                continue;
            }
            let mut next = *tiles;
            next[t] += 1;
            let next_shanten = shanten::calc_all(&next, (count + 1) / 3);
            if next_shanten < shanten_now {
                good.push(t as u8);
            }
        }
    }

    let mut safe = vec![];
    if count > 0 {
        for t in 0..34usize {
            if tiles[t] == 0 {
                continue;
            }
            let mut next = *tiles;
            next[t] -= 1;
            let next_shanten = shanten::calc_all(&next, (count - 1) / 3);
            if next_shanten <= shanten_now {
                safe.push(t as u8);
            }
        }
    }

    (good, safe)
}

fn get_tile_efficiency_from_discard_states(tiles: &[u8; 34], count: u8) -> (Vec<u8>, Vec<u8>) {
    let mut discard_states = vec![];
    let mut best_shanten = i8::MAX;

    for t in 0..34usize {
        if tiles[t] == 0 {
            continue;
        }
        let mut after_discard = *tiles;
        after_discard[t] -= 1;
        let discard_shanten = shanten::calc_all(&after_discard, (count - 1) / 3);
        best_shanten = best_shanten.min(discard_shanten);
        discard_states.push((t as u8, after_discard, discard_shanten));
    }

    let mut safe = vec![];
    for (tile, _state, discard_shanten) in &discard_states {
        if *discard_shanten == best_shanten {
            safe.push(*tile);
        }
    }

    let mut good = vec![];
    for draw in 0..34usize {
        if discard_states
            .iter()
            .filter(|(_, _, discard_shanten)| *discard_shanten == best_shanten)
            .any(|(_, state, _)| {
                if state[draw] >= 4 {
                    return false;
                }
                let mut after_draw = *state;
                after_draw[draw] += 1;
                shanten::calc_all(&after_draw, count / 3) < best_shanten
            })
        {
            good.push(draw as u8);
        }
    }

    (good, safe)
}

fn format_interpretation_header(
    interpretation_idx: usize,
    shanten: i8,
    yuukouda_count: usize,
    interp: &riichi::algo::structure::HandInterpretation,
) -> String {
    let [(m_m, m_p, _), (p_m, p_p, _), (s_m, s_p, _), (z_m, z_p, _)] = interp.suits;
    format!(
        "I{} {}-shanten yuukouda={} M={}/{} P={}/{} S={}/{} Z={}/{}",
        interpretation_idx, shanten, yuukouda_count, m_m, m_p, p_m, p_p, s_m, s_p, z_m, z_p
    )
}

fn collect_interpretation_ukeire(
    interp: &riichi::algo::structure::HandInterpretation,
) -> HashSet<u8> {
    let mut all = HashSet::new();
    for (suit_idx, (_mg, _pg, partition)) in interp.suits.iter().enumerate() {
        for block in &partition.blocks {
            for t in block_ukeire(block, suit_idx as u8) {
                all.insert(t);
            }
        }
    }
    all
}

fn block_ukeire(block: &Block, suit_idx: u8) -> Vec<u8> {
    let offset = match suit_idx {
        0 => 0,
        1 => 9,
        2 => 18,
        3 => 27,
        _ => 0,
    };
    let mut ukeire: Vec<u8> = block
        .ukeire(suit_idx == 3)
        .into_iter()
        .map(|t| t + offset)
        .collect();
    ukeire.sort();
    ukeire
}

fn is_complete_block(block: &Block) -> bool {
    matches!(block, Block::Shuntsu(_) | Block::Kotsu(_))
}

fn block_annotation_count(block: &Block, ukeire_count: usize) -> Option<usize> {
    if is_complete_block(block) && ukeire_count == 0 {
        None
    } else {
        Some(ukeire_count)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct BlockProgressOrderingInput {
    shape_shanten: u8,
    ukeire_count: usize,
    canonical_key: String,
}

impl BlockProgressOrderingInput {
    fn sort_key(&self) -> (u8, Reverse<usize>, String) {
        (
            self.shape_shanten,
            Reverse(self.ukeire_count),
            self.canonical_key.clone(),
        )
    }
}

fn block_shape_shanten(block: &Block) -> u8 {
    match block {
        Block::Shuntsu(_) | Block::Kotsu(_) => 0,
        Block::Pair(_) | Block::Ryanmen(_, _) | Block::Kanchan(_, _) | Block::Penchan(_, _) => 1,
        Block::Isolated(_) => 2,
    }
}

fn block_progress_ordering_input(block: &Block, suit_idx: u8) -> BlockProgressOrderingInput {
    BlockProgressOrderingInput {
        shape_shanten: block_shape_shanten(block),
        ukeire_count: block_ukeire(block, suit_idx).len(),
        canonical_key: format!("{}:{:?}", suit_idx, block),
    }
}

fn to_sorted_vec(set: HashSet<u8>) -> Vec<u8> {
    let mut v: Vec<u8> = set.into_iter().collect();
    v.sort();
    v
}

fn format_tiles(tiles: &[u8]) -> String {
    if tiles.is_empty() {
        return "-".to_string();
    }
    tiles
        .iter()
        .map(|t| tile_to_string(*t))
        .collect::<Vec<_>>()
        .join(" ")
}

fn tile_to_string(tile: u8) -> String {
    let (num, suffix) = if tile < 9 {
        (tile + 1, "m")
    } else if tile < 18 {
        (tile - 8, "p")
    } else if tile < 27 {
        (tile - 17, "s")
    } else {
        (tile - 26, "z")
    };
    format!("{}{}", num, suffix)
}

fn print_block(block: &Block, suit_idx: u8) {
    let suffix = match suit_idx {
        0 => "m",
        1 => "p",
        2 => "s",
        3 => "z",
        _ => "",
    };
    match block {
        Block::Shuntsu(i) => print!("[{}{}{}{}]", i + 1, i + 2, i + 3, suffix),
        Block::Kotsu(i) => print!("[{}{}{}{}]", i + 1, i + 1, i + 1, suffix),
        Block::Pair(i) => print!("[{}{}{}]", i + 1, i + 1, suffix),
        Block::Ryanmen(a, b) => print!("({}{}{})", a + 1, b + 1, suffix),
        Block::Kanchan(a, b) => print!("({}{}{})", a + 1, b + 1, suffix),
        Block::Penchan(a, b) => print!("({}{}{})", a + 1, b + 1, suffix),
        Block::Isolated(i) => print!("({})", i + 1),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn complete_block_detection_matches_mentsu_types() {
        assert!(is_complete_block(&Block::Shuntsu(1)));
        assert!(is_complete_block(&Block::Kotsu(4)));
        assert!(!is_complete_block(&Block::Pair(2)));
        assert!(!is_complete_block(&Block::Ryanmen(3, 4)));
    }

    #[test]
    fn complete_zero_ukeire_blocks_suppress_annotation() {
        let shuntsu_ukeire = block_ukeire(&Block::Shuntsu(2), 0);
        assert_eq!(shuntsu_ukeire.len(), 0);
        assert_eq!(block_annotation_count(&Block::Shuntsu(2), 0), None);
    }

    #[test]
    fn incomplete_blocks_keep_annotation_even_when_zero() {
        assert_eq!(block_annotation_count(&Block::Pair(1), 1), Some(1));
        assert_eq!(block_annotation_count(&Block::Isolated(0), 5), Some(5));
        assert_eq!(block_annotation_count(&Block::Ryanmen(2, 3), 2), Some(2));
    }

    #[test]
    fn interpretation_header_includes_shanten_yuukouda_and_suit_goals() {
        let tehai = hand("234456m123p789s11z").unwrap();
        let count: u8 = tehai.iter().sum();
        let len_div3 = count / 3;
        let shanten = shanten::calc_all(&tehai, len_div3);
        let (_, yuukouda) = get_tile_efficiency(&tehai, count, shanten);
        let interpretations = analyze_hand(&tehai, len_div3);

        let header = format_interpretation_header(1, shanten, yuukouda.len(), &interpretations[0]);
        assert!(header.contains("I1 "));
        assert!(header.contains("-shanten"));
        assert!(header.contains("yuukouda="));
        assert!(header.contains("M=2/0"));
        assert!(header.contains("P=1/0"));
        assert!(header.contains("S=1/0"));
        assert!(header.contains("Z=0/1"));
    }

    #[test]
    fn shape_shanten_inputs_follow_block_progress() {
        assert_eq!(block_shape_shanten(&Block::Shuntsu(1)), 0);
        assert_eq!(block_shape_shanten(&Block::Kotsu(1)), 0);
        assert_eq!(block_shape_shanten(&Block::Pair(1)), 1);
        assert_eq!(block_shape_shanten(&Block::Ryanmen(1, 2)), 1);
        assert_eq!(block_shape_shanten(&Block::Kanchan(1, 3)), 1);
        assert_eq!(block_shape_shanten(&Block::Penchan(0, 1)), 1);
        assert_eq!(block_shape_shanten(&Block::Isolated(1)), 2);
    }

    #[test]
    fn ordering_inputs_expose_progress_tiebreakers_and_canonical_key() {
        let mut keys = vec![
            block_progress_ordering_input(&Block::Pair(2), 0),
            block_progress_ordering_input(&Block::Ryanmen(3, 4), 0),
            block_progress_ordering_input(&Block::Pair(1), 0),
            block_progress_ordering_input(&Block::Shuntsu(2), 0),
            block_progress_ordering_input(&Block::Isolated(4), 0),
        ];
        keys.sort_by_key(|k| k.sort_key());

        assert_eq!(keys[0].shape_shanten, 0);
        assert_eq!(keys[1].shape_shanten, 1);
        assert_eq!(keys[1].ukeire_count, 2);
        assert_eq!(keys[2].shape_shanten, 1);
        assert_eq!(keys[2].ukeire_count, 1);
        assert_eq!(keys[3].shape_shanten, 1);
        assert_eq!(keys[3].ukeire_count, 1);
        assert!(keys[2].canonical_key < keys[3].canonical_key);
        assert_eq!(keys[4].shape_shanten, 2);
    }
}
