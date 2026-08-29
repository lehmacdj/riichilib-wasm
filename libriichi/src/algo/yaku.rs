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
//! A yaku constrains a hand in one of two ways, and the module
//! is organised around the difference.
//!
//! Most constrain which *tiles* may be used — the flushes,
//! tanyao. Those are cheap: the goal is the ordinary analysis
//! run over a restricted hand, so distance, acceptance, plans
//! and completion odds all come out of the existing machinery
//! with no new solver. Yakuhai is nearly as cheap: it holds one
//! triplet back and asks the rest of the hand for one mentsu
//! fewer. [`Reduction`] is what both hand to the planner.
//!
//! The rest constrain which *blocks* may be built — chanta,
//! junchan, toitoi, pinfu. A tile mask cannot express them: a
//! chanta mask keeps 2m and 3m for the sake of 123m and would
//! then happily count 22m as the pair. They get an exact
//! distance and an exact acceptance of their own from
//! [`ConstrainedShape`], which enumerates their legal blocks
//! per suit, and completion odds from the same recursion the
//! plain goal uses. What they do not get is a plan tree: the
//! ordinary decomposition would plan blocks they forbid.
//!
//! Cross-block patterns — ittsu, sanshoku, iipeiko — fit
//! neither frame, because their constraint ties one suit's
//! blocks to another's, which is exactly the factoring
//! [`ConstrainedShape`] relies on. They are not modelled.

use super::point::Point;
use super::structure::GoalShape;
use crate::tile::Tile;
use std::collections::HashMap;

/// What the analyzer has been told about the hand's situation.
///
/// Every field it lacks makes it blind rather than wrong: with
/// no seat or round wind the wind yaku simply are not candidates,
/// which understates the hand instead of inventing a yaku it may
/// not have.
#[derive(Debug, Clone, Copy, Default)]
pub struct Context {
    /// Whether the hand will stay closed. Open hands give up the
    /// riichi han and score the flushes one lower.
    pub closed: bool,
    /// Seat wind, as a tile index, if known.
    pub seat: Option<u8>,
    /// Round wind, as a tile index, if known.
    pub round: Option<u8>,
}

/// A yaku the analyzer can plan toward.
///
/// Suit arguments are 0 for manzu, 1 for pinzu, 2 for souzu;
/// [`Yaku::Yakuhai`] carries the honor's tile index.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Yaku {
    /// All simples: no terminal or honor anywhere in the hand.
    Tanyao,
    /// Half flush: one suit plus honors.
    Honitsu(u8),
    /// Full flush: one suit, no honors.
    Chinitsu(u8),
    /// A triplet of a dragon, or of the seat or round wind.
    Yakuhai(u8),
    /// Every block contains a terminal or an honor.
    Chanta,
    /// Every block contains a terminal, and no honors appear.
    Junchan,
    /// All triplets: four kotsu and a pair.
    Toitoi,
    /// All runs, a pair that scores no yakuhai, and — not
    /// modelled here — a two-sided wait.
    Pinfu,
}

/// The sub-problem a yaku goal reduces to.
///
/// A yaku changes the question the analyzer is asked, and the
/// two ways it can do so are both captured here: it can strike
/// tiles out of the hand (the flushes, tanyao), or it can hold a
/// block back and ask the rest of the hand for one mentsu fewer
/// (yakuhai). Everything downstream — distance, acceptance,
/// plans, completion odds — is then the ordinary analysis of
/// `tiles` toward `(mg, pg)`, with `prepaid` added to the
/// distance for the part held back.
#[derive(Debug, Clone)]
pub struct Reduction {
    /// The tiles the analyzer should study.
    pub tiles: [u8; 34],
    /// Copies of each tile that sub-problem can still use. A
    /// tile the yaku forbids, or has held back, is zero here.
    pub live: [u8; 34],
    pub mg: u8,
    pub pg: u8,
    /// Draws owed by the part of the hand held out of the
    /// analysis — the yakuhai triplet you have yet to fill.
    pub prepaid: u8,
    /// The tile held back and how many copies it still needs.
    pub committed: Option<(u8, u8)>,
}

/// The three suits, in the order their tiles appear in a
/// 34-slot count array.
const SUITS: [&str; 3] = ["m", "p", "s"];

/// Haku, hatsu and chun: the honors that score a triplet
/// whatever the seat and round are.
const DRAGONS: [u8; 3] = [31, 32, 33];

/// How the honors are written in a hand string, in tile order.
const HONORS: [&str; 7] = ["E", "S", "W", "N", "P", "F", "C"];

impl Yaku {
    /// Every yaku this module can plan toward, whether or not
    /// it is offered by default; see [`Yaku::suppressed`] and
    /// [`Yaku::candidates`].
    ///
    /// Still deliberately small. What is absent is the
    /// cross-block family — ittsu, the sanshoku pair, iipeiko —
    /// whose constraint spans suits and so breaks the per-suit
    /// factoring everything here rests on.
    pub fn all() -> impl Iterator<Item = Self> {
        std::iter::once(Self::Tanyao)
            .chain((0..3).map(Self::Honitsu))
            .chain((0..3).map(Self::Chinitsu))
            .chain(DRAGONS.map(Self::Yakuhai))
            .chain([Self::Chanta, Self::Junchan, Self::Pinfu, Self::Toitoi])
    }

    /// Yaku left out of the default candidate list, however
    /// close they are, because the analyzer would price them
    /// wrongly rather than merely roughly.
    ///
    /// Toitoi is the whole list. Its unfinished blocks are pairs
    /// waiting on two live copies, which is a terrible draw and
    /// a fine *call* — and calls are not modelled, so the
    /// analyzer sees only the bad half. Ranked against goals
    /// whose cost it does model, toitoi would lose every time
    /// and say nothing true in the process. `--yaku toitoi`
    /// asks for it anyway, which is the honest way to offer it.
    pub const fn suppressed(self) -> bool {
        matches!(self, Self::Toitoi)
    }

    /// Every yaku worth considering given what is known. The
    /// dragons are always candidates; the winds only once the
    /// seat or round says which ones score.
    pub fn candidates(ctx: Context) -> Vec<Self> {
        let mut res: Vec<Self> = Self::all().filter(|y| !y.suppressed()).collect();
        for wind in [ctx.seat, ctx.round].into_iter().flatten() {
            let yaku = Self::Yakuhai(wind);
            if !res.contains(&yaku) {
                res.push(yaku);
            }
        }
        res
    }

    pub fn name(self) -> String {
        match self {
            Self::Tanyao => "tanyao".to_owned(),
            Self::Honitsu(s) => format!("honitsu({})", SUITS[s as usize]),
            Self::Chinitsu(s) => format!("chinitsu({})", SUITS[s as usize]),
            Self::Yakuhai(t) => format!("yakuhai({})", HONORS[(t - 27) as usize]),
            Self::Chanta => "chanta".to_owned(),
            Self::Junchan => "junchan".to_owned(),
            Self::Toitoi => "toitoi".to_owned(),
            Self::Pinfu => "pinfu".to_owned(),
        }
    }

    /// Parses a name as [`Yaku::name`] writes it, and also
    /// accepts a bare `honitsu`/`chinitsu` as every suit.
    pub fn parse(name: &str) -> Option<Vec<Self>> {
        let name = name.trim().to_lowercase();
        match name.as_str() {
            "tanyao" => return Some(vec![Self::Tanyao]),
            "chanta" => return Some(vec![Self::Chanta]),
            "junchan" => return Some(vec![Self::Junchan]),
            "toitoi" => return Some(vec![Self::Toitoi]),
            "pinfu" => return Some(vec![Self::Pinfu]),
            _ => {}
        }
        let (kind, suit) = match name.split_once('(') {
            Some((kind, rest)) => (kind, Some(rest.trim_end_matches(')'))),
            None => (name.as_str(), None),
        };
        if kind == "yakuhai" {
            return match suit {
                None => Some(DRAGONS.map(Self::Yakuhai).to_vec()),
                Some(honor) => HONORS
                    .iter()
                    .position(|&h| h.eq_ignore_ascii_case(honor))
                    .map(|i| vec![Self::Yakuhai(i as u8 + 27)]),
            };
        }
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
    /// Yakuhai constrains a block rather than the tiles around
    /// it, so it forbids nothing.
    pub fn allows(self, tile: u8) -> bool {
        let (suit, num) = (tile / 9, tile % 9);
        match self {
            Self::Tanyao => tile < 27 && (1..=7).contains(&num),
            Self::Honitsu(s) => tile >= 27 || suit == s,
            Self::Chinitsu(s) => tile < 27 && suit == s,
            // Yakuhai and chanta constrain which *blocks* may
            // be built, not which tiles may be held, so neither
            // forbids a tile outright; see
            // [`Yaku::legal_blocks`]. Junchan at least bars the
            // honors.
            Self::Yakuhai(_) | Self::Chanta | Self::Toitoi | Self::Pinfu => true,
            Self::Junchan => tile < 27,
        }
    }

    /// The blocks this yaku permits, for the yaku whose
    /// constraint is on block shape. `None` for the rest, whose
    /// blocks are unrestricted once their tiles are.
    fn legal_blocks(self, ctx: Context) -> Option<LegalBlocks> {
        let mut mentsu = Vec::new();
        let mut pairs = Vec::new();
        match self {
            Self::Chanta | Self::Junchan => {
                for suit in 0..3_u8 {
                    let (first, last) = (suit * 9, suit * 9 + 8);
                    // Only the runs that reach an end of the suit.
                    mentsu.push(BlockShape::Shuntsu(first));
                    mentsu.push(BlockShape::Shuntsu(last - 2));
                    for &terminal in &[first, last] {
                        mentsu.push(BlockShape::Kotsu(terminal));
                        pairs.push(BlockShape::Pair(terminal));
                    }
                }
                if self == Self::Chanta {
                    for honor in 27..34_u8 {
                        mentsu.push(BlockShape::Kotsu(honor));
                        pairs.push(BlockShape::Pair(honor));
                    }
                }
            }
            Self::Toitoi => {
                for tile in 0..34_u8 {
                    mentsu.push(BlockShape::Kotsu(tile));
                    pairs.push(BlockShape::Pair(tile));
                }
            }
            Self::Pinfu => {
                for suit in 0..3_u8 {
                    for start in 0..7_u8 {
                        mentsu.push(BlockShape::Shuntsu(suit * 9 + start));
                    }
                    for num in 0..9_u8 {
                        pairs.push(BlockShape::Pair(suit * 9 + num));
                    }
                }
                // A pair that would score a yakuhai is not a
                // pinfu pair. An unknown seat or round makes
                // every wind suspect, so none of them are
                // offered — blind, and blind in the direction
                // that understates the hand.
                for honor in 27..34_u8 {
                    let scores = DRAGONS.contains(&honor)
                        || (honor < 31 && (ctx.seat.is_none() || ctx.round.is_none()))
                        || ctx.seat == Some(honor)
                        || ctx.round == Some(honor);
                    if !scores {
                        pairs.push(BlockShape::Pair(honor));
                    }
                }
            }
            _ => return None,
        }
        Some(LegalBlocks { mentsu, pairs })
    }

    /// Minimum draws to reach `(mg, pg)` under this yaku, or
    /// `None` if it cannot be reached at all.
    pub fn distance(
        self,
        ctx: Context,
        counts: &[u8; 34],
        live: &[u8; 34],
        mg: u8,
        pg: u8,
    ) -> Option<u8> {
        match ConstrainedShape::new(self, ctx, live) {
            Some(mut shape) => shape.constrained_distance(counts, mg, pg),
            None => {
                let red = self.reduce(ctx, counts, live, mg, pg)?;
                Some(red.prepaid + super::structure::shape_distance(&red.tiles, red.mg, red.pg))
            }
        }
    }

    /// Tile types whose draw shortens the road to `(mg, pg)`
    /// under this yaku's block constraint, for the yaku that
    /// have one. `None` for the rest, whose acceptance the
    /// ordinary analysis of their reduction already reports.
    ///
    /// Constrained acceptance is genuinely narrower than the
    /// unconstrained kind, and not a subset of it either: a
    /// draw that shortens the plain hand can leave a chanta
    /// hand exactly where it was.
    pub fn acceptance(
        self,
        ctx: Context,
        counts: &[u8; 34],
        live: &[u8; 34],
        mg: u8,
        pg: u8,
    ) -> Option<Vec<u8>> {
        let mut shape = ConstrainedShape::new(self, ctx, live)?;
        let dist = shape.constrained_distance(counts, mg, pg)?;
        let mut counts = *counts;
        Some(shape.acceptance(&mut counts, (mg, pg), dist))
    }

    /// The sub-problem of reaching `(mg, pg)` with this yaku,
    /// or `None` when the yaku is already out of reach — its
    /// honor exhausted, or a goal with no mentsu to spare.
    ///
    /// See [`Reduction`]. Yakuhai holds its triplet back and
    /// asks the rest of the hand for one mentsu fewer, which is
    /// exact: the triplet costs what it costs, and the tiles it
    /// uses cannot serve the remainder.
    pub fn reduce(
        self,
        ctx: Context,
        counts: &[u8; 34],
        live: &[u8; 34],
        mg: u8,
        pg: u8,
    ) -> Option<Reduction> {
        // A yaku that constrains block shape has no reduction:
        // the ordinary analysis of any tile set would plan
        // blocks it forbids. Its distance is still exact — see
        // [`Yaku::distance`] — there is simply no smaller
        // problem to hand to the planner.
        if self.legal_blocks(ctx).is_some() {
            return None;
        }
        let mut restricted_live = *live;
        for (tile, copies) in restricted_live.iter_mut().enumerate() {
            if !self.allows(tile as u8) {
                *copies = 0;
            }
        }
        let Self::Yakuhai(honor) = self else {
            return Some(Reduction {
                tiles: self.restrict(counts),
                live: restricted_live,
                mg,
                pg,
                prepaid: 0,
                committed: None,
            });
        };
        let held = counts[honor as usize].min(3);
        let needed = 3 - held;
        if mg == 0 || live[honor as usize] < needed {
            return None;
        }
        // The honor's copies are spoken for, so the rest of the
        // hand can neither hold them nor draw them.
        let mut tiles = *counts;
        tiles[honor as usize] = 0;
        restricted_live[honor as usize] = 0;
        Some(Reduction {
            tiles,
            live: restricted_live,
            mg: mg - 1,
            pg,
            prepaid: needed,
            committed: Some((honor, needed)),
        })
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
    /// flushes one higher; nothing here is closed-only. A wind
    /// that is both seat and round scores twice.
    pub fn han(self, ctx: Context) -> u8 {
        match self {
            Self::Tanyao => 1,
            Self::Honitsu(_) | Self::Junchan => 2 + u8::from(ctx.closed),
            Self::Chinitsu(_) => 5 + u8::from(ctx.closed),
            Self::Yakuhai(t) => {
                u8::from(ctx.seat == Some(t))
                    + u8::from(ctx.round == Some(t))
                    + u8::from(DRAGONS.contains(&t))
            }
            Self::Chanta => 1 + u8::from(ctx.closed),
            Self::Toitoi => 2,
            Self::Pinfu => u8::from(ctx.closed),
        }
    }

    /// Whether the hand must stay closed to score this yaku at
    /// all. Only pinfu is: the flushes and chanta merely score
    /// better closed.
    pub const fn requires_closed(self) -> bool {
        matches!(self, Self::Pinfu)
    }
}

/// A finished block, as a demand for tiles.
///
/// The yaku in this module that constrain *shape* rather than
/// tiles — chanta and junchan — are exactly the yaku whose legal
/// blocks form a small fixed set, which is what makes an exact
/// distance cheap to compute. A block is a demand for one or
/// three copies of tiles, so the cost of a set of blocks is the
/// demand it makes beyond what the hand already holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BlockShape {
    /// A run starting at this tile.
    Shuntsu(u8),
    /// Three of this tile.
    Kotsu(u8),
    /// Two of this tile.
    Pair(u8),
}

impl BlockShape {
    /// Copies of each tile the block needs, as (tile, copies).
    fn demand(self) -> Vec<(u8, u8)> {
        match self {
            Self::Shuntsu(t) => vec![(t, 1), (t + 1, 1), (t + 2, 1)],
            Self::Kotsu(t) => vec![(t, 3)],
            Self::Pair(t) => vec![(t, 2)],
        }
    }
}

/// Blocks a shape-constrained yaku accepts, split into the ones
/// that count as a mentsu and the ones that can be the pair.
struct LegalBlocks {
    mentsu: Vec<BlockShape>,
    pairs: Vec<BlockShape>,
}

/// A goal whose legal blocks are constrained, as a
/// [`GoalShape`] the completion DP can be run against.
///
/// The distance it reports is exact, and it has to be: the
/// tempting shortcut of masking the hand to the tiles a yaku's
/// blocks happen to use permits arrangements the yaku forbids —
/// a chanta mask keeps 2m and 3m for the sake of 123m, and
/// would then happily count 22m as the pair — which understates
/// the distance without ever saying so.
///
/// The search factors by suit. Each suit is asked, on its own,
/// what it costs to supply `k` mentsu and `p` pairs from its
/// legal blocks; the suits are then combined against the goal.
/// Blocks never span suits, so the factoring is exact, and each
/// suit's question is small enough to enumerate.
///
/// That factoring is also what makes the DP affordable. A draw
/// touches one group, so the other three groups' answers are
/// unchanged — cached per group, one enumeration serves every
/// state the DP reaches through its neighbours, and a distance
/// costs four table lookups and the spread over the goal
/// instead of a fresh enumeration.
pub struct ConstrainedShape {
    /// Legal mentsu and pairs of each group, in group order:
    /// the three suits, then the honors.
    groups: [(Vec<BlockShape>, Vec<BlockShape>); 4],
    live: [u8; 34],
    /// `k` mentsu and `p` pairs from a group holding these
    /// copies, as `[k][p]`, with [`NO_COST`] for impossible.
    cache: HashMap<(u8, [u8; 9]), [[u8; 2]; 5]>,
}

/// Stands in for "no arrangement fits" in a cost table.
const NO_COST: u8 = u8::MAX;

impl ConstrainedShape {
    /// The shape `yaku` constrains its blocks to, or `None`
    /// when it constrains tiles rather than blocks.
    pub fn new(yaku: Yaku, ctx: Context, live: &[u8; 34]) -> Option<Self> {
        let legal = yaku.legal_blocks(ctx)?;
        let groups = std::array::from_fn(|group| {
            let (lo, hi) = group_range(group as u8);
            let pick = |blocks: &Vec<BlockShape>| -> Vec<BlockShape> {
                blocks
                    .iter()
                    .copied()
                    .filter(|b| (lo..hi).contains(&block_tile(*b)))
                    .collect()
            };
            (pick(&legal.mentsu), pick(&legal.pairs))
        });
        Some(Self {
            groups,
            live: *live,
            cache: HashMap::new(),
        })
    }

    /// Minimum draws to reach `mg` mentsu and `pg` pairs using
    /// only legal blocks, or `None` when the tiles left in the
    /// wall cannot supply any legal arrangement.
    pub fn constrained_distance(&mut self, counts: &[u8; 34], mg: u8, pg: u8) -> Option<u8> {
        let group_cost: [[[u8; 2]; 5]; 4] =
            std::array::from_fn(|g| self.group_costs(counts, g as u8));

        // Spread the goal across the four groups.
        let mut best = NO_COST;
        for m0 in 0..=mg {
            for m1 in 0..=(mg - m0) {
                for m2 in 0..=(mg - m0 - m1) {
                    let m3 = mg - m0 - m1 - m2;
                    let mentsu = [m0, m1, m2, m3];
                    for pair_group in 0..4 {
                        if pg == 0 && pair_group > 0 {
                            continue;
                        }
                        let mut total = 0_u8;
                        let mut ok = true;
                        for g in 0..4 {
                            let p = usize::from(pg > 0 && g == pair_group);
                            let cost = group_cost[g][mentsu[g] as usize][p];
                            if cost == NO_COST {
                                ok = false;
                                break;
                            }
                            total = total.saturating_add(cost);
                        }
                        if ok {
                            best = best.min(total);
                        }
                    }
                }
            }
        }
        (best != NO_COST).then_some(best)
    }

    /// The cost table of one group, computed once per set of
    /// copies it holds.
    fn group_costs(&mut self, counts: &[u8; 34], group: u8) -> [[u8; 2]; 5] {
        let (lo, hi) = group_range(group);
        let mut key = [0_u8; 9];
        key[..(hi - lo) as usize].copy_from_slice(&counts[lo as usize..hi as usize]);
        if let Some(hit) = self.cache.get(&(group, key)) {
            return *hit;
        }
        let (mentsu, pairs) = &self.groups[group as usize];
        let mut table = [[NO_COST; 2]; 5];
        for (k, row) in table.iter_mut().enumerate() {
            for (p, cell) in row.iter_mut().enumerate() {
                *cell = group_min_cost(counts, &self.live, mentsu, pairs, k as u8, p as u8)
                    .unwrap_or(NO_COST);
            }
        }
        self.cache.insert((group, key), table);
        table
    }
}

impl GoalShape for ConstrainedShape {
    /// [`NO_COST`] for a goal this hand can no longer reach,
    /// which the DP reads as "further away than any horizon".
    fn distance(&mut self, counts: &[u8; 34], share: (u8, u8)) -> u8 {
        self.constrained_distance(counts, share.0, share.1)
            .unwrap_or(NO_COST)
    }

    fn acceptance(&mut self, counts: &mut [u8; 34], share: (u8, u8), dist: u8) -> Vec<u8> {
        let mut res = Vec::new();
        if dist == 0 {
            return res;
        }
        for tile in 0..34_usize {
            if counts[tile] >= 4 || self.live[tile] == 0 {
                continue;
            }
            counts[tile] += 1;
            let closer = self.distance(counts, share) < dist;
            counts[tile] -= 1;
            if closer {
                res.push(tile as u8);
            }
        }
        res
    }
}

/// The tiles of one group: a suit, or the honors.
const fn group_range(group: u8) -> (u8, u8) {
    if group < 3 {
        (group * 9, group * 9 + 9)
    } else {
        (27, 34)
    }
}

const fn block_tile(block: BlockShape) -> u8 {
    match block {
        BlockShape::Shuntsu(t) | BlockShape::Kotsu(t) | BlockShape::Pair(t) => t,
    }
}

/// Cheapest way for one suit (or the honors) to supply `k`
/// mentsu and `p` pairs from `mentsu`/`pairs`, by enumerating
/// multisets of blocks. `None` when no arrangement fits in the
/// tiles that exist.
fn group_min_cost(
    counts: &[u8; 34],
    live: &[u8; 34],
    mentsu: &[BlockShape],
    pairs: &[BlockShape],
    k: u8,
    p: u8,
) -> Option<u8> {
    fn walk(
        counts: &[u8; 34],
        live: &[u8; 34],
        blocks: &[BlockShape],
        from: usize,
        left: u8,
        demand: &mut [u8; 34],
        best: &mut Option<u8>,
    ) {
        if left == 0 {
            let mut cost = 0_u32;
            for (tile, &want) in demand.iter().enumerate() {
                let held = counts[tile];
                if want > held + live[tile] {
                    return;
                }
                cost += u32::from(want.saturating_sub(held));
            }
            let cost = cost.min(u32::from(u8::MAX)) as u8;
            *best = Some(best.map_or(cost, |b: u8| b.min(cost)));
            return;
        }
        // Blocks are chosen in index order, so each multiset is
        // built exactly once.
        for (i, &block) in blocks.iter().enumerate().skip(from) {
            // A block that would ask for a fifth copy of a tile
            // stops partway, so undo exactly what was applied.
            let wanted = block.demand();
            let mut applied = 0;
            for &(tile, copies) in &wanted {
                if demand[tile as usize] + copies > 4 {
                    break;
                }
                demand[tile as usize] += copies;
                applied += 1;
            }
            if applied == wanted.len() {
                walk(counts, live, blocks, i, left - 1, demand, best);
            }
            for &(tile, copies) in wanted.iter().take(applied) {
                demand[tile as usize] -= copies;
            }
        }
    }

    let mut best = None;
    let mut demand = [0_u8; 34];
    if p == 0 {
        walk(counts, live, mentsu, 0, k, &mut demand, &mut best);
        return best;
    }
    for &pair in pairs {
        for (tile, copies) in pair.demand() {
            demand[tile as usize] += copies;
        }
        walk(counts, live, mentsu, 0, k, &mut demand, &mut best);
        for (tile, copies) in pair.demand() {
            demand[tile as usize] -= copies;
        }
    }
    best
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

    const CLOSED: Context = Context {
        closed: true,
        seat: None,
        round: None,
    };

    #[test]
    fn han_and_points_climb_together() {
        let open = Context {
            closed: false,
            ..CLOSED
        };
        assert_eq!(Yaku::Tanyao.han(CLOSED), 1);
        assert_eq!(Yaku::Honitsu(0).han(CLOSED), 3);
        assert_eq!(Yaku::Honitsu(0).han(open), 2);
        assert_eq!(Yaku::Chinitsu(0).han(CLOSED), 6);
        assert!(points(6) > points(3));
        assert!(points(3) > points(1));
        assert_eq!(points(0), 0);
    }

    #[test]
    fn a_dragon_scores_once_a_double_wind_twice() {
        let east = 27;
        assert_eq!(Yaku::Yakuhai(33).han(CLOSED), 1, "chun is always a yaku");
        assert_eq!(
            Yaku::Yakuhai(east).han(CLOSED),
            0,
            "not my wind, not my yaku"
        );
        let seat_only = Context {
            seat: Some(east),
            ..CLOSED
        };
        assert_eq!(Yaku::Yakuhai(east).han(seat_only), 1);
        let double = Context {
            seat: Some(east),
            round: Some(east),
            ..CLOSED
        };
        assert_eq!(Yaku::Yakuhai(east).han(double), 2);
    }

    #[test]
    fn yakuhai_holds_its_triplet_back_and_shortens_the_goal() {
        // Two chun already: the triplet owes one more draw, and
        // the rest of the hand is asked for three mentsu, not
        // four, with the chun struck out of it.
        let tiles = hand("234m567p11s CC").unwrap();
        let live = [4_u8; 34];
        let red = Yaku::Yakuhai(33)
            .reduce(CLOSED, &tiles, &live, 4, 1)
            .unwrap();
        assert_eq!(red.prepaid, 1);
        assert_eq!(red.committed, Some((33, 1)));
        assert_eq!((red.mg, red.pg), (3, 1));
        assert_eq!(red.tiles[33], 0, "the chun is held back");
        assert_eq!(red.live[33], 0, "and cannot be drawn for anything else");
    }

    #[test]
    fn yakuhai_is_out_of_reach_once_its_copies_are_gone() {
        // One chun held, so the triplet needs two more.
        let tiles = hand("234m567p11s C").unwrap();
        let mut live = [4_u8; 34];
        live[33] = 3;
        assert!(
            Yaku::Yakuhai(33)
                .reduce(CLOSED, &tiles, &live, 4, 1)
                .is_some()
        );
        live[33] = 1;
        assert!(
            Yaku::Yakuhai(33)
                .reduce(CLOSED, &tiles, &live, 4, 1)
                .is_none(),
            "two more needed, one left"
        );
    }

    #[test]
    fn a_mask_yaku_reduces_to_the_same_goal() {
        let tiles = hand("123m123p11z").unwrap();
        let red = Yaku::Honitsu(1)
            .reduce(CLOSED, &tiles, &[4; 34], 4, 1)
            .unwrap();
        assert_eq!((red.mg, red.pg, red.prepaid), (4, 1, 0));
        assert_eq!(red.committed, None);
        assert_eq!(red.tiles[0], 0, "manzu struck out");
        assert_eq!(red.live[0], 0, "and dead to future draws");
        assert_eq!(red.live[9], 4, "pinzu still drawable");
    }

    #[test]
    fn chanta_distance_is_zero_on_a_finished_chanta_hand() {
        // 123m 789p 111s 999s EE: every block touches an end.
        let tiles = hand("123m789p111999sEE").unwrap();
        assert_eq!(
            Yaku::Chanta.distance(CLOSED, &tiles, &[4; 34], 4, 1),
            Some(0)
        );
        // The honor pair is what junchan forbids.
        assert!(Yaku::Junchan.distance(CLOSED, &tiles, &[4; 34], 4, 1) > Some(0));
    }

    #[test]
    fn chanta_refuses_the_arrangements_a_tile_mask_would_allow() {
        // 123m twice keeps 2m and 3m honestly, but the 33m pair
        // is not a chanta pair, so this hand is not one draw
        // from chanta the way a {1,2,3,7,8,9} mask would claim.
        let tiles = hand("112233m789p111s33m").unwrap();
        let masked_would_say = 0;
        let actual = Yaku::Chanta
            .distance(CLOSED, &tiles, &[4; 34], 4, 1)
            .unwrap();
        assert!(
            actual > masked_would_say,
            "a 33m pair cannot be a chanta pair, but got distance {actual}"
        );
    }

    #[test]
    fn chanta_costs_what_the_blocks_cost() {
        // 123m 789p 111s EE and a lone 9s: the fifth block is a
        // 9s triplet, two draws away.
        let tiles = hand("123m789p111s9sEE").unwrap();
        assert_eq!(
            Yaku::Chanta.distance(CLOSED, &tiles, &[4; 34], 4, 1),
            Some(2)
        );
    }

    #[test]
    fn toitoi_counts_the_pairs_it_still_owes() {
        // Four pairs and a fifth block: four of them become
        // triplets (one draw each) and one stays the pair.
        let tiles = hand("11m22p33s44s55s6z7z").unwrap();
        assert_eq!(
            Yaku::Toitoi.distance(CLOSED, &tiles, &[4; 34], 4, 1),
            Some(4)
        );
        // A run is worth nothing to toitoi, which has to build
        // all five blocks from scratch around it.
        // A run is worth nothing to toitoi as a run: each of
        // its tiles is one copy toward a kotsu and no more.
        let runs = hand("123m456p789s11z22z").unwrap();
        assert_eq!(
            Yaku::Toitoi.distance(CLOSED, &runs, &[4; 34], 4, 1),
            Some(7),
            "two honor pairs cost one each, two kotsu two each, a new pair one"
        );
    }

    #[test]
    fn pinfu_refuses_a_kotsu_and_a_yakuhai_pair() {
        // Four runs plus a chun pair: a complete hand, and not
        // a pinfu one, because the pair scores a yakuhai.
        let tiles = hand("123m456m789m123pCC").unwrap();
        assert_eq!(
            super::super::structure::shape_distance(&tiles, 4, 1),
            0,
            "the plain goal is met"
        );
        assert_eq!(
            Yaku::Pinfu.distance(CLOSED, &tiles, &[4; 34], 4, 1),
            Some(2),
            "every tile is spoken for by a run, so the pair is built from scratch"
        );
        // The same shape with a south pair is pinfu once the
        // seat and round say south scores nothing.
        let south = hand("123m456m789m123pSS").unwrap();
        let east = Context {
            seat: Some(27),
            round: Some(27),
            ..CLOSED
        };
        assert_eq!(Yaku::Pinfu.distance(east, &south, &[4; 34], 4, 1), Some(0));
        assert!(
            Yaku::Pinfu.distance(CLOSED, &south, &[4; 34], 4, 1) > Some(0),
            "with no seat or round, every wind is treated as one that might score"
        );
        // A triplet is not a pinfu block however finished it is.
        let kotsu = hand("111m456m789m123p55p").unwrap();
        assert!(Yaku::Pinfu.distance(CLOSED, &kotsu, &[4; 34], 4, 1) > Some(0));
    }

    #[test]
    fn constrained_acceptance_is_not_the_plain_hands_acceptance() {
        // 123m 789p 111s 99s and a 45m taatsu. The plain hand
        // is one draw from four mentsu and a pair, and 6m is
        // one of the two draws; chanta cannot build 456m at
        // all, so 6m leaves it exactly where it was. It is not
        // a subset the other way either: an east makes chanta
        // a fifth block that the plain hand, already one away,
        // has no use for.
        let tiles = hand("123m45m789p111s99s").unwrap();
        let acc = Yaku::Chanta
            .acceptance(CLOSED, &tiles, &[4; 34], 4, 1)
            .unwrap();
        let plain = super::super::structure::shape_stats(&tiles, &[(4, 1)]);
        let (six_man, east) = (5_u8, 27_u8);
        assert!(
            plain.acceptance.contains(&six_man),
            "{:?}",
            plain.acceptance
        );
        assert!(
            !acc.contains(&six_man),
            "456m is not a chanta block: {acc:?}"
        );
        assert!(acc.contains(&east), "{acc:?}");
        assert!(!plain.acceptance.contains(&east), "{:?}", plain.acceptance);
    }

    #[test]
    fn a_yaku_that_constrains_tiles_has_no_constrained_acceptance() {
        let tiles = hand("123m123p11z").unwrap();
        assert!(
            Yaku::Honitsu(1)
                .acceptance(CLOSED, &tiles, &[4; 34], 4, 1)
                .is_none(),
            "its reduction is an ordinary hand; the ordinary analysis answers"
        );
    }

    #[test]
    fn toitoi_is_suppressed_but_still_reachable_by_name() {
        assert!(!Yaku::candidates(CLOSED).contains(&Yaku::Toitoi));
        assert!(Yaku::candidates(CLOSED).contains(&Yaku::Pinfu));
        assert_eq!(Yaku::parse("toitoi"), Some(vec![Yaku::Toitoi]));
    }

    #[test]
    fn a_yaku_out_of_tiles_is_out_of_reach() {
        let tiles = hand("456m456p456s55p").unwrap();
        let mut live = [4_u8; 34];
        // No terminals or honors left anywhere.
        for tile in 0..34_u8 {
            if tile >= 27 || tile % 9 == 0 || tile % 9 == 8 {
                live[tile as usize] = 0;
            }
        }
        assert_eq!(Yaku::Chanta.distance(CLOSED, &tiles, &live, 4, 1), None);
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
