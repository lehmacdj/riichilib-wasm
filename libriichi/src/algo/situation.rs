//! What is known about a hand: the hand itself, the winds, which
//! tiles are out of the wall, and how many draws are left.
//!
//! Every analysis reads the same facts — the shape tree, the
//! value of its readings and the exact discard search alike — so
//! they are parsed and checked once, here, and each analysis
//! reads its own view of them: the unseen pool tile by tile with
//! red fives apart for the discard search, dora as the tiles they
//! make dora, the reds the hand holds for pricing.

use super::structure::Draws;
use super::yaku::Context;
use crate::hand::hand_with_aka;
use crate::tile::Tile;
use anyhow::{Context as _, Result, bail, ensure};
use std::fmt;

/// Draws a hand has at most: turn 1's, all but the first of its
/// eighteen. What a situation that does not say is taken to have.
pub const MOST_DRAWS_LEFT: u8 = 17;

/// Tile counts with the red fives apart: 0-33 as everywhere, then
/// the red 5m, 5p and 5s.
pub type Counts = [u8; 37];

/// The situation's facts as text, before they are parsed: the
/// form a JSON request and the command line both hold them in.
#[derive(Debug, Clone, Copy, Default)]
pub struct Fields<'a> {
    pub hand: &'a str,
    /// Other known tiles, excluding the hand and the indicators.
    pub visible: &'a str,
    pub dora_indicators: &'a str,
    /// The exact unseen pool, already excluding all known tiles.
    pub pool: Option<&'a str>,
    pub seat: Option<&'a str>,
    pub round: Option<&'a str>,
    /// Red fives in play, per suit (m, p, s).
    pub red_fives: [u8; 3],
    /// Own draws left in the hand. Absent: [`MOST_DRAWS_LEFT`].
    pub draws_left: Option<u8>,
}

impl Fields<'_> {
    /// The situation these fields describe, checked.
    pub fn parse(&self) -> Result<Situation> {
        let hand = hand_with_aka(self.hand).context("invalid hand")?;
        let visible = hand_with_aka(self.visible).context("invalid visible tiles")?;
        let indicators = hand_with_aka(self.dora_indicators).context("invalid dora_indicators")?;
        let pool = self
            .pool
            .map(|text| hand_with_aka(text).context("invalid pool"))
            .transpose()?;
        let seat = self.seat.map(wind).transpose()?;
        let round = self.round.map(wind).transpose()?;
        Situation::new(&Known {
            hand,
            visible,
            indicators,
            pool,
            red_fives: self.red_fives,
            seat,
            round,
            draws_left: self.draws_left.unwrap_or(MOST_DRAWS_LEFT),
        })
    }
}

/// The situation's facts as tile counts, before they are checked.
#[derive(Debug, Clone, Copy)]
pub struct Known {
    pub hand: Counts,
    /// Other known tiles, excluding the hand and the indicators.
    pub visible: Counts,
    pub indicators: Counts,
    /// The exact unseen pool, already excluding all known tiles.
    pub pool: Option<Counts>,
    /// Red fives in play, per suit (m, p, s).
    pub red_fives: [u8; 3],
    /// Seat and round winds, as tile ids.
    pub seat: Option<u8>,
    pub round: Option<u8>,
    /// Own draws left in the hand.
    pub draws_left: u8,
}

/// What is known about a hand, checked: no tile is accounted for
/// more often than it exists, and the unseen pool is what is left.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Situation {
    hand: Counts,
    /// Every tile not yet seen: the stock less the hand, the
    /// visible tiles and the indicators, or the exact pool given.
    unseen: Counts,
    /// Dora indicators, as tile ids with red fives apart.
    indicators: Vec<u8>,
    /// Seat and round winds, as tile ids. Absent, that wind is
    /// nobody's: it scores no yakuhai and no pair fu.
    seat: Option<u8>,
    round: Option<u8>,
    draws_left: u8,
}

impl Situation {
    /// The one checked constructor.
    pub fn new(known: &Known) -> Result<Self> {
        ensure!(
            known.red_fives.iter().all(|&n| n <= 4),
            "each suit can have at most four red fives"
        );
        ensure!(
            count(&known.indicators) <= 5,
            "at most five dora indicators are allowed"
        );
        ensure!(
            known.draws_left <= MOST_DRAWS_LEFT,
            "draws_left must be at most {MOST_DRAWS_LEFT}, turn 1's"
        );
        let mut stock = [4; 37];
        for (suit, five) in [4, 13, 22].into_iter().enumerate() {
            stock[five] -= known.red_fives[suit];
            stock[34 + suit] = known.red_fives[suit];
        }
        let mut available = [0; 37];
        for id in 0..37 {
            let held = known_copies(id, &known.hand, &known.visible, &known.indicators, &stock)?;
            available[id] = stock[id] - held;
        }
        let unseen = if let Some(pool) = known.pool {
            for id in 0..37 {
                ensure!(
                    pool[id] <= available[id],
                    "pool has {} {} but only {} remain unseen beside the hand, visible \
                     tiles and dora_indicators",
                    pool[id],
                    tile_name(id),
                    available[id]
                );
            }
            pool
        } else {
            available
        };
        for wind in [known.seat, known.round].into_iter().flatten() {
            ensure!(
                (27..31).contains(&wind),
                "seat and round must be wind tiles"
            );
        }
        Ok(Self {
            hand: known.hand,
            unseen,
            indicators: (0..37_u8)
                .flat_map(|id| std::iter::repeat_n(id, known.indicators[id as usize].into()))
                .collect(),
            seat: known.seat,
            round: known.round,
            draws_left: known.draws_left,
        })
    }

    /// The hand, with red fives apart.
    pub const fn hand(&self) -> &Counts {
        &self.hand
    }

    /// The hand, a red five counted as a five.
    pub fn tehai(&self) -> [u8; 34] {
        plain(&self.hand)
    }

    /// Every tile not yet seen, with red fives apart.
    pub const fn unseen(&self) -> &Counts {
        &self.unseen
    }

    /// The seat and round winds, as tile ids.
    pub const fn seat(&self) -> Option<u8> {
        self.seat
    }

    pub const fn round(&self) -> Option<u8> {
        self.round
    }

    /// Copies of each tile that are dora: one per indicator
    /// pointing at it.
    pub fn dora(&self) -> [u8; 34] {
        dora_of(&self.indicators)
    }

    /// Red fives the hand holds, per suit (m, p, s).
    pub const fn red_held(&self) -> [u8; 3] {
        [self.hand[34], self.hand[35], self.hand[36]]
    }

    /// Own draws left in the hand.
    pub const fn draws_left(&self) -> u8 {
        self.draws_left
    }

    /// Own draws the hand can still make: those left, or the
    /// unseen pool if it holds fewer. Every analysis reads its
    /// horizon from this one number.
    pub fn available(&self) -> u8 {
        count(&self.unseen).min(self.draws_left.into()) as u8
    }

    /// The draws the hand's odds are asked over: every unseen
    /// tile live, a red five counted as a five, over the draws
    /// [`available`](Self::available).
    pub fn draws(&self) -> Draws {
        let live = plain(&self.unseen);
        let tiles = count(&self.hand);
        let discard_first = tiles % 3 == 2;
        Draws {
            live,
            unseen: count(&self.unseen),
            horizon: self.available(),
            discard_first,
            held: (if discard_first { tiles - 1 } else { tiles }) as u8,
        }
    }

    /// The yaku context of this situation, for a hand that will
    /// stay closed or not.
    pub const fn context(&self, closed: bool) -> Context {
        Context {
            closed,
            seat: self.seat,
            round: self.round,
        }
    }
}

/// More copies of a tile accounted for than exist: the hand, the
/// visible tiles and the indicators together, or a red five beyond
/// the inventory. It reads `too many {name}: {sources}, but
/// {limit}`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TooMany {
    /// The tile, red fives apart.
    pub tile: usize,
    /// Copies of it accounted for.
    pub known: u16,
    /// The tile as the message names it.
    pub name: String,
    /// Where the copies are, `hand 4 + visible 1 = 5`.
    pub sources: String,
    /// How many exist, `only 4 exist`.
    pub limit: String,
}

impl fmt::Display for TooMany {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "too many {}: {}, but {}",
            self.name, self.sources, self.limit
        )
    }
}

impl std::error::Error for TooMany {}

/// Copies of each tile that `indicators` (tile ids, red fives
/// apart or not) make dora: each points at the tile after it,
/// wrapping within its own suit or honour group.
pub fn dora_of(indicators: &[u8]) -> [u8; 34] {
    let mut dora = [0; 34];
    for &ind in indicators {
        if let Ok(tile) = Tile::try_from(ind) {
            dora[tile.next().deaka().as_usize()] += 1;
        }
    }
    dora
}

/// Dora among `counts`, given which tiles are dora ([`dora_of`]).
pub fn dora_in(counts: &[u8; 34], dora: &[u8; 34]) -> u8 {
    counts.iter().zip(dora).map(|(&n, &d)| n * d).sum()
}

/// A tile's name, `0m` for a red five.
pub fn tile_name(id: usize) -> String {
    if id >= 34 {
        format!("0{}", ["m", "p", "s"][id - 34])
    } else {
        format!("{}{}", id % 9 + 1, ["m", "p", "s", "z"][id / 9])
    }
}

/// Counts with red fives apart, a red five counted as a five.
pub fn plain(tiles: &Counts) -> [u8; 34] {
    let mut result = [0; 34];
    result.copy_from_slice(&tiles[..34]);
    for (suit, five) in [4, 13, 22].into_iter().enumerate() {
        result[five] += tiles[34 + suit];
    }
    result
}

/// How many tiles `tiles` holds.
pub fn count(tiles: &Counts) -> u16 {
    tiles.iter().map(|&n| u16::from(n)).sum()
}

/// One tile, `E` or `1z`, as its tile id; [`Situation::new`]
/// checks it is a wind.
fn wind(text: &str) -> Result<u8> {
    let tiles = hand_with_aka(text).context("wind must be E, S, W, N or 1z-4z")?;
    ensure!(
        count(&tiles) == 1,
        "wind must contain exactly one wind tile"
    );
    Ok(tiles.iter().position(|&n| n == 1).unwrap() as u8)
}

/// Copies of one tile the situation already accounts for, or an
/// error naming where they all are when that is more than exist.
fn known_copies(
    id: usize,
    hand: &Counts,
    visible: &Counts,
    indicators: &Counts,
    stock: &Counts,
) -> Result<u8> {
    let sources = [
        ("hand", hand[id]),
        ("visible", visible[id]),
        ("dora_indicators", indicators[id]),
    ];
    let known: u16 = sources.iter().map(|&(_, n)| u16::from(n)).sum();
    if known <= u16::from(stock[id]) {
        return Ok(known as u8);
    }
    let held: Vec<String> = sources
        .iter()
        .filter(|&&(_, n)| n > 0)
        .map(|(source, n)| format!("{source} {n}"))
        .collect();
    let total = if held.len() > 1 {
        format!(" = {known}")
    } else {
        String::new()
    };
    let (name, limit) = if id >= 34 {
        (
            format!("{} (red 5{})", tile_name(id), ["m", "p", "s"][id - 34]),
            format!("the red-five inventory (red_fives) has {}", stock[id]),
        )
    } else if stock[id] < 4 {
        (
            tile_name(id),
            format!(
                "only {} plain {} exist beside {} red",
                stock[id],
                tile_name(id),
                4 - stock[id]
            ),
        )
    } else {
        (tile_name(id), "only 4 exist".to_owned())
    };
    bail!(TooMany {
        tile: id,
        known,
        name,
        sources: format!("{}{total}", held.join(" + ")),
        limit,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fields(hand: &str) -> Fields<'_> {
        Fields {
            hand,
            red_fives: [1; 3],
            ..Fields::default()
        }
    }

    #[test]
    fn the_pool_is_what_the_hand_visible_tiles_and_indicators_leave() {
        let s = Fields {
            visible: "0m5m",
            dora_indicators: "5m",
            ..fields("123m456p789s11z45m")
        }
        .parse()
        .unwrap();
        // Three plain 5m: one held, one visible, one indicating;
        // and the red one visible.
        assert_eq!(s.unseen()[4], 0);
        assert_eq!(s.unseen()[34], 0);
        assert_eq!(count(s.unseen()), 136 - 13 - 2 - 1);
        assert_eq!(s.dora()[5], 1, "5m indicates 6m");
    }

    #[test]
    fn every_tile_accounted_for_more_often_than_it_exists_is_refused() {
        let refused = |f: Fields<'_>| f.parse().unwrap_err().to_string();
        assert_eq!(
            refused(Fields {
                dora_indicators: "1m",
                ..fields("1111m23p456s789s1z")
            }),
            "too many 1m: hand 4 + dora_indicators 1 = 5, but only 4 exist"
        );
        assert_eq!(
            refused(fields("5555m23p456s789s1z")),
            "too many 5m: hand 4, but only 3 plain 5m exist beside 1 red"
        );
        assert_eq!(
            refused(Fields {
                red_fives: [0; 3],
                ..fields("0m23p456s789s1z")
            }),
            "too many 0m (red 5m): hand 1, but the red-five inventory (red_fives) has 0"
        );
        assert_eq!(
            refused(Fields {
                pool: Some("1z"),
                ..fields("1111z23p456s789s")
            }),
            "pool has 1 1z but only 0 remain unseen beside the hand, visible tiles \
             and dora_indicators"
        );
        assert_eq!(
            refused(Fields {
                dora_indicators: "123456z",
                ..fields("1m")
            }),
            "at most five dora indicators are allowed"
        );
        assert_eq!(
            refused(Fields {
                seat: Some("5z"),
                ..fields("1m")
            }),
            "seat and round must be wind tiles"
        );
        assert_eq!(
            refused(Fields {
                red_fives: [1, 5, 1],
                ..fields("1m")
            }),
            "each suit can have at most four red fives"
        );
    }

    #[test]
    fn with_nothing_known_the_draws_are_the_hands_own() {
        use crate::algo::structure::Draws;
        for hand in ["123m456p789s11z45m", "234m456p678s22p45s1z", "46m"] {
            let s = Fields {
                draws_left: Some(12),
                ..fields(hand)
            }
            .parse()
            .unwrap();
            assert_eq!(
                s.draws(),
                Draws::for_hand(&crate::hand::hand(hand).unwrap(), 12),
                "{hand}"
            );
        }
    }

    #[test]
    fn a_hand_cannot_draw_more_than_the_pool_holds() {
        // A fourteen-tile hand throws before it draws, whatever the
        // pool: it holds thirteen between draws.
        let s = Fields {
            pool: Some("36s9p"),
            draws_left: Some(12),
            ..fields("234m567p11s45s668p1z")
        }
        .parse()
        .unwrap();
        let draws = s.draws();
        assert_eq!((draws.horizon, draws.unseen), (3, 3));
        assert!(draws.discard_first);
        assert_eq!(draws.held, 13);
        assert_eq!(s.available(), 3);
        let s = Fields {
            visible: "36s",
            draws_left: Some(2),
            ..fields("234m567p11s45s668p1z")
        }
        .parse()
        .unwrap();
        assert_eq!(s.draws().horizon, 2);
        assert_eq!(s.draws().live[20], 3, "3s: one of four visible");
        assert_eq!(s.draws().unseen, 136 - 14 - 2);
    }

    #[test]
    fn an_indicator_points_at_the_next_tile_of_its_group() {
        let dora = |ind: &str| {
            let tiles = hand_with_aka(ind).unwrap();
            let id = tiles.iter().position(|&n| n > 0).unwrap() as u8;
            tile_name(dora_of(&[id]).iter().position(|&n| n > 0).unwrap())
        };
        for (ind, is) in [
            ("1m", "2m"),
            ("9m", "1m"),
            ("9s", "1s"),
            ("0p", "6p"),
            ("4z", "1z"),
            ("5z", "6z"),
            ("7z", "5z"),
        ] {
            assert_eq!(dora(ind), is, "{ind}");
        }
        let tiles = crate::hand::hand("222m").unwrap();
        assert_eq!(dora_in(&tiles, &dora_of(&[0])), 3, "1m indicates 2m");
        assert_eq!(dora_in(&tiles, &dora_of(&[1])), 0, "2m indicates 3m");
        assert_eq!(dora_in(&tiles, &dora_of(&[8])), 0, "9m wraps to 1m");
        // Two indicators pointing at one tile make each copy two dora.
        let mut counts = [0; 34];
        counts[1] = 3;
        assert_eq!(dora_in(&counts, &dora_of(&[0, 0])), 6);
    }
}
