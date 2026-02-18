use riichi::algo::structure::{Block, analyze_hand};
use riichi::hand::hand;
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

    let interpretations = analyze_hand(&tehai, len_div3);

    println!("Analyzing: {}", args[1]);
    println!("Total tiles: {}, Goal Mentsu: {}", count, len_div3);
    println!("Found {} optimal interpretation(s):", interpretations.len());

    for (i, interp) in interpretations.iter().enumerate() {
        println!("--- Interpretation #{} ---", i + 1);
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
            }
            println!("");
        }

        let bridges = interp.get_all_bridges();
        if !bridges.is_empty() {
            println!("  Bridges:");
            for (suit_idx, b1, b2, tiles) in bridges {
                print!("    ");
                print_block(&b1, suit_idx as u8);
                print!(" <-> ");
                print_block(&b2, suit_idx as u8);
                print!(" bridged by [");
                for (t_idx, t) in tiles.iter().enumerate() {
                    if t_idx > 0 {
                        print!(",");
                    }
                    print!("{}", *t + 1);
                }
                println!("]");
            }
        }
    }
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
