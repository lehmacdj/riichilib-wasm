//! Hand format conversions, usually only useful for testing and debugging.
//!
//! Note that all functions in this mod that take or produce strings are dealing
//! with tenhou.net/2 format tile description (like 0m 123z) instead of mjai (like
//! 5mr ESW).
//!
//! As an extra convenience for input, honor tiles may also be written as
//! literals. The winds are `E` `S` `W` `N` (`1z` through `4z`), and the
//! dragons accept any of three spellings, all meaning `5z` `6z` `7z`:
//!
//! | tile | mjai | color initial | color + `d` |
//! | ---- | ---- | ------------- | ----------- |
//! | `5z` haku (white)  | `P` | `Wh` | `Wd` |
//! | `6z` hatsu (green) | `F` | `G`  | `Gd` |
//! | `7z` chun (red)    | `C` | `R`  | `Rd` |
//!
//! Note that a bare `W` is the west wind, not the white dragon.

use crate::tile::Tile;
use crate::vec_ops::vec_add_assign;
use crate::{must_tile, tuz};

use anyhow::{Result, bail, ensure};

/// Spaces are allowed.
pub fn hand_with_aka(s: &str) -> Result<[u8; 37]> {
    // We will be using bytes instead of chars afterwards.
    ensure!(s.is_ascii(), "hand {s} contains non-ascii content");

    let mut ret = [0; 37];
    let mut stack = vec![];

    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        i += 1;

        match b {
            b'0'..=b'9' => stack.push((b - b'0') as usize),
            b'm' | b'p' | b's' | b'z' => {
                ensure!(!stack.is_empty(), "tile suit must follow a number");
                for t in stack.drain(..) {
                    ensure!(
                        b != b'z' || (1..=7).contains(&t),
                        "honor tiles must be numbered 1 through 7"
                    );
                    let idx = if t == 0 {
                        match b {
                            b'm' => tuz!(5mr),
                            b'p' => tuz!(5pr),
                            b's' => tuz!(5sr),
                            _ => bail!("unexpected byte {b}"),
                        }
                    } else {
                        let kind = match b {
                            b'm' => 0,
                            b'p' => 1,
                            b's' => 2,
                            b'z' => 3,
                            _ => unreachable!(),
                        };
                        kind * 9 + t - 1
                    };
                    ret[idx] = u8::checked_add(ret[idx], 1)
                        .ok_or_else(|| anyhow::anyhow!("too many copies of a tile"))?;
                }
            }
            b'E' | b'S' | b'W' | b'N' | b'P' | b'F' | b'C' | b'G' | b'R' => {
                ensure!(
                    stack.is_empty(),
                    "hand {s} has numbers before honor literal {}",
                    b as char,
                );

                let idx = match b {
                    b'E' => tuz!(E),
                    b'S' => tuz!(S),
                    b'N' => tuz!(N),
                    b'P' => tuz!(P),
                    b'F' => tuz!(F),
                    b'C' => tuz!(C),
                    // `Wh` and `Wd` are the white dragon, a bare `W` is the
                    // west wind.
                    b'W' => match bytes.get(i) {
                        Some(b'h' | b'd') => {
                            i += 1;
                            tuz!(P)
                        }
                        _ => tuz!(W),
                    },
                    // `G` and `R` also accept the `Gd` and `Rd` spellings.
                    b'G' => {
                        i += usize::from(bytes.get(i) == Some(&b'd'));
                        tuz!(F)
                    }
                    b'R' => {
                        i += usize::from(bytes.get(i) == Some(&b'd'));
                        tuz!(C)
                    }
                    _ => unreachable!(),
                };
                ret[idx] = u8::checked_add(ret[idx], 1)
                    .ok_or_else(|| anyhow::anyhow!("too many copies of a tile"))?;
            }
            b' ' | b'\t' | b'\n' => (),
            _ => bail!("unexpected character '{}' in tile notation", char::from(b)),
        };
    }

    ensure!(stack.is_empty(), "tile numbers must be followed by a suit");
    for (i, &count) in ret[..34].iter().enumerate() {
        let red = [4, 13, 22]
            .iter()
            .position(|&five| five == i)
            .map_or(0, |suit| ret[34 + suit]);
        ensure!(
            u16::from(count) + u16::from(red) <= 4,
            "a tile cannot have more than four copies, including red fives"
        );
    }
    Ok(ret)
}

/// Spaces are allowed.
pub fn hand(s: &str) -> Result<[u8; 34]> {
    let mut ret = [0; 34];
    let hand = hand_with_aka(s)?;
    vec_add_assign(&mut ret, &hand);
    ret[tuz!(5m)] += hand[tuz!(5mr)];
    ret[tuz!(5p)] += hand[tuz!(5pr)];
    ret[tuz!(5s)] += hand[tuz!(5sr)];

    Ok(ret)
}

#[must_use]
pub fn tile37_to_vec(tiles: &[u8; 37]) -> Vec<Tile> {
    let mut ret = vec![];
    tiles
        .iter()
        .enumerate()
        .filter(|&(_, &count)| count > 0)
        .for_each(|(tid, &count)| {
            if tid < 34 {
                ret.resize(ret.len() + count as usize, must_tile!(tid));
            } else {
                ret.push(must_tile!(tid));
            }
        });
    ret
}

#[must_use]
pub fn tile34_to_vec(tiles: &[u8; 34]) -> Vec<Tile> {
    let mut ret = vec![];
    tiles
        .iter()
        .enumerate()
        .filter(|&(_, &count)| count > 0)
        .for_each(|(tid, &count)| {
            ret.resize(ret.len() + count as usize, must_tile!(tid));
        });
    ret
}

#[must_use]
pub fn tiles_to_string(tiles: &[u8; 34], aka: [bool; 3]) -> String {
    let suhai = tiles[..3 * 9]
        .chunks_exact(9)
        .enumerate()
        .map(|(kind, chunk)| {
            let mut partial = String::new();
            let mut not_empty = false;
            chunk
                .iter()
                .enumerate()
                .filter(|&(_, &count)| count > 0)
                .for_each(|(num, &count)| {
                    let literal_num = num + 1;
                    if literal_num == 5 && aka[kind] {
                        partial.push('0');
                        partial += &literal_num.to_string().repeat(count as usize - 1);
                    } else {
                        partial += &literal_num.to_string().repeat(count as usize);
                    }
                    not_empty = true;
                });

            if not_empty {
                let c = match kind {
                    0 => 'm',
                    1 => 'p',
                    2 => 's',
                    _ => unreachable!(),
                };
                partial.push(c);
            }
            partial
        })
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ");

    let jihai: String = tiles[3 * 9..]
        .iter()
        .enumerate()
        .filter(|&(_, &count)| count > 0)
        .map(|(num, &count)| (num + 1).to_string().repeat(count as usize))
        .collect();

    if jihai.is_empty() {
        suhai
    } else {
        format!("{suhai} {jihai}z")
    }
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn parse() {
        assert_eq!(
            hand("1111m 333p 222s 444z").unwrap(),
            [
                4, 0, 0, 0, 0, 0, 0, 0, 0, // m
                0, 0, 3, 0, 0, 0, 0, 0, 0, // p
                0, 3, 0, 0, 0, 0, 0, 0, 0, // s
                0, 0, 0, 3, 0, 0, 0, // z
            ]
        );

        assert_eq!(
            hand_with_aka("22334450m234p2s3s4s").unwrap(),
            [
                0, 2, 2, 2, 1, 0, 0, 0, 0, // m
                0, 1, 1, 1, 0, 0, 0, 0, 0, // p
                0, 1, 1, 1, 0, 0, 0, 0, 0, // s
                0, 0, 0, 0, 0, 0, 0, // z
                1, 0, 0, // a
            ]
        );

        assert_eq!(
            hand("456m 6p 7899p 77z 987s 9p").unwrap(),
            [
                0, 0, 0, 1, 1, 1, 0, 0, 0, // m
                0, 0, 0, 0, 0, 1, 1, 1, 3, // p
                0, 0, 0, 0, 0, 0, 1, 1, 1, // s
                0, 0, 0, 0, 0, 0, 2, // z
            ]
        );
    }

    #[test]
    fn parse_honor_literals() {
        // E S W N are 1z-4z; the dragons 5z-7z have three spellings each.
        assert_eq!(hand("ESWNPFC").unwrap(), hand("1234567z").unwrap());
        assert_eq!(hand("ESWNWhGR").unwrap(), hand("1234567z").unwrap());
        assert_eq!(hand("ESWNWdGdRd").unwrap(), hand("1234567z").unwrap());

        assert_eq!(
            hand("123m EEE WW RRR Wh").unwrap(),
            [
                1, 1, 1, 0, 0, 0, 0, 0, 0, // m
                0, 0, 0, 0, 0, 0, 0, 0, 0, // p
                0, 0, 0, 0, 0, 0, 0, 0, 0, // s
                3, 0, 2, 0, 1, 0, 3, // z
            ]
        );

        // Mixing the two notations, and `W` right before a `Wh`.
        assert_eq!(hand("11z W Wh 7z").unwrap(), hand("113z 5z 7z").unwrap());

        assert_eq!(
            hand_with_aka("0m EE").unwrap(),
            [
                0, 0, 0, 0, 0, 0, 0, 0, 0, // m
                0, 0, 0, 0, 0, 0, 0, 0, 0, // p
                0, 0, 0, 0, 0, 0, 0, 0, 0, // s
                2, 0, 0, 0, 0, 0, 0, // z
                1, 0, 0, // a
            ]
        );

        // The spellings may be mixed freely, including within one dragon.
        assert_eq!(hand("P Wh Wd").unwrap(), hand("555z").unwrap());
        assert_eq!(hand("C R Rd F G Gd").unwrap(), hand("666777z").unwrap());

        hand("3E").unwrap_err();
        hand("h").unwrap_err();
        hand("d").unwrap_err();
        hand("e").unwrap_err();
        // `d` only attaches to the color initials, not to the winds.
        hand("Ed").unwrap_err();
    }

    #[test]
    fn string() {
        assert_eq!(
            tiles_to_string(
                &[
                    0, 0, 2, 0, 1, 1, 1, 0, 0, // m
                    0, 0, 1, 1, 1, 1, 1, 1, 0, // p
                    0, 0, 0, 0, 0, 1, 1, 1, 0, // s
                    0, 0, 0, 0, 0, 0, 0, // z
                ],
                [true, false, false]
            ),
            "33067m 345678p 678s"
        );
    }
}
