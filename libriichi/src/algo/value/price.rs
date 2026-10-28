//! What a reading of a hand pays, and how its completions
//! divide between the yaku they land.

use crate::algo::structure::{
    Draws, MAX_EXACT_DISTANCE, PlainShape, PlanScorer, ShapeId, ShapedCell, shape_distance,
    tiles_of,
};
use crate::algo::yaku::{
    Cell, ConstrainedShape, Context, Pricer, Yaku, concealed_triplets, count_dora, credit_outcome,
    points_at, two_sided_win,
};
use std::collections::HashMap;
use std::fmt;

/// What a plan row needs to be priced: the situation, the dora
/// indicators, and the odds the hand completes at all.
///
/// A nested plan reads only part of the hand, so the yaku it
/// lands depends on cells it cannot see; [`PriceCtx`](super::PriceCtx) is what
/// carries those cells down to it.
#[derive(Debug, Clone, Copy)]
pub(super) struct Pricing {
    pub ctx: Context,
    /// Dora indicators, as copies of each tile type.
    pub dora: [u8; 34],
    /// Red fives the hand holds, per suit; see [`count_aka`].
    pub red: [u8; 3],
    /// The odds the plans being priced divide: at the root the
    /// goal's own odds of arriving within the horizon, computed
    /// as one whole-hand recursion, and below a row that row's
    /// share of them. A plan's odds are its share of this rather
    /// than a number in their own right; see [`Price`].
    pub odds_to_divide: f64,
}

impl Pricing {
    fn indicators(&self) -> Vec<u8> {
        tiles_of(&self.dora)
    }
}

/// What one reading of the hand is worth.
///
/// It is built to be read against the other readings rather
/// than only against its siblings: its goal's completion odds —
/// one whole-hand number, [`Goal::odds`](super::Goal::odds) —
/// split between the goal's readings by their relative
/// completion, then multiplied by what each pays. The readings
/// of a goal therefore sum to the goal's odds and expected
/// value, and the readings below a nested row sum to that row.
///
/// The split is the approximate part. A reading's relative
/// completion is the chance its cells complete together
/// ([`PlanScorer`]), but readings overlap — several complete on
/// the same draws — so their chances sum past the goal's, and
/// dividing by that sum is a share rather than a probability.
/// `odds` is a share of its goal, divided among the readings
/// that were enumerated; the goal-level figure is the one to
/// compare goals by.
#[derive(Debug, Clone)]
pub struct Price {
    /// How this reading's completions divide between the yaku
    /// they land, best-paying first. One entry means the yaku
    /// is not in doubt; several mean the reading sometimes
    /// arrives as something cheaper, and `ev` is the average
    /// over them.
    pub outcomes: Vec<Outcome>,
    /// This reading's share of its goal's odds of arriving.
    pub odds: f64,
    /// `odds` times the average of what its outcomes pay.
    pub ev: f64,
    /// Whether `odds` is zero because the reading is further out
    /// than the completion odds are scored to
    /// ([`MAX_EXACT_DISTANCE`]) rather than because it cannot
    /// finish in the draws left. Such a reading is unranked
    /// rather than worthless.
    pub floored: bool,
    /// How the outcome shares were found.
    pub split: Split,
}

/// How a price's outcome shares were found. The two are
/// different kinds of number, and only the first can say which
/// tile is the takame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Split {
    /// One draw from home: each winning tile lands exactly one
    /// outcome, so a share is its tiles' live copies over all of
    /// them, and [`Outcome::tiles`] names the tiles.
    Tiles,
    /// Further out, or with a single outcome: shares are ratios
    /// of completion odds under each yaku's own constraint, and
    /// no tile is attributed.
    ///
    /// A combination of readings is `Tiles` only if every one of
    /// them was; otherwise it is `Odds`, and its outcomes still
    /// name the tiles of the readings that were split by tile.
    Odds,
}

impl Price {
    /// Its best-paying outcome — what the reading is worth when
    /// it comes in as intended.
    pub fn best(&self) -> &Outcome {
        &self.outcomes[0]
    }
}

/// Whether zero odds for a reading `distance` tiles away are a
/// floor rather than a measurement. The completion recursion
/// answers zero in two cases: the reading needs more draws than
/// are left, which is exact, and it is further out than
/// [`MAX_EXACT_DISTANCE`], which is a refusal to guess. Only the
/// second is unscored.
pub(super) fn unscored(odds: f64, distance: u8, horizon: u8) -> bool {
    odds == 0. && distance > MAX_EXACT_DISTANCE && distance <= horizon
}

/// One way a reading can finish: the yaku it lands, what that
/// pays, and how much of the reading's completion ends there.
#[derive(Debug, Clone)]
pub struct Outcome {
    /// The yaku it lands, in canonical order. Riichi is not
    /// among them: on a closed hand it is implied.
    pub yaku: Vec<Yaku>,
    /// Every han it scores: its yaku's, plus one for riichi on a
    /// closed hand, plus `dora` and `aka`. A yakuman scores only
    /// its own, with neither riichi nor dora.
    pub han: u8,
    /// What the han pay. Zero for an open hand with no yaku,
    /// which cannot win however many dora it holds.
    pub points: i32,
    /// Dora among the tiles it keeps.
    pub dora: u8,
    /// Red fives among them: each a han, like a dora with no
    /// indicator; see [`count_aka`].
    pub aka: u8,
    /// Share of the reading's completions that land exactly
    /// this — no more and no less.
    pub share: f64,
    /// The winning tiles that land exactly this. A reading one
    /// draw from home knows which tile buys which yaku — that
    /// is the whole difference between a takame and a yasume —
    /// and further out it does not, so this is empty there.
    pub tiles: Vec<u8>,
}

impl Outcome {
    /// Whether two outcomes are credited the same — the same
    /// yaku, dora and red fives — and so pay the same. Readings
    /// of one goal can keep different dora, so the yaku alone do
    /// not say it.
    fn same_credits(&self, other: &Self) -> bool {
        self.yaku == other.yaku && self.dora == other.dora && self.aka == other.aka
    }
}

/// Shapes for the questions an outcome split asks one cell:
/// the yaku that forbid, and the blocks that cell has been
/// asked to build. Kept because the same questions recur across
/// every cell of every reading and because each shape's own
/// cost tables stay warm inside it.
type ShapeCache = HashMap<ShapeKey, Option<ConstrainedShape>>;

/// The yaku a cell's shape constrains it by, and the blocks it
/// must supply.
type ShapeKey = (Vec<Yaku>, Vec<[u8; 34]>);

/// The working state that pricing a hand's readings shares
/// between them: what credits a reading, the shapes its outcome
/// split asks about, and the dora it is counted against. The
/// caches inside are what keep the split affordable — the same
/// yaku sets recur across every row.
pub(super) struct Valuer {
    pub(super) pricer: Pricer,
    shapes: ShapeCache,
    indicators: Vec<u8>,
}

impl Valuer {
    fn new(pricing: Pricing, live: &[u8; 34]) -> Self {
        Self {
            pricer: Pricer::new(pricing.ctx, live),
            shapes: ShapeCache::new(),
            indicators: pricing.indicators(),
        }
    }
}

/// The pricing caches of one hand, shared by every reading
/// priced against it. Building the constrained shapes an outcome
/// split asks about is the expensive part of pricing, and the
/// same questions recur across every row, so a caller that
/// forgets to share them pays for it many times over.
///
/// A [`Valuer`] answers for one situation and one set of live
/// counts — a yaku goal that zeroes the tiles it cannot use asks
/// different questions of the wall than the plain goal does — so
/// there is one per distinct context, dora and live counts.
#[derive(Default)]
pub(super) struct Valuers(HashMap<(Context, [u8; 34], [u8; 34]), Valuer>);

impl Valuers {
    /// The valuer for readings priced against `pricing` that can
    /// draw `live`.
    pub(super) fn get(&mut self, pricing: Pricing, live: &[u8; 34]) -> &mut Valuer {
        self.0
            .entry((pricing.ctx, pricing.dora, *live))
            .or_insert_with(|| Valuer::new(pricing, live))
    }
}

impl fmt::Debug for Valuers {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Valuers({} cached)", self.0.len())
    }
}

/// Odds that `cells` complete *and* land every yaku in `set`.
///
/// The set conditions the same recursion the unconstrained odds
/// use: the tiles it forbids are struck out of the wall, and
/// the blocks it forbids out of the goal. So the ratio of this
/// to the unconstrained odds is the fraction of a reading's
/// completions that keep the yaku — which is the number a row
/// needs and did not have.
///
/// A yaku that *demands* blocks conditions one cell rather than
/// all of them, and which cell is not something the cells can
/// be asked one at a time — so the pricer is asked where it
/// puts the demand first. Without that the constraint is simply
/// dropped, the conditional odds come back equal to the
/// unconstrained ones, and a reading claims an ittsu that only
/// one of its own branches lands.
fn odds_landing(
    cells: &[Cell],
    set: &[Yaku],
    ctx: Context,
    draws: Draws,
    valuer: &mut Valuer,
) -> f64 {
    let live = Yaku::live_for(set, &draws.live);
    // A set that demands nothing constrains every cell equally
    // and needs no placement — which is worth saying, because
    // asking for one would also re-derive the reading's own
    // distance, and a plan whose cells were costed elsewhere
    // need not agree with it.
    let (rest, placed) = if set.iter().all(|y| y.anchor().is_none()) {
        (set.to_vec(), vec![Vec::new(); cells.len()])
    } else {
        let dist: u32 = cells.iter().map(|c| u32::from(c.dist)).sum();
        match valuer.pricer.placement(set, cells, dist) {
            Some(found) => found,
            None => return 0.,
        }
    };
    let permitted = |cell: &Cell| {
        cell.block
            .is_none_or(|want| set.iter().all(|y| y.permits_block(ctx, &want, cell.share)))
    };
    if !cells.iter().all(permitted) {
        return 0.;
    }
    // Each cell's shape, built or taken from the cache before the
    // cells borrow them for one joint question, and put back
    // after.
    let mut asked = Vec::with_capacity(cells.len());
    for (cell, demands) in cells.iter().zip(&placed) {
        if cell.share == (0, 0) {
            continue;
        }
        if let Some(want) = cell.block {
            let Some(shape) = ConstrainedShape::of_block(&want, &live) else {
                return 0.;
            };
            asked.push(Asked {
                id: ShapeId::Block(want),
                counts: cell.counts,
                share: cell.share,
                shape: Some(shape),
                cached: None,
            });
            continue;
        }
        let mut counts = cell.counts;
        for (tile, held) in counts.iter_mut().enumerate() {
            if !rest.iter().all(|y| y.allows(tile as u8)) {
                *held = 0;
            }
        }
        // The cache is keyed by `rest` and the demands, not by the
        // live counts a shape is built with — `live_for(set)`, the
        // scorer's too. Sets with the same `rest` agree on those
        // because what else they hold is anchored yaku, which
        // forbid no tile.
        let key = (rest.clone(), demands.clone());
        let shape = valuer
            .shapes
            .remove(&key)
            .unwrap_or_else(|| ConstrainedShape::intersect(&rest, demands, ctx, &live));
        let id = if shape.is_some() {
            ShapeId::Yaku(rest.clone(), demands.clone(), ctx)
        } else {
            ShapeId::Plain
        };
        asked.push(Asked {
            id,
            counts,
            share: cell.share,
            shape,
            cached: Some(key),
        });
    }
    let res = {
        let mut plain = vec![PlainShape; asked.len()];
        let mut joint: Vec<ShapedCell<'_>> = asked
            .iter_mut()
            .zip(&mut plain)
            .map(|(cell, plain)| ShapedCell {
                id: cell.id.clone(),
                shape: match &mut cell.shape {
                    Some(shape) => shape,
                    None => plain,
                },
                counts: cell.counts,
                share: cell.share,
            })
            .collect();
        PlanScorer::new(&live, draws.unseen, draws.horizon).joint(&mut joint)
    };
    for cell in asked {
        if let Some(key) = cell.cached {
            valuer.shapes.insert(key, cell.shape);
        }
    }
    res
}

/// One cell of an outcome split's joint question.
struct Asked {
    id: ShapeId,
    counts: [u8; 34],
    share: (u8, u8),
    /// What the cell is measured against; `None` for any blocks
    /// at all.
    shape: Option<ConstrainedShape>,
    /// Where in the valuer's cache the shape goes back to, if it
    /// came from there.
    cached: Option<ShapeKey>,
}

/// How a reading's completions divide between the yaku they
/// land.
///
/// A yaku that costs the reading no extra draw is *reachable*,
/// which is not the same as certain: `123m 23m 789p 111s 99s`
/// is one draw from junchan and one draw from a thousand-point
/// hand, and which it becomes is decided by whether the 1m or
/// the 4m arrives. Pricing such a row at its best outcome
/// overstated it by a factor of two. See [`chain_split`].
pub(super) fn outcomes_of(
    cells: &[Cell],
    credited: &[Yaku],
    pricing: Pricing,
    draws: Draws,
    kept: &[u8; 34],
    odds: f64,
    valuer: &mut Valuer,
) -> (Vec<Outcome>, Split) {
    let ctx = pricing.ctx;
    let dora = count_dora(kept, &valuer.indicators);
    let aka = count_aka(kept, pricing.red);
    let concealed = concealed_triplets(cells);
    let pay =
        |set: &[Yaku], share: f64| outcome(credit_outcome(set, concealed), share, ctx, dora, aka);
    // A reading that will not arrive has nothing to average,
    // and the split is the expensive part of pricing one.
    if credited.is_empty() || odds <= 0. {
        return (vec![pay(credited, 1.)], Split::Odds);
    }
    // One draw from home the question has an exact answer:
    // every tile that finishes the hand finishes it as
    // something, so the outcomes are the winning tiles sorted
    // by what they pay and weighted by their copies.
    if let Some(split) = winning_tiles(cells, draws, &mut valuer.pricer) {
        let total: f64 = split.iter().map(|(_, _, w)| *w).sum();
        if total > 0. {
            let mut res: Vec<Outcome> = split
                .into_iter()
                .map(|(tile, set, weight)| Outcome {
                    tiles: vec![tile],
                    ..pay(&set, weight / total)
                })
                .collect();
            res.sort_by(|a, b| b.points.cmp(&a.points));
            return (merge_outcomes(res), Split::Tiles);
        }
    }
    let res = chain_split(credited, |set| odds_landing(cells, set, ctx, draws, valuer));
    let mut res: Vec<Outcome> = res.iter().map(|(set, share)| pay(set, *share)).collect();
    res.sort_by(|a, b| b.points.cmp(&a.points));
    (res, Split::Odds)
}

/// The shares of a reading's completions that land each part of
/// `credited`, from `landing`, its odds of completing *and*
/// landing a set (the empty set for completing at all).
///
/// The yaku are chained rather than enumerated as a lattice:
/// they are added one at a time, the least fragile first, so
/// each step is a strictly harder hand than the last and the
/// gaps between their odds are the shares that land there.
/// Shares under half a percent are dropped; with none left, or
/// no odds to divide, the whole is `credited`.
pub(super) fn chain_split(
    credited: &[Yaku],
    mut landing: impl FnMut(&[Yaku]) -> f64,
) -> Vec<(Vec<Yaku>, f64)> {
    let whole = landing(&[]);
    if whole <= 0. {
        return vec![(credited.to_vec(), 1.)];
    }
    // Least fragile first: the yaku the reading is likeliest to
    // keep is the one it gives up last.
    let mut order: Vec<(Yaku, f64)> = credited.iter().map(|&y| (y, landing(&[y]))).collect();
    order.sort_by(|a, b| b.1.total_cmp(&a.1));

    let mut chain: Vec<(Vec<Yaku>, f64)> = Vec::new();
    let mut set: Vec<Yaku> = Vec::new();
    for (yaku, _) in order {
        set.push(yaku);
        let with = landing(&set);
        chain.push((set.clone(), (with / whole).clamp(0., 1.)));
    }

    let mut res = Vec::new();
    for (i, (set, ratio)) in chain.iter().enumerate() {
        let next = chain.get(i + 1).map_or(0., |(_, r)| *r);
        let share = ratio - next;
        if share > 0.005 {
            res.push((set.clone(), share));
        }
    }
    let none = 1. - chain.first().map_or(0., |(_, r)| *r);
    if none > 0.005 {
        res.push((Vec::new(), none));
    }
    if res.is_empty() {
        res.push((credited.to_vec(), 1.));
    }
    res
}

/// What landing `yaku` — in canonical order, as
/// [`credit_outcome`] gives them, so the same yaku reached in a
/// different order are recognised as one outcome by
/// [`merge_outcomes`] and [`combined_price`], and always read the
/// same way — pays a reading keeping `dora` dora and `aka` red
/// fives, for `share` of its completions.
pub(super) fn outcome(yaku: Vec<Yaku>, share: f64, ctx: Context, dora: u8, aka: u8) -> Outcome {
    // A yakuman pays the limit by itself: riichi and dora are not
    // added to it.
    let yakuman = yaku.iter().any(|y| y.yakuman());
    let (dora, aka) = if yakuman { (0, 0) } else { (dora, aka) };
    let han: u8 = yaku.iter().map(|y| y.han(ctx)).sum::<u8>()
        + if yakuman {
            0
        } else {
            u8::from(ctx.closed) + dora + aka
        };
    let scores = ctx.closed || !yaku.is_empty();
    // Seven pairs is always 25 fu.
    let fu = if yaku.contains(&Yaku::Chiitoitsu) {
        25
    } else {
        30
    };
    Outcome {
        yaku,
        han,
        points: if scores { points_at(fu, han) } else { 0 },
        dora,
        aka,
        share,
        tiles: Vec::new(),
    }
}

/// Red fives a reading keeps, given those the hand holds: per
/// suit, as many as it holds or as fives of that suit it keeps,
/// whichever is fewer. A reading that cuts a five cuts a plain
/// one while it has one, so cutting the red is never a reading
/// of its own; and a five still to be drawn is never counted
/// red, which keeps the price a floor.
pub fn count_aka(kept: &[u8; 34], red: [u8; 3]) -> u8 {
    (0..3).map(|suit| red[suit].min(kept[suit * 9 + 4])).sum()
}

/// Outcomes that pay the same are one outcome, however
/// differently they got there.
fn merge_outcomes(outcomes: Vec<Outcome>) -> Vec<Outcome> {
    let mut res: Vec<Outcome> = Vec::new();
    for outcome in outcomes {
        match res.iter_mut().find(|o| o.same_credits(&outcome)) {
            Some(have) => {
                have.share += outcome.share;
                have.tiles.extend_from_slice(&outcome.tiles);
                have.tiles.sort_unstable();
                have.tiles.dedup();
            }
            None => res.push(outcome),
        }
    }
    res
}

/// Each winning tile, the yaku it lands and its live copies,
/// for a reading one draw from home. `None` when the reading is
/// further out than that, where which tile wins is not yet
/// decided.
fn winning_tiles(
    cells: &[Cell],
    draws: Draws,
    pricer: &mut Pricer,
) -> Option<Vec<(u8, Vec<Yaku>, f64)>> {
    let owed: u8 = cells.iter().map(|c| c.dist).sum();
    if owed != 1 {
        return None;
    }
    let at = cells.iter().position(|c| c.dist == 1)?;
    let mut res = Vec::new();
    for tile in 0..34_u8 {
        let copies = draws.live[tile as usize];
        if copies == 0 {
            continue;
        }
        let mut cell = cells[at];
        cell.counts[tile as usize] += 1;
        let wins = match cell.block {
            Some(want) => want[tile as usize] > cells[at].counts[tile as usize],
            None => shape_distance(&cell.counts, cell.share.0, cell.share.1) == 0,
        };
        if !wins {
            continue;
        }
        cell.dist = 0;
        let mut done: Vec<Cell> = cells.to_vec();
        done[at] = cell;
        let mut yaku = pricer.yaku_of(&done);
        // Pinfu's blocks are not enough: the winning tile has to
        // finish a run from a two-sided wait, and here, one draw
        // from home, which tile wins is known.
        if yaku.contains(&Yaku::Pinfu) && !two_sided_win(&cell.counts, cell.share, tile) {
            yaku.retain(|&y| y != Yaku::Pinfu);
        }
        res.push((tile, yaku, f64::from(copies)));
    }
    (!res.is_empty()).then_some(res)
}

/// Several readings as one: their odds together, and their
/// outcomes weighted by the odds each brought.
///
/// The shares of readings of the same goal partition that
/// goal's odds, so summing them is exact rather than an
/// approximation — what it loses is only which reading got
/// there, which is the question the row below it answers.
pub(super) fn combined_price<'a>(prices: impl Iterator<Item = &'a Price>) -> Price {
    let mut odds = 0.;
    let mut ev = 0.;
    let mut floored = false;
    let mut by_tile = None;
    let mut outcomes: Vec<Outcome> = Vec::new();
    for price in prices {
        odds += price.odds;
        ev += price.ev;
        floored |= price.floored;
        by_tile = Some(by_tile.unwrap_or(true) && price.split == Split::Tiles);
        for outcome in &price.outcomes {
            let weight = outcome.share * price.odds;
            match outcomes.iter_mut().find(|o| o.same_credits(outcome)) {
                Some(have) => {
                    have.share += weight;
                    have.tiles.extend_from_slice(&outcome.tiles);
                }
                None => outcomes.push(Outcome {
                    share: weight,
                    ..outcome.clone()
                }),
            }
        }
    }
    let total: f64 = outcomes.iter().map(|o| o.share).sum();
    for outcome in &mut outcomes {
        outcome.share = if total > 0. {
            outcome.share / total
        } else {
            0.
        };
        outcome.tiles.sort_unstable();
        outcome.tiles.dedup();
    }
    outcomes.sort_by(|a, b| b.points.cmp(&a.points));
    if outcomes.is_empty() {
        outcomes.push(Outcome {
            yaku: Vec::new(),
            han: 0,
            points: 0,
            dora: 0,
            aka: 0,
            share: 1.,
            tiles: Vec::new(),
        });
    }
    Price {
        outcomes,
        odds,
        ev,
        floored: floored && odds == 0.,
        split: if by_tile == Some(true) {
            Split::Tiles
        } else {
            Split::Odds
        },
    }
}
