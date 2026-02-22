use clap::Parser;
use riichi::algo::shanten;
use riichi::algo::structure::{Block, Decomposition, analyze_hand};
use riichi::hand::hand;
use std::io::{self, IsTerminal};

const DEFAULT_DETAIL_WRAP_WIDTH: usize = 100;
const DETAIL_LINE_INDENT: &str = "  ";

#[derive(Parser, Debug)]
#[command(author, version, about, long_about = None)]
struct Args {
    /// Hand string (e.g. 234456m123p789s11z)
    hand: String,

    /// Mentsu goal (default: calculated based on hand size)
    #[arg(long)]
    mg: Option<u8>,

    /// Pair goal (default: calculated based on hand size)
    #[arg(long)]
    pg: Option<u8>,
}

#[derive(Debug, Clone, Copy)]
struct ColorStyle {
    enabled: bool,
}

impl ColorStyle {
    fn detect() -> Self {
        let is_tty = io::stdout().is_terminal();
        Self { enabled: is_tty }
    }

    #[cfg(test)]
    fn disabled() -> Self {
        Self { enabled: false }
    }

    fn emphasis(&self, text: impl AsRef<str>) -> String {
        self.paint("1", text)
    }

    fn positive(&self, text: impl AsRef<str>) -> String {
        self.paint("32", text)
    }

    fn neutral(&self, text: impl AsRef<str>) -> String {
        self.paint("2;36", text)
    }

    fn paint(&self, code: &str, text: impl AsRef<str>) -> String {
        let text = text.as_ref();
        if self.enabled {
            format!("\x1b[{}m{}\x1b[0m", code, text)
        } else {
            text.to_owned()
        }
    }
}

fn main() {
    let args = Args::parse();

    let tehai_res = hand(&args.hand);
    if let Err(e) = tehai_res {
        eprintln!("Error parsing hand: {}", e);
        std::process::exit(1);
    }
    let tehai = tehai_res.unwrap();

    let count: u8 = tehai.iter().sum();
    let target = count + 1;
    let (default_mg, default_pg) = if target % 3 == 0 {
        (target / 3, 0)
    } else {
        (target / 3, 1)
    };
    let mg = args.mg.unwrap_or(default_mg);
    let pg = args.pg.unwrap_or(default_pg);

    let global_shanten = shanten::calc_best_for_goal(&tehai, mg, pg);
    let interpretations = analyze_hand(&tehai, mg, pg);
    let (yuukouhai, yuukouda) = get_tile_efficiency(&tehai, count, mg, pg, global_shanten);

    println!("Analyzing: {}", args.hand);
    println!(
        "Total tiles: {}, Goal Mentsu: {}, Goal Pair: {}",
        count, mg, pg
    );
    println!("Hand shanten: {}", global_shanten);
    println!("Yuukouhai (advance shanten): {}", format_tiles(&yuukouhai));
    println!(
        "Yuukouda (discard choices preserving best achievable shanten): {}",
        format_tiles(&yuukouda)
    );
    let color_style = ColorStyle::detect();
    let shanten_text = color_style.emphasis(format!("{}-shanten", global_shanten));
    let yuukouda_count_text = if yuukouda.is_empty() {
        "0".to_string()
    } else {
        color_style.positive(yuukouda.len().to_string())
    };
    println!(
        "Found {} optimal interpretation(s): {} {}{}{}",
        interpretations.len(),
        shanten_text,
        color_style.neutral("yuukouda"),
        color_style.neutral("="),
        yuukouda_count_text,
    );

    for (i, interp) in interpretations.iter().enumerate() {
        for line in format_interpretation_lines_colored(i + 1, interp, color_style) {
            println!("{}", line);
        }
    }
}

fn get_tile_efficiency(
    tiles: &[u8; 34],
    count: u8,
    mg: u8,
    pg: u8,
    shanten_now: i8,
) -> (Vec<u8>, Vec<u8>) {
    let mut good = vec![];
    for t in 0..34usize {
        if tiles[t] >= 4 {
            continue;
        }
        let mut next = *tiles;
        next[t] += 1;
        let next_shanten = shanten::calc_best_for_goal(&next, mg, pg);
        if next_shanten < shanten_now {
            good.push(t as u8);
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
            let next_shanten = shanten::calc_best_for_goal(&next, mg, pg);
            if next_shanten <= shanten_now {
                safe.push(t as u8);
            }
        }
    }

    (good, safe)
}

#[cfg(test)]
fn format_interpretation_header(interpretation_idx: usize, interp: &Decomposition) -> String {
    format_interpretation_header_colored(interpretation_idx, interp, ColorStyle::disabled())
}

fn format_interpretation_header_colored(
    interpretation_idx: usize,
    interp: &Decomposition,
    style: ColorStyle,
) -> String {
    let [(m_m, m_p), (p_m, p_p), (s_m, s_p), (z_m, z_p)] = interp.suit_goals;
    format!(
        "{} {} {} {} {}",
        style.emphasis(format!("I{}", interpretation_idx)),
        format_goal_assignment(style, "M", m_m, m_p),
        format_goal_assignment(style, "P", p_m, p_p),
        format_goal_assignment(style, "S", s_m, s_p),
        format_goal_assignment(style, "Z", z_m, z_p),
    )
}

fn format_goal_assignment(style: ColorStyle, label: &str, mentsu: u8, pair: u8) -> String {
    format!(
        "{}{}{}{}{}",
        style.neutral(label),
        style.neutral("="),
        mentsu,
        style.neutral("/"),
        pair
    )
}

fn format_interpretation_lines_colored(
    interpretation_idx: usize,
    interp: &Decomposition,
    style: ColorStyle,
) -> Vec<String> {
    let mut lines = vec![format_interpretation_header_colored(
        interpretation_idx,
        interp,
        style,
    )];
    lines.extend(format_interpretation_detail_lines_colored(interp, style));
    lines
}

fn format_interpretation_detail_lines_colored(
    interp: &Decomposition,
    style: ColorStyle,
) -> Vec<String> {
    format_interpretation_detail_lines_with_width_colored(interp, detail_wrap_width(), style)
}

fn format_interpretation_detail_lines_with_width_colored(
    interp: &Decomposition,
    max_line_width: usize,
    style: ColorStyle,
) -> Vec<String> {
    let mut tokens = Vec::new();
    for group in &interp.groups {
        if group.interpretations.len() == 1 {
            let mut interp_tokens = Vec::new();
            let group_interp = &group.interpretations[0];
            for block in group_interp {
                let suit_idx = (group.tiles[0] / 9).min(3);
                interp_tokens.push(format_block_token_colored(block, suit_idx, style));
            }
            tokens.extend(interp_tokens);
        } else {
            let mut group_interp_strings = Vec::new();
            for group_interp in &group.interpretations {
                let mut interp_tokens = Vec::new();
                for block in group_interp {
                    let suit_idx = (group.tiles[0] / 9).min(3);
                    interp_tokens.push(format_block_token_colored(block, suit_idx, style));
                }
                group_interp_strings.push(interp_tokens.join(" "));
            }
            let group_token = format!(
                "{}{}{}",
                style.neutral("{"),
                group_interp_strings.join(" | "),
                style.neutral("}"),
            );
            tokens.push(group_token);
        }
    }

    if tokens.is_empty() {
        return vec![DETAIL_LINE_INDENT.to_string()];
    }

    wrap_block_tokens(&tokens, max_line_width)
        .into_iter()
        .map(|line| format!("{}{}", DETAIL_LINE_INDENT, line))
        .collect()
}

fn detail_wrap_width() -> usize {
    let min_width = DETAIL_LINE_INDENT.len() + 1;
    std::env::var("COLUMNS")
        .ok()
        .and_then(|value| value.parse::<usize>().ok())
        .filter(|width| *width >= min_width)
        .unwrap_or(DEFAULT_DETAIL_WRAP_WIDTH)
}

fn wrap_block_tokens(tokens: &[String], max_line_width: usize) -> Vec<String> {
    if tokens.is_empty() {
        return Vec::new();
    }

    let available_width = max_line_width.saturating_sub(DETAIL_LINE_INDENT.len());
    let mut lines = Vec::new();
    let mut current = String::new();

    for token in tokens {
        if current.is_empty() {
            current.push_str(token);
            continue;
        }

        if current.len() + 1 + token.len() <= available_width {
            current.push(' ');
            current.push_str(token);
        } else {
            lines.push(current);
            current = token.clone();
        }
    }

    if !current.is_empty() {
        lines.push(current);
    }

    lines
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

fn format_block(block: &Block, suit_idx: u8) -> String {
    let suffix = match suit_idx {
        0 => "m",
        1 => "p",
        2 => "s",
        3 => "z",
        _ => "",
    };
    match block {
        Block::Shuntsu(i) => format!("[{}{}{}{}]", i + 1, i + 2, i + 3, suffix),
        Block::Kotsu(i) => format!("[{}{}{}{}]", i + 1, i + 1, i + 1, suffix),
        Block::Pair(i) => format!("[{}{}{}]", i + 1, i + 1, suffix),
        Block::Ryanmen(a, b) => format!("({}{}{})", a + 1, b + 1, suffix),
        Block::Kanchan(a, b) => format!("({}{}{})", a + 1, b + 1, suffix),
        Block::Penchan(a, b) => format!("({}{}{})", a + 1, b + 1, suffix),
        Block::Isolated(i) => format!("({}{})", i + 1, suffix),
    }
}

fn format_block_token_colored(block: &Block, suit_idx: u8, style: ColorStyle) -> String {
    let block_text = format_block(block, suit_idx);
    let ukeire_count = block_ukeire(block, suit_idx).len();
    match block_annotation_count(block, ukeire_count) {
        Some(count) => {
            let count_text = if count > 0 {
                style.positive(count.to_string())
            } else {
                count.to_string()
            };
            format!(
                "{}{}{}{}",
                block_text,
                style.neutral("{"),
                count_text,
                style.neutral("}")
            )
        }
        None => block_text,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strip_ansi_sgr(text: &str) -> String {
        let mut out = String::with_capacity(text.len());
        let mut chars = text.chars().peekable();

        while let Some(ch) = chars.next() {
            if ch == '\u{1b}' && matches!(chars.peek(), Some('[')) {
                chars.next();
                for code_ch in chars.by_ref() {
                    if code_ch == 'm' {
                        break;
                    }
                }
                continue;
            }
            out.push(ch);
        }

        out
    }

    fn flatten_rendered_tokens(lines: &[String]) -> Vec<String> {
        lines
            .iter()
            .flat_map(|line| {
                line.split_whitespace()
                    .map(ToOwned::to_owned)
                    .collect::<Vec<_>>()
            })
            .collect()
    }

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
    fn interpretation_header_includes_index_and_suit_goals() {
        let tehai = hand("234456m123p789s11z").unwrap();
        let interpretations = analyze_hand(&tehai, 4, 1);

        let header = format_interpretation_header(1, &interpretations[0]);
        assert!(header.contains("I1 "));
        assert!(header.contains("M=2/0"));
        assert!(header.contains("P=1/0"));
        assert!(header.contains("S=1/0"));
        assert!(header.contains("Z=0/1"));
    }

    #[test]
    fn detail_lines_render_as_compact_wrapped_block_tokens() {
        let tehai = hand("2344556m123p789s1z").unwrap();
        let interpretations = analyze_hand(&tehai, 4, 1);

        let style = ColorStyle::disabled();
        let detail_lines = format_interpretation_detail_lines_colored(&interpretations[0], style);

        assert!(!detail_lines.is_empty());
        assert!(
            detail_lines
                .iter()
                .all(|line| line.starts_with(DETAIL_LINE_INDENT))
        );
    }

    #[test]
    fn colored_block_token_styles_annotation_braces_and_positive_count() {
        let token =
            format_block_token_colored(&Block::Isolated(0), 3, ColorStyle { enabled: true });
        assert!(token.starts_with("(1z)"));
        assert!(token.contains("\x1b[2;36m{\x1b[0m"));
        assert!(token.contains("\x1b[32m1\x1b[0m"));
        assert!(token.contains("\x1b[2;36m}\x1b[0m"));
    }

    #[test]
    fn disabled_style_output_has_no_ansi_sequences() {
        let tehai = hand("234456m123p789s11z").unwrap();
        let interpretations = analyze_hand(&tehai, 4, 1);

        let rendered =
            format_interpretation_lines_colored(1, &interpretations[0], ColorStyle::disabled());
        assert!(rendered.iter().all(|line| !line.contains("\x1b[")));
    }

    #[test]
    fn ansi_stripped_colored_output_matches_plain_output_semantics() {
        let tehai = hand("2344556m123p789s1z").unwrap();
        let interpretations = analyze_hand(&tehai, 4, 1);
        assert!(!interpretations.is_empty());

        for (idx, interp) in interpretations.iter().enumerate() {
            let plain =
                format_interpretation_lines_colored(idx + 1, interp, ColorStyle::disabled());
            let colored =
                format_interpretation_lines_colored(idx + 1, interp, ColorStyle { enabled: true });

            assert!(colored.iter().any(|line| line.contains("\x1b[")));
            let stripped: Vec<String> = colored.iter().map(|line| strip_ansi_sgr(line)).collect();
            assert_eq!(
                flatten_rendered_tokens(&stripped),
                flatten_rendered_tokens(&plain)
            );
        }
    }
}
