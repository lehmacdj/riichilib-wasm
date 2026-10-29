//! Kokushi and chiitoitsu: the two complete hands that are not
//! four mentsu and a pair.
//!
//! Neither has blocks to plan, so neither has a tree. A hand
//! read toward one is simply what it keeps toward it — kokushi's
//! terminals and honors, chiitoitsu's pairs and singles — and
//! what it cuts, and its odds are the ordinary completion
//! recursion with a [`FormShape`] measuring the distance.

use super::structure::GoalShape;

/// The terminals and honors, one of each of which is kokushi.
const YAOCHUU: [u8; 13] = [0, 8, 9, 17, 18, 26, 27, 28, 29, 30, 31, 32, 33];

/// Tiles a hand holds once it has thrown.
const HELD: u8 = 13;

/// Stands in for "this form is out of reach".
const UNREACHABLE: u8 = u8::MAX;

/// One of the two irregular forms.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Form {
    /// Kokushi musou: one of each terminal and honor, one of
    /// them paired.
    Kokushi,
    /// Chiitoitsu: seven different pairs.
    Chiitoitsu,
}

/// How far a hand is from a form, as the completion recursion
/// asks it.
///
/// The recursion keeps every tile it accepts and decrements its
/// live count, so the copies still out of a tile are always what
/// it started with less what the hand has since drawn. The shape
/// keeps the sum of the two, and needs no live counts of its own.
///
/// Kokushi is measured exactly by keeping everything: a hand short
/// of it always holds a spare tile to throw. Chiitoitsu is not.
/// A hand holds thirteen tiles, so each pair that arrives costs it
/// a single, and a recursion that kept every single live after
/// every pair would overstate a far hand many times over. So it
/// accepts only the singles thirteen tiles have room for, the
/// ones with the most copies left — the singles a player keeps —
/// and the choice of which to throw waits until a pair arrives.
pub struct FormShape {
    form: Form,
    /// Copies of each tile held or still live when the shape was
    /// made.
    total: [u8; 34],
}

impl FormShape {
    pub fn new(form: Form, counts: &[u8; 34], live: &[u8; 34]) -> Self {
        Self {
            form,
            total: std::array::from_fn(|t| counts[t] + live[t]),
        }
    }

    const fn left(&self, counts: &[u8; 34], tile: usize) -> u8 {
        self.total[tile].saturating_sub(counts[tile])
    }

    /// The singles chiitoitsu keeps, most copies left first: each
    /// still has a copy to pair with, and thirteen tiles hold no
    /// more of them than room is left beside the pairs.
    fn singles(&self, counts: &[u8; 34]) -> Vec<u8> {
        let pairs = counts.iter().filter(|&&c| c >= 2).count() as u8;
        let mut singles: Vec<u8> = (0..34_u8)
            .filter(|&t| counts[t as usize] == 1 && self.left(counts, t as usize) > 0)
            .collect();
        singles.sort_by_key(|&t| std::cmp::Reverse(self.left(counts, t as usize)));
        singles.truncate(usize::from(HELD.saturating_sub(2 * pairs)));
        singles
    }

    /// Kinds chiitoitsu could still pair from nothing.
    fn fresh(&self, counts: &[u8; 34]) -> Vec<u8> {
        (0..34_u8)
            .filter(|&t| counts[t as usize] == 0 && self.total[t as usize] >= 2)
            .collect()
    }

    /// Distance, the singles kept, and the pairs owed from
    /// nothing, for chiitoitsu.
    fn chiitoitsu(&self, counts: &[u8; 34]) -> (u8, Vec<u8>, u8) {
        let pairs = counts.iter().filter(|&&c| c >= 2).count() as u8;
        let owed = 7_u8.saturating_sub(pairs);
        let singles = self.singles(counts);
        let held = singles.len() as u8;
        if held >= owed {
            return (owed, singles, 0);
        }
        let fresh = owed - held;
        if self.fresh(counts).len() < usize::from(fresh) {
            return (UNREACHABLE, singles, fresh);
        }
        (held + 2 * fresh, singles, fresh)
    }

    fn kokushi(&self, counts: &[u8; 34]) -> u8 {
        let held = YAOCHUU.iter().filter(|&&t| counts[t as usize] > 0).count() as u8;
        let paired = YAOCHUU.iter().any(|&t| counts[t as usize] >= 2);
        let gone = YAOCHUU
            .iter()
            .any(|&t| counts[t as usize] == 0 && self.total[t as usize] == 0);
        let can_pair = paired || YAOCHUU.iter().any(|&t| self.total[t as usize] >= 2);
        if gone || !can_pair {
            return UNREACHABLE;
        }
        HELD + 1 - held - u8::from(paired)
    }

    /// Tiles from complete, or `None` when the form is out of
    /// reach.
    pub fn reach(&self, counts: &[u8; 34]) -> Option<u8> {
        let dist = match self.form {
            Form::Kokushi => self.kokushi(counts),
            Form::Chiitoitsu => self.chiitoitsu(counts).0,
        };
        (dist != UNREACHABLE).then_some(dist)
    }
}

impl GoalShape for FormShape {
    fn distance(&mut self, counts: &[u8; 34], _share: (u8, u8)) -> u8 {
        self.reach(counts).unwrap_or(UNREACHABLE)
    }

    fn acceptance(&mut self, counts: &mut [u8; 34], _share: (u8, u8), _dist: u8) -> Vec<u8> {
        match self.form {
            Form::Kokushi => {
                let paired = YAOCHUU.iter().any(|&t| counts[t as usize] >= 2);
                YAOCHUU
                    .iter()
                    .copied()
                    .filter(|&t| counts[t as usize] == 0 || !paired)
                    .collect()
            }
            Form::Chiitoitsu => {
                let (_, mut tiles, fresh) = self.chiitoitsu(counts);
                if fresh > 0 {
                    tiles.extend(self.fresh(counts));
                }
                tiles.sort_unstable();
                tiles
            }
        }
    }

    /// A state is only which kinds and pairs are held, so the
    /// recursion is cheap at any distance and never needs to
    /// refuse.
    fn exact_limit(&self) -> u8 {
        u8::MAX
    }

    /// Chiitoitsu accepts only the singles thirteen tiles have room
    /// for beside its pairs, and kokushi always holds a tile to
    /// throw, so the shape holds the hand to its size itself.
    fn holds_room(&self) -> bool {
        true
    }
}

/// A hand read toward one of the forms: what it keeps, what it
/// throws away, and what advances it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormReading {
    pub form: Form,
    /// Kinds kept as a pair: every pair chiitoitsu holds, and the
    /// one kokushi holds if it has one.
    pub pairs: Vec<u8>,
    /// Kinds kept once: chiitoitsu's singles, each with a copy
    /// still out to pair with, or kokushi's terminals and honors
    /// beside its pair.
    pub singles: Vec<u8>,
    /// How many of `singles` chiitoitsu pairs; the rest go.
    pub pairing: u8,
    /// Pairs chiitoitsu owes from nothing, when it holds too few
    /// kinds to pair.
    pub fresh: u8,
    /// Everything else the hand holds: third and fourth copies,
    /// singles with no copy left, and for kokushi every tile but
    /// a terminal or honor.
    pub cut: Vec<u8>,
    /// Tiles that advance it.
    pub acceptance: Vec<u8>,
    /// Tiles from complete.
    pub distance: u8,
    /// Whether it must throw one of its singles before it draws:
    /// a hand of fourteen with nothing else to cut. It does not
    /// yet say which, any more than a class cell does.
    pub throws_single: bool,
}

impl FormReading {
    /// `counts` read toward `form` with `live` copies of each tile
    /// still out, or `None` when the form is out of reach.
    pub fn new(form: Form, counts: &[u8; 34], live: &[u8; 34]) -> Option<Self> {
        let mut shape = FormShape::new(form, counts, live);
        let distance = shape.reach(counts)?;
        let mut kept = [0_u8; 34];
        let (mut pairs, mut singles) = (Vec::new(), Vec::new());
        let (mut pairing, mut fresh, mut throws_single) = (0, 0, false);
        match form {
            Form::Kokushi => {
                for &t in &YAOCHUU {
                    let held = counts[t as usize];
                    if held >= 2 && pairs.is_empty() {
                        pairs.push(t);
                        kept[t as usize] = 2;
                    } else if held > 0 {
                        singles.push(t);
                        kept[t as usize] = 1;
                    }
                }
            }
            Form::Chiitoitsu => {
                for t in 0..34_u8 {
                    if counts[t as usize] >= 2 {
                        pairs.push(t);
                        kept[t as usize] = 2;
                    }
                }
                // Every single with a copy left, the one a hand of
                // fourteen throws included: which it is waits on
                // the draws, as the class cell's choice does.
                singles = (0..34_u8)
                    .filter(|&t| counts[t as usize] == 1 && live[t as usize] > 0)
                    .collect();
                for &t in &singles {
                    kept[t as usize] = 1;
                }
                let room = HELD.saturating_sub(2 * pairs.len() as u8);
                throws_single = singles.len() as u8 > room;
                let owed = 7_u8.saturating_sub(pairs.len() as u8);
                pairing = owed.min(room).min(singles.len() as u8);
                fresh = owed - pairing;
            }
        }
        let mut cut = Vec::new();
        for t in 0..34_u8 {
            for _ in kept[t as usize]..counts[t as usize] {
                cut.push(t);
            }
        }
        let mut acceptance = if throws_single {
            singles.clone()
        } else {
            let mut counts = *counts;
            shape.acceptance(&mut counts, (0, 0), distance)
        };
        acceptance.retain(|&t| live[t as usize] > 0);
        Some(Self {
            form,
            pairs,
            singles,
            pairing,
            fresh,
            cut,
            acceptance,
            distance,
            throws_single,
        })
    }

    /// The tiles it keeps, as copies of each.
    pub fn kept(&self) -> [u8; 34] {
        let mut kept = [0_u8; 34];
        for &t in &self.pairs {
            kept[t as usize] += 2;
        }
        for &t in &self.singles {
            kept[t as usize] += 1;
        }
        kept
    }

    /// What it keeps and waits for, once for each tile a hand of
    /// fourteen could throw: a kept set of fourteen never equals a
    /// thirteen-tile reading's, so it is compared as each hand of
    /// thirteen it can become, as a class cell is.
    pub fn shapes(&self) -> Vec<([u8; 34], Vec<u8>)> {
        let kept = self.kept();
        if !self.throws_single {
            return vec![(kept, self.acceptance.clone())];
        }
        self.singles
            .iter()
            .map(|&thrown| {
                let mut kept = kept;
                kept[thrown as usize] -= 1;
                let acc = self
                    .acceptance
                    .iter()
                    .copied()
                    .filter(|&t| t != thrown)
                    .collect();
                (kept, acc)
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::algo::structure::{Draws, shape_completion};
    use crate::hand::hand;

    fn read(form: Form, hand_str: &str) -> (FormReading, f64) {
        let counts = hand(hand_str).unwrap();
        let draws = Draws::for_hand(&counts, 12);
        let reading = FormReading::new(form, &counts, &draws.live).unwrap();
        let mut shape = FormShape::new(form, &counts, &draws.live);
        let odds = shape_completion(&mut shape, &counts, (4, 1), &draws);
        (reading, odds)
    }

    #[test]
    fn a_thirteen_sided_kokushi_wait_takes_any_of_its_tiles() {
        let (reading, odds) = read(Form::Kokushi, "19m19p19s1234567z");
        assert_eq!(reading.distance, 1);
        assert_eq!(reading.acceptance.len(), 13);
        assert!(reading.cut.is_empty());
        // 39 winners of 123 unseen tiles in twelve draws from a
        // wall that shrinks with each: the hypergeometric miss
        // is C(84, 12) / C(123, 12).
        let expected = 1.
            - (0..12)
                .map(|j| f64::from(84 - j) / f64::from(123 - j))
                .product::<f64>();
        assert!((odds - expected).abs() < 1e-9, "{odds}");
    }

    #[test]
    fn kokushi_cuts_all_but_one_of_each_terminal_and_honor_and_its_pair() {
        let (reading, odds) = read(Form::Kokushi, "13m24p579s1234567z");
        assert_eq!(reading.distance, 5);
        assert_eq!(reading.singles.len(), 9);
        assert_eq!(reading.cut.len(), 5);
        // 0.755% with the wall held fixed (the prototype,
        // irr/odds.py); a wall that shrinks with each draw makes
        // every one of the five tiles likelier.
        assert!((odds - 0.008_975).abs() < 0.000_002, "{odds}");
        let (paired, _) = read(Form::Kokushi, "119m19p19s123456z");
        assert_eq!(paired.pairs, vec![0]);
        assert_eq!(paired.distance, 1);
        // Holding a pair, only the missing kind advances it.
        assert_eq!(paired.acceptance, vec![33]);
    }

    #[test]
    fn chiitoitsu_keeps_thirteen_tiles_and_pays_a_single_for_each_pair() {
        // Keeping every single live after every pair would make
        // this 2.0%: the hand has room for six of its eleven.
        let (reading, odds) = read(Form::Chiitoitsu, "2566m159p17s2346z");
        assert_eq!(reading.pairs, vec![5]);
        assert_eq!(reading.singles.len(), 11);
        assert_eq!((reading.pairing, reading.fresh), (6, 0));
        assert_eq!(reading.distance, 6);
        assert!((odds - 0.001_174).abs() < 0.000_002, "{odds}");
    }

    #[test]
    fn chiitoitsu_owes_fresh_pairs_when_it_holds_too_few_kinds() {
        // Four pairs in four kinds, one single: three pairs to
        // find, one from the single and two from nothing.
        let (reading, _) = read(Form::Chiitoitsu, "111222333444m5z");
        assert_eq!(reading.pairs.len(), 4);
        assert_eq!((reading.pairing, reading.fresh), (1, 2));
        assert_eq!(reading.distance, 5);
        assert_eq!(reading.cut.len(), 4);
        // A single with no copy left can never pair, and is cut.
        let counts = hand("1122m3344p5566s7z").unwrap();
        let mut live = Draws::for_hand(&counts, 12).live;
        live[33] = 0;
        let reading = FormReading::new(Form::Chiitoitsu, &counts, &live).unwrap();
        assert!(reading.singles.is_empty());
        assert_eq!(reading.cut, vec![33]);
        assert_eq!((reading.pairing, reading.fresh), (0, 1));
        assert_eq!(reading.distance, 2);
    }

    #[test]
    fn fourteen_tiles_of_chiitoitsu_are_compared_as_each_hand_of_thirteen() {
        let (reading, _) = read(Form::Chiitoitsu, "1122m3344p5566s57z");
        assert!(reading.throws_single);
        assert_eq!(reading.distance, 1);
        let shapes = reading.shapes();
        assert_eq!(shapes.len(), 2);
        for (kept, acc) in &shapes {
            assert_eq!(kept.iter().sum::<u8>(), 13);
            assert_eq!(acc.len(), 1);
        }
    }
}
