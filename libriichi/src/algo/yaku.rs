//! Yaku the shape analyzer can *aim at*, as opposed to yaku a
//! finished hand *has*.
//!
//! [`agari`](super::agari) scores a completed hand. This module
//! answers a different question: given tiles that are not a hand
//! yet, which yaku are still reachable, what does reaching one
//! cost in tiles, and what is it worth if you get there. That
//! turns a yaku into a *goal* the rest of the analyzer can plan
//! toward, alongside the plain "four mentsu and a pair".
//!
//! Every yaku here is expressible as a restriction on which
//! tiles may be used. That is what makes the integration cheap:
//! a yaku goal is the ordinary analysis run over a restricted
//! hand, so distances, acceptance, plans and completion odds all
//! come out of the existing machinery with no new solver. Yaku
//! that constrain the *shape* of blocks rather than the tiles
//! they are built from — chanta, toitoi, the sanshoku family —
//! do not fit this frame and are not modelled; see
//! [`Yaku::all`].

use super::point::Point;
use crate::tile::Tile;

/// A yaku the analyzer can plan toward.
///
/// Suit arguments are 0 for manzu, 1 for pinzu, 2 for souzu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Yaku {
    /// All simples: no terminal or honor anywhere in the hand.
    Tanyao,
    /// Half flush: one suit plus honors.
    Honitsu(u8),
    /// Full flush: one suit, no honors.
    Chinitsu(u8),
}

/// The three suits, in the order their tiles appear in a
/// 34-slot count array.
const SUITS: [&str; 3] = ["m", "p", "s"];

impl Yaku {
    /// Every yaku this module can plan toward.
    ///
    /// Deliberately small. A yaku belongs here only if it can be
    /// stated as "these tiles are usable and those are not",
    /// because that is the assumption the rest of the module
    /// rests on. Chanta and junchan (every *block* must touch a
    /// terminal), toitoi (every block must be a triplet), the
    /// sanshoku and ittsu families (specific blocks in specific
    /// places) and yakuhai (a triplet of one named tile) all
    /// constrain block structure instead, and would each need a
    /// constrained decomposition rather than a tile mask.
    pub fn all() -> impl Iterator<Item = Self> {
        std::iter::once(Self::Tanyao)
            .chain((0..3).map(Self::Honitsu))
            .chain((0..3).map(Self::Chinitsu))
    }

    pub fn name(self) -> String {
        match self {
            Self::Tanyao => "tanyao".to_owned(),
            Self::Honitsu(s) => format!("honitsu({})", SUITS[s as usize]),
            Self::Chinitsu(s) => format!("chinitsu({})", SUITS[s as usize]),
        }
    }

    /// Parses a name as [`Yaku::name`] writes it, and also
    /// accepts a bare `honitsu`/`chinitsu` as every suit.
    pub fn parse(name: &str) -> Option<Vec<Self>> {
        let name = name.trim().to_lowercase();
        if name == "tanyao" {
            return Some(vec![Self::Tanyao]);
        }
        let (kind, suit) = match name.split_once('(') {
            Some((kind, rest)) => (kind, Some(rest.trim_end_matches(')'))),
            None => (name.as_str(), None),
        };
        let suits: Vec<u8> = match suit {
            None => (0..3).collect(),
            Some(s) => vec![SUITS.iter().position(|&x| x == s)? as u8],
        };
        match kind {
            "honitsu" => Some(suits.into_iter().map(Self::Honitsu).collect()),
            "chinitsu" => Some(suits.into_iter().map(Self::Chinitsu).collect()),
            _ => None,
        }
    }

    /// Whether a tile may appear in a hand with this yaku.
    pub fn allows(self, tile: u8) -> bool {
        let (suit, num) = (tile / 9, tile % 9);
        match self {
            Self::Tanyao => tile < 27 && (1..=7).contains(&num),
            Self::Honitsu(s) => tile >= 27 || suit == s,
            Self::Chinitsu(s) => tile < 27 && suit == s,
        }
    }

    /// The hand restricted to the tiles this yaku can use.
    ///
    /// Tiles it forbids are not removed from your hand, they
    /// simply stop counting toward the goal — which is exactly
    /// what "aiming at this yaku" means, and why the restricted
    /// hand's distance is the cost of aiming at it.
    pub fn restrict(self, counts: &[u8; 34]) -> [u8; 34] {
        let mut res = *counts;
        for (tile, count) in res.iter_mut().enumerate() {
            if !self.allows(tile as u8) {
                *count = 0;
            }
        }
        res
    }

    /// Han the yaku itself is worth. Closed hands score the
    /// flushes one higher; nothing here is closed-only.
    pub fn han(self, closed: bool) -> u8 {
        match self {
            Self::Tanyao => 1,
            Self::Honitsu(_) => 2 + u8::from(closed),
            Self::Chinitsu(_) => 5 + u8::from(closed),
        }
    }

    /// Whether the hand must stay closed to score this yaku at
    /// all. None of the tile-mask yaku are closed-only — the
    /// flushes merely score better closed — but plans still
    /// carry the flag so callers can say so.
    pub const fn requires_closed(self) -> bool {
        false
    }
}

/// Value of a hand worth `han`, in points, as a non-dealer ron.
///
/// Fu is pinned at 30, the overwhelmingly common value, and
/// matters only below 5 han where it moves the result by well
/// under a han. Riichi, tsumo, ippatsu and ura are not counted:
/// they depend on how the hand is played rather than on its
/// shape, so including them would price a plan for decisions it
/// does not describe. Every number here is therefore a floor.
pub fn points(han: u8) -> i32 {
    if han == 0 {
        return 0;
    }
    Point::calc(false, 30, han.min(13)).ron
}

/// Dora held among `counts`, given the revealed indicator tile
/// ids. Each indicator points at the tile *after* it, wrapping
/// within its own suit or honor group.
pub fn count_dora(counts: &[u8; 34], indicators: &[u8]) -> u8 {
    indicators
        .iter()
        .filter_map(|&ind| Tile::try_from(ind).ok())
        .map(|ind| counts[ind.next().deaka().as_usize()])
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hand::hand;

    #[test]
    fn tanyao_restriction_drops_terminals_and_honors() {
        let tiles = hand("123456789m11z").unwrap();
        let kept = Yaku::Tanyao.restrict(&tiles);
        assert_eq!(kept.iter().sum::<u8>(), 7, "1m, 9m and both honors go");
        assert_eq!(kept[0], 0);
        assert_eq!(kept[8], 0);
        assert_eq!(kept[27], 0);
        assert_eq!(kept[1], 1);
    }

    #[test]
    fn honitsu_keeps_its_suit_and_honors_chinitsu_only_the_suit() {
        let tiles = hand("123m123p11z").unwrap();
        assert_eq!(Yaku::Honitsu(1).restrict(&tiles).iter().sum::<u8>(), 5);
        assert_eq!(Yaku::Chinitsu(1).restrict(&tiles).iter().sum::<u8>(), 3);
        assert_eq!(Yaku::Honitsu(0).restrict(&tiles).iter().sum::<u8>(), 5);
    }

    #[test]
    fn names_round_trip_through_parse() {
        for yaku in Yaku::all() {
            assert_eq!(Yaku::parse(&yaku.name()), Some(vec![yaku]));
        }
        assert_eq!(Yaku::parse("honitsu").map(|v| v.len()), Some(3));
        assert_eq!(Yaku::parse("chinitsu").map(|v| v.len()), Some(3));
        assert_eq!(Yaku::parse("ryuuiisou"), None);
    }

    #[test]
    fn han_and_points_climb_together() {
        assert_eq!(Yaku::Tanyao.han(true), 1);
        assert_eq!(Yaku::Honitsu(0).han(true), 3);
        assert_eq!(Yaku::Honitsu(0).han(false), 2);
        assert_eq!(Yaku::Chinitsu(0).han(true), 6);
        assert!(points(6) > points(3));
        assert!(points(3) > points(1));
        assert_eq!(points(0), 0);
    }

    #[test]
    fn dora_counts_the_tile_after_the_indicator() {
        let tiles = hand("222m").unwrap();
        assert_eq!(count_dora(&tiles, &[0]), 3, "1m indicates 2m");
        assert_eq!(count_dora(&tiles, &[1]), 0, "2m indicates 3m");
        // 9m wraps to 1m, so it indicates nothing here.
        assert_eq!(count_dora(&tiles, &[8]), 0);
    }
}
