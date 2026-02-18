use riichi::algo::shanten;
use riichi::algo::structure::{Block, HandInterpretation, analyze_hand};
use riichi::hand::hand;
use std::cmp::Reverse;
use std::env;
use std::io::{self, IsTerminal};

const DEFAULT_DETAIL_WRAP_WIDTH: usize = 100;
const DETAIL_LINE_INDENT: &str = "  ";

const HELP_TEXT: &str = "\
Usage: analyze_hand <hand_string>
Example: analyze_hand 234456m123p789s11z

Legend:
  Header: I# N-shanten yuukouda=<n> M=a/b P=c/d S=e/f Z=g/h
    I#: interpretation index in optimal decomposition set.
    N-shanten: hand-level shanten for this interpretation/hand state.
    yuukouda=<n>: hand-level count of discards preserving best achievable shanten.
    M/P/S/Z=a/b: suit goals (mentsu_goal/pair_goal) for man/pin/sou/honors.
  Detail tokens: [block] or (block), optional {n}
    {n}: block-local ukeire count for that block only (not a hand total).
  Color (TTY default only):
    emphasis (bold): interpretation id and N-shanten.
    positive (green): yuukouda and nonzero {n}.
    neutral (dim/cyan): labels and separators (=, /, braces).
";

#[derive(Debug, Clone, Copy)]
struct ColorStyle {
    enabled: bool,
}

impl ColorStyle {
    fn detect() -> Self {
        let is_tty = io::stdout().is_terminal();
        let term = env::var("TERM").ok();
        let no_color = env::var_os("NO_COLOR").is_some();
        let clicolor = env::var("CLICOLOR").ok();
        let clicolor_force = env::var("CLICOLOR_FORCE").ok();
        Self {
            enabled: Self::detect_enabled(
                is_tty,
                term.as_deref(),
                no_color,
                clicolor.as_deref(),
                clicolor_force.as_deref(),
            ),
        }
    }

    #[cfg(test)]
    fn disabled() -> Self {
        Self { enabled: false }
    }

    fn detect_enabled(
        is_tty: bool,
        term: Option<&str>,
        no_color: bool,
        clicolor: Option<&str>,
        clicolor_force: Option<&str>,
    ) -> bool {
        if no_color {
            return false;
        }

        let force_color = Self::is_forced(clicolor_force);
        if force_color {
            return true;
        }

        if !is_tty {
            return false;
        }

        if Self::is_zero(clicolor) {
            return false;
        }

        !matches!(term, Some("dumb") | Some(""))
    }

    fn is_zero(value: Option<&str>) -> bool {
        matches!(value, Some("0"))
    }

    fn is_forced(value: Option<&str>) -> bool {
        matches!(value, Some(v) if v != "0")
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
    let args: Vec<String> = env::args().collect();
    if args.len() < 2 || is_help_flag(args.get(1)) {
        println!("{}", HELP_TEXT);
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

    let color_style = ColorStyle::detect();
    for (i, interp) in interpretations.iter().enumerate() {
        for line in format_interpretation_lines_colored(
            i + 1,
            global_shanten,
            yuukouda.len(),
            interp,
            color_style,
        ) {
            println!("{}", line);
        }
    }
}

fn is_help_flag(arg: Option<&String>) -> bool {
    matches!(arg.map(String::as_str), Some("-h") | Some("--help"))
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

#[cfg(test)]
fn format_interpretation_header(
    interpretation_idx: usize,
    shanten: i8,
    yuukouda_count: usize,
    interp: &riichi::algo::structure::HandInterpretation,
) -> String {
    format_interpretation_header_colored(
        interpretation_idx,
        shanten,
        yuukouda_count,
        interp,
        ColorStyle::disabled(),
    )
}

fn format_interpretation_header_colored(
    interpretation_idx: usize,
    shanten: i8,
    yuukouda_count: usize,
    interp: &riichi::algo::structure::HandInterpretation,
    style: ColorStyle,
) -> String {
    let [(m_m, m_p, _), (p_m, p_p, _), (s_m, s_p, _), (z_m, z_p, _)] = interp.suits;
    let yuukouda_count_text = if yuukouda_count > 0 {
        style.positive(yuukouda_count.to_string())
    } else {
        yuukouda_count.to_string()
    };
    format!(
        "{} {} {}{}{} {} {} {} {}",
        style.emphasis(format!("I{}", interpretation_idx)),
        style.emphasis(format!("{}-shanten", shanten)),
        style.neutral("yuukouda"),
        style.neutral("="),
        yuukouda_count_text,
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

#[cfg(test)]
fn format_interpretation_lines(
    interpretation_idx: usize,
    shanten: i8,
    yuukouda_count: usize,
    interp: &HandInterpretation,
) -> Vec<String> {
    format_interpretation_lines_colored(
        interpretation_idx,
        shanten,
        yuukouda_count,
        interp,
        ColorStyle::disabled(),
    )
}

fn format_interpretation_lines_colored(
    interpretation_idx: usize,
    shanten: i8,
    yuukouda_count: usize,
    interp: &HandInterpretation,
    style: ColorStyle,
) -> Vec<String> {
    let mut lines = vec![format_interpretation_header_colored(
        interpretation_idx,
        shanten,
        yuukouda_count,
        interp,
        style,
    )];
    lines.extend(format_interpretation_detail_lines_colored(interp, style));
    lines
}

#[cfg(test)]
fn format_interpretation_detail_lines(interp: &HandInterpretation) -> Vec<String> {
    format_interpretation_detail_lines_with_width_colored(
        interp,
        detail_wrap_width(),
        ColorStyle::disabled(),
    )
}

fn format_interpretation_detail_lines_colored(
    interp: &HandInterpretation,
    style: ColorStyle,
) -> Vec<String> {
    format_interpretation_detail_lines_with_width_colored(interp, detail_wrap_width(), style)
}

#[cfg(test)]
fn format_interpretation_detail_lines_with_width(
    interp: &HandInterpretation,
    max_line_width: usize,
) -> Vec<String> {
    format_interpretation_detail_lines_with_width_colored(
        interp,
        max_line_width,
        ColorStyle::disabled(),
    )
}

fn format_interpretation_detail_lines_with_width_colored(
    interp: &HandInterpretation,
    max_line_width: usize,
    style: ColorStyle,
) -> Vec<String> {
    let mut block_entries = Vec::new();
    for (suit_idx, (_mg, _pg, partition)) in interp.suits.iter().enumerate() {
        for block in &partition.blocks {
            let suit_idx = suit_idx as u8;
            block_entries.push((
                block_progress_ordering_input(block, suit_idx),
                format_block_token_colored(block, suit_idx, style),
            ));
        }
    }
    block_entries.sort_by_key(|(ordering, _token)| ordering.sort_key());
    let block_tokens: Vec<String> = block_entries
        .into_iter()
        .map(|(_ordering, token)| token)
        .collect();

    if block_tokens.is_empty() {
        return vec![DETAIL_LINE_INDENT.to_string()];
    }

    wrap_block_tokens(&block_tokens, max_line_width)
        .into_iter()
        .map(|line| format!("{}{}", DETAIL_LINE_INDENT, line))
        .collect()
}

fn detail_wrap_width() -> usize {
    let min_width = DETAIL_LINE_INDENT.len() + 1;
    env::var("COLUMNS")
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
        canonical_key: format_block(block, suit_idx),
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

#[cfg(test)]
fn format_block_token(block: &Block, suit_idx: u8) -> String {
    format_block_token_colored(block, suit_idx, ColorStyle::disabled())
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
    fn help_flag_detection_matches_short_and_long_forms() {
        assert!(is_help_flag(Some(&"-h".to_string())));
        assert!(is_help_flag(Some(&"--help".to_string())));
        assert!(!is_help_flag(Some(&"234456m123p789s11z".to_string())));
        assert!(!is_help_flag(None));
    }

    #[test]
    fn help_text_includes_compact_legend_tokens() {
        assert!(HELP_TEXT.contains("I#"));
        assert!(HELP_TEXT.contains("N-shanten"));
        assert!(HELP_TEXT.contains("yuukouda=<n>"));
        assert!(HELP_TEXT.contains("M=a/b P=c/d S=e/f Z=g/h"));
        assert!(HELP_TEXT.contains("{n}"));
    }

    #[test]
    fn help_text_documents_color_and_metric_scope_semantics() {
        assert!(HELP_TEXT.contains("Color (TTY default only):"));
        assert!(HELP_TEXT.contains("emphasis (bold)"));
        assert!(HELP_TEXT.contains("positive (green)"));
        assert!(HELP_TEXT.contains("neutral (dim/cyan)"));
        assert!(HELP_TEXT.contains("hand-level"));
        assert!(HELP_TEXT.contains("block-local"));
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
    fn interpretation_output_excludes_deprecated_local_ukeire_total_line() {
        let tehai = hand("234456m123p789s11z").unwrap();
        let count: u8 = tehai.iter().sum();
        let len_div3 = count / 3;
        let shanten = shanten::calc_all(&tehai, len_div3);
        let (_, yuukouda) = get_tile_efficiency(&tehai, count, shanten);
        let interpretations = analyze_hand(&tehai, len_div3);

        let rendered = format_interpretation_lines(1, shanten, yuukouda.len(), &interpretations[0]);
        assert!(
            rendered
                .iter()
                .all(|line| !line.contains("Block-local ukeire total"))
        );
    }

    #[test]
    fn detail_lines_render_as_compact_wrapped_block_tokens() {
        let tehai = hand("2344556m123p789s1z").unwrap();
        let len_div3 = tehai.iter().sum::<u8>() / 3;
        let interpretations = analyze_hand(&tehai, len_div3);

        let detail_lines = format_interpretation_detail_lines(&interpretations[0]);

        assert!(!detail_lines.is_empty());
        assert!(
            detail_lines
                .iter()
                .all(|line| line.starts_with(DETAIL_LINE_INDENT))
        );
        assert!(detail_lines.iter().all(|line| !line.contains("Man")
            && !line.contains("Pin")
            && !line.contains("Sou")
            && !line.contains("Jihai")));
    }

    #[test]
    fn multi_interpretation_sample_enforces_compact_layout_contract() {
        let tehai = hand("2344556m123p789s1z").unwrap();
        let count: u8 = tehai.iter().sum();
        let len_div3 = count / 3;
        let shanten = shanten::calc_all(&tehai, len_div3);
        let (_, yuukouda) = get_tile_efficiency(&tehai, count, shanten);
        let interpretations = analyze_hand(&tehai, len_div3);

        assert!(interpretations.len() > 1);

        for (idx, interp) in interpretations.iter().enumerate() {
            let header = format_interpretation_header(idx + 1, shanten, yuukouda.len(), interp);
            assert!(header.contains(&format!("I{} ", idx + 1)));
            assert!(header.contains("-shanten"));
            assert!(header.contains("yuukouda="));
            assert!(header.contains("M="));
            assert!(header.contains("P="));
            assert!(header.contains("S="));
            assert!(header.contains("Z="));

            let default_width_lines = format_interpretation_detail_lines(interp);
            assert!(!default_width_lines.is_empty());
            assert!(
                default_width_lines
                    .iter()
                    .all(|line| line.starts_with(DETAIL_LINE_INDENT))
            );
            assert!(default_width_lines.iter().all(|line| !line.contains("Man")
                && !line.contains("Pin")
                && !line.contains("Sou")
                && !line.contains("Jihai")
                && !line.contains("{0}")));

            let wrapped_lines = format_interpretation_detail_lines_with_width(interp, 20);
            let wrapped_tokens: Vec<String> = wrapped_lines
                .iter()
                .flat_map(|line| {
                    line.strip_prefix(DETAIL_LINE_INDENT)
                        .unwrap_or(line.as_str())
                        .split_whitespace()
                        .map(ToOwned::to_owned)
                        .collect::<Vec<_>>()
                })
                .collect();

            let mut expected_entries: Vec<(BlockProgressOrderingInput, String)> = interp
                .suits
                .iter()
                .enumerate()
                .flat_map(|(suit_idx, (_mg, _pg, partition))| {
                    partition.blocks.iter().map(move |block| {
                        let suit_idx = suit_idx as u8;
                        (
                            block_progress_ordering_input(block, suit_idx),
                            format_block_token(block, suit_idx),
                        )
                    })
                })
                .collect();
            expected_entries.sort_by_key(|(ordering, _token)| ordering.sort_key());
            let expected_tokens: Vec<String> = expected_entries
                .into_iter()
                .map(|(_ordering, token)| token)
                .collect();

            assert_eq!(wrapped_tokens, expected_tokens);
        }
    }

    #[test]
    fn single_interpretation_sample_enforces_compact_layout_contract() {
        let tehai = hand("234456m123p789s11z").unwrap();
        let count: u8 = tehai.iter().sum();
        let len_div3 = count / 3;
        let shanten = shanten::calc_all(&tehai, len_div3);
        let (_, yuukouda) = get_tile_efficiency(&tehai, count, shanten);
        let interpretations = analyze_hand(&tehai, len_div3);

        assert_eq!(interpretations.len(), 1);

        let interp = &interpretations[0];
        let header = format_interpretation_header(1, shanten, yuukouda.len(), interp);
        assert!(header.contains("I1 "));
        assert!(header.contains("-shanten"));
        assert!(header.contains("yuukouda="));
        assert!(header.contains("M="));
        assert!(header.contains("P="));
        assert!(header.contains("S="));
        assert!(header.contains("Z="));

        let default_width_lines = format_interpretation_detail_lines(interp);
        assert!(!default_width_lines.is_empty());
        assert!(
            default_width_lines
                .iter()
                .all(|line| line.starts_with(DETAIL_LINE_INDENT))
        );
        assert!(default_width_lines.iter().all(|line| {
            !line.contains("Man")
                && !line.contains("Pin")
                && !line.contains("Sou")
                && !line.contains("Jihai")
                && !line.contains("{0}")
        }));

        let wrapped_lines = format_interpretation_detail_lines_with_width(interp, 20);
        assert!(wrapped_lines.iter().all(|line| line.len() <= 20));
        let wrapped_tokens: Vec<String> = wrapped_lines
            .iter()
            .flat_map(|line| {
                line.strip_prefix(DETAIL_LINE_INDENT)
                    .unwrap_or(line.as_str())
                    .split_whitespace()
                    .map(ToOwned::to_owned)
                    .collect::<Vec<_>>()
            })
            .collect();

        let mut expected_entries: Vec<(BlockProgressOrderingInput, String)> = interp
            .suits
            .iter()
            .enumerate()
            .flat_map(|(suit_idx, (_mg, _pg, partition))| {
                partition.blocks.iter().map(move |block| {
                    let suit_idx = suit_idx as u8;
                    (
                        block_progress_ordering_input(block, suit_idx),
                        format_block_token(block, suit_idx),
                    )
                })
            })
            .collect();
        expected_entries.sort_by_key(|(ordering, _token)| ordering.sort_key());
        let expected_tokens: Vec<String> = expected_entries
            .into_iter()
            .map(|(_ordering, token)| token)
            .collect();

        assert_eq!(wrapped_tokens, expected_tokens);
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

    #[test]
    fn isolated_block_includes_suit_suffix() {
        assert_eq!(format_block(&Block::Isolated(0), 0), "(1m)");
        assert_eq!(format_block(&Block::Isolated(0), 1), "(1p)");
        assert_eq!(format_block(&Block::Isolated(0), 2), "(1s)");
        assert_eq!(format_block(&Block::Isolated(0), 3), "(1z)");
    }

    #[test]
    fn block_tokens_render_compact_ukeire_annotations() {
        assert_eq!(format_block_token(&Block::Shuntsu(1), 0), "[234m]");
        assert_eq!(format_block_token(&Block::Pair(4), 0), "[55m]{1}");
        assert_eq!(format_block_token(&Block::Isolated(0), 3), "(1z){1}");
    }

    #[test]
    fn wrapping_keeps_tokens_atomic_for_narrow_widths() {
        let tokens = vec![
            "(46m){1}".to_string(),
            "[55m]{1}".to_string(),
            "(1z){1}".to_string(),
            "[234m]".to_string(),
        ];

        let wrapped = wrap_block_tokens(&tokens, 14);

        assert_eq!(wrapped, tokens);
    }

    #[test]
    fn narrow_terminal_detail_wrapping_preserves_atomic_tokens() {
        let tehai = hand("2344556m123p789s1z").unwrap();
        let len_div3 = tehai.iter().sum::<u8>() / 3;
        let interpretations = analyze_hand(&tehai, len_div3);

        let mut expected_entries: Vec<(BlockProgressOrderingInput, String)> = interpretations[0]
            .suits
            .iter()
            .enumerate()
            .flat_map(|(suit_idx, (_mg, _pg, partition))| {
                partition.blocks.iter().map(move |block| {
                    let suit_idx = suit_idx as u8;
                    (
                        block_progress_ordering_input(block, suit_idx),
                        format_block_token(block, suit_idx),
                    )
                })
            })
            .collect();
        expected_entries.sort_by_key(|(ordering, _token)| ordering.sort_key());
        let expected_tokens: Vec<String> = expected_entries
            .into_iter()
            .map(|(_ordering, token)| token)
            .collect();

        let detail_lines = format_interpretation_detail_lines_with_width(&interpretations[0], 20);
        assert!(detail_lines.iter().all(|line| line.len() <= 20));
        let observed_tokens: Vec<String> = detail_lines
            .iter()
            .flat_map(|line| {
                line.strip_prefix(DETAIL_LINE_INDENT)
                    .unwrap_or(line.as_str())
                    .split_whitespace()
                    .map(ToOwned::to_owned)
                    .collect::<Vec<_>>()
            })
            .collect();

        assert_eq!(observed_tokens, expected_tokens);
    }

    #[test]
    fn colored_header_highlights_emphasis_positive_and_neutral_segments() {
        let tehai = hand("234456m123p789s11z").unwrap();
        let count: u8 = tehai.iter().sum();
        let len_div3 = count / 3;
        let shanten = shanten::calc_all(&tehai, len_div3);
        let (_, yuukouda) = get_tile_efficiency(&tehai, count, shanten);
        let interpretations = analyze_hand(&tehai, len_div3);

        let colored = format_interpretation_header_colored(
            1,
            shanten,
            yuukouda.len(),
            &interpretations[0],
            ColorStyle { enabled: true },
        );
        assert!(colored.contains("\x1b[1mI1\x1b[0m"));
        assert!(colored.contains(&format!("\x1b[1m{}-shanten\x1b[0m", shanten)));
        assert!(colored.contains("\x1b[2;36myuukouda\x1b[0m"));
        assert!(colored.contains("\x1b[32m"));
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
    fn color_detection_disables_for_non_tty_without_force() {
        assert!(!ColorStyle::detect_enabled(
            false,
            Some("xterm-256color"),
            false,
            None,
            None
        ));
    }

    #[test]
    fn color_detection_disables_when_no_color_is_set() {
        assert!(!ColorStyle::detect_enabled(
            true,
            Some("xterm-256color"),
            true,
            None,
            None
        ));
    }

    #[test]
    fn color_detection_disables_when_clicolor_is_zero() {
        assert!(!ColorStyle::detect_enabled(
            true,
            Some("xterm-256color"),
            false,
            Some("0"),
            None
        ));
    }

    #[test]
    fn color_detection_force_overrides_non_tty_and_term() {
        assert!(ColorStyle::detect_enabled(
            false,
            Some("dumb"),
            false,
            Some("0"),
            Some("1")
        ));
    }

    #[test]
    fn disabled_style_output_has_no_ansi_sequences() {
        let tehai = hand("234456m123p789s11z").unwrap();
        let count: u8 = tehai.iter().sum();
        let len_div3 = count / 3;
        let shanten = shanten::calc_all(&tehai, len_div3);
        let (_, yuukouda) = get_tile_efficiency(&tehai, count, shanten);
        let interpretations = analyze_hand(&tehai, len_div3);

        let rendered = format_interpretation_lines_colored(
            1,
            shanten,
            yuukouda.len(),
            &interpretations[0],
            ColorStyle::disabled(),
        );
        assert!(rendered.iter().all(|line| !line.contains("\x1b[")));
    }

    #[test]
    fn ansi_stripped_colored_output_matches_plain_output_semantics() {
        let tehai = hand("2344556m123p789s1z").unwrap();
        let count: u8 = tehai.iter().sum();
        let len_div3 = count / 3;
        let shanten = shanten::calc_all(&tehai, len_div3);
        let (_, yuukouda) = get_tile_efficiency(&tehai, count, shanten);
        let interpretations = analyze_hand(&tehai, len_div3);
        assert!(!interpretations.is_empty());

        for (idx, interp) in interpretations.iter().enumerate() {
            let plain = format_interpretation_lines_colored(
                idx + 1,
                shanten,
                yuukouda.len(),
                interp,
                ColorStyle::disabled(),
            );
            let colored = format_interpretation_lines_colored(
                idx + 1,
                shanten,
                yuukouda.len(),
                interp,
                ColorStyle { enabled: true },
            );

            assert!(colored.iter().any(|line| line.contains("\x1b[")));
            let stripped: Vec<String> = colored.iter().map(|line| strip_ansi_sgr(line)).collect();
            assert_eq!(
                flatten_rendered_tokens(&stripped),
                flatten_rendered_tokens(&plain)
            );
        }
    }
}
