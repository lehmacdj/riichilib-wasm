//! Readings of the yaku that constrain block shape — chanta,
//! junchan, pinfu, toitoi — which have no plan tree, since the
//! ordinary decomposition would plan blocks they forbid. Their
//! legal blocks are a fixed list, so their readings are
//! enumerated outright ([`ConstrainedShape::arrangements`]) and
//! priced here.
//!
//! [`ConstrainedShape::arrangements`]: crate::algo::yaku::ConstrainedShape::arrangements

use super::price::{Price, Pricing, Split, Valuers, outcomes_of, unscored};
use crate::algo::structure::{Draws, PlanScorer};
use crate::algo::yaku::{Arrangement, Cell, Found, Yaku};

/// The readings a block-constrained yaku offers, priced.
///
/// Its arrangements divide its odds the way a tree's plans
/// divide a goal's: each is scored on the blocks it still owes,
/// and takes its share of the whole — the whole being every
/// arrangement the search found, not only those worth showing,
/// so that what a reading is worth does not depend on how many
/// of its siblings fit under the display cap.
pub(super) fn priced_arrangements<'a>(
    found: &'a Found,
    pricing: Pricing,
    draws: Draws,
    valuers: &mut Valuers,
) -> Vec<BlockReading<'a>> {
    let arrangements = &found.arrangements;
    let valuer = valuers.get(pricing, &draws.live);
    let mut scorer = PlanScorer::new(&draws.live, draws.unseen, draws.horizon);
    let odds: Vec<f64> = arrangements.iter().map(|a| a.odds(&mut scorer)).collect();
    // One owing more than the draws left is scored over the draws
    // it owes; it cannot complete, and takes no share.
    let total: f64 = arrangements
        .iter()
        .zip(&odds)
        .filter(|(a, _)| a.cost <= draws.horizon)
        .map(|(_, odds)| odds)
        .sum();
    let priced: Vec<(&Arrangement, Price, bool)> = arrangements
        .iter()
        .zip(&odds)
        .enumerate()
        .map(|(at, (arrangement, &own))| {
            let cells = arrangement_cells(arrangement);
            let yaku = valuer.pricer.yaku_of(&cells);
            let mut kept = [0_u8; 34];
            for block in &arrangement.blocks {
                for (k, h) in kept.iter_mut().zip(block.held.iter()) {
                    *k += h;
                }
            }
            // Every block of an arrangement is already named, so
            // there is nothing left for the draws to decide: its
            // yaku is not in doubt the way a plan's is.
            let share = if total > 0. { own / total } else { 0. };
            // A reading owing more than the draws left keeps the
            // odds it was ordered by, which it does not have.
            let odds = if arrangement.cost > draws.horizon {
                0.
            } else {
                pricing.odds_to_divide * share
            };
            let (outcomes, split) = outcomes_of(&cells, &yaku, pricing, draws, &kept, odds, valuer);
            let price = Price {
                ev: odds
                    * outcomes
                        .iter()
                        .map(|o| o.share * f64::from(o.points))
                        .sum::<f64>(),
                outcomes,
                odds,
                floored: unscored(odds, arrangement.cost, draws.horizon),
                split,
            };
            (arrangement, price, at < found.shown)
        })
        .collect();
    merge_readings(priced)
}

/// Arrangements holding the same tiles for the same purposes,
/// gathered into one reading each; see [`BlockReading`].
///
/// Readings whose completions land different yaku are left
/// apart however alike their cells: what a row is worth is the
/// one thing a reader cannot be asked to work out for
/// themselves.
// Not `mul_add`: fusing the share average would round
// differently and move printed shares.
#[allow(clippy::suboptimal_flops)]
fn merge_readings(priced: Vec<(&Arrangement, Price, bool)>) -> Vec<BlockReading<'_>> {
    let mut out: Vec<BlockReading<'_>> = Vec::new();
    for (arrangement, price, shown) in priced {
        let shape = arrangement.reading_key();
        let credits: Vec<&[Yaku]> = price.outcomes.iter().map(|o| o.yaku.as_slice()).collect();
        let same = out.iter_mut().find(|have| {
            have.merged[0].reading_key() == shape
                && have
                    .price
                    .outcomes
                    .iter()
                    .map(|o| o.yaku.as_slice())
                    .eq(credits.iter().copied())
        });
        match same {
            Some(have) => {
                have.merged.push(arrangement);
                // The shares partition the goal's odds, so the
                // merged row's are their sum, and its outcomes
                // are the old ones weighted by the odds each
                // brought.
                let total = have.price.odds + price.odds;
                if total > 0. {
                    for (mine, theirs) in have.price.outcomes.iter_mut().zip(&price.outcomes) {
                        mine.share =
                            (mine.share * have.price.odds + theirs.share * price.odds) / total;
                        mine.tiles.extend_from_slice(&theirs.tiles);
                        mine.tiles.sort_unstable();
                        mine.tiles.dedup();
                    }
                }
                if price.split == Split::Odds {
                    have.price.split = Split::Odds;
                }
                have.price.odds = total;
                have.price.ev += price.ev;
            }
            None => out.push(BlockReading {
                merged: vec![arrangement],
                price,
                shown,
            }),
        }
    }
    out
}

/// An arrangement as cells the pricer can read: one per block,
/// each committed to the block it is, plus what it throws away.
fn arrangement_cells(arrangement: &Arrangement) -> Vec<Cell> {
    arrangement
        .blocks
        .iter()
        .map(|block| Cell {
            counts: block.held,
            share: block.share,
            dist: block.need(),
            block: Some(block.want),
        })
        .chain(std::iter::once(Cell {
            counts: arrangement.cut,
            share: (0, 0),
            dist: 0,
            block: None,
        }))
        .collect()
}

/// One reading of a block-constrained goal.
///
/// A yaku that constrains block shape is enumerated one legal
/// block at a time, so a lone 7s under pinfu comes back three
/// times — as 567s, as 678s, as 789s. Those are not three
/// readings: the cell is a 7s growing into a run, and which run
/// is a question the draws answer, not the reader. Readings
/// agreeing on what every cell *holds* and what it is for are
/// therefore one reading, and the cells they disagree about
/// drop the arrow that named a single completion.
///
/// Merging is not only tidier, it is more honest. Each
/// arrangement takes its share of the goal's odds, so the
/// merged share is their sum — the odds of the 7s becoming
/// *any* run, which is what a reader who cannot choose actually
/// faces, and strictly more than any one of them.
#[derive(Debug, Clone)]
pub struct BlockReading<'a> {
    /// The arrangements this row stands for, the first of which
    /// supplies the cells every one of them agrees on.
    pub merged: Vec<&'a Arrangement>,
    pub price: Price,
    /// Whether it is among the readings worth showing; the rest
    /// are found and priced, and summed rather than listed. The
    /// cap falls on whole readings, so every arrangement merged
    /// here agrees.
    pub shown: bool,
}

impl BlockReading<'_> {
    /// Tiles any of them still wants, with the copies left.
    pub fn acceptance(&self, live: &[u8; 34]) -> (Vec<u8>, u8) {
        let mut tiles: Vec<u8> = self
            .merged
            .iter()
            .flat_map(|a| a.acceptance(live).0)
            .collect();
        tiles.sort_unstable();
        tiles.dedup();
        let count = tiles.iter().map(|&t| live[t as usize]).sum();
        (tiles, count)
    }
}
