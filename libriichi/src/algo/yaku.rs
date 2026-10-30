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
//! Cross-block patterns — ittsu, sanshoku, iipeiko — are a
//! third kind, and are not yet offered as goals. Their
//! constraint is not a predicate on blocks at all but a demand
//! for particular ones, which no [`LegalBlocks`] list can
//! express. What they need is [`ConstrainedShape::anchored`]:
//! the demanded blocks are pinned into a group's search and the
//! rest of the hand is enumerated around them. An anchor lives
//! in one group, so the other three stay free and keep the
//! per-suit factoring intact; what crosses suits is only the
//! choice of anchor, and there is a short list of those.

use super::forms::{Form, FormShape};
use super::point::Point;
use super::structure::{GoalShape, PlanScorer, ShapeId, ShapedCell};
use std::collections::HashMap;

/// What the analyzer has been told about the hand's situation.
///
/// Every field it lacks makes it blind rather than wrong: with
/// no seat or round wind the wind yaku simply are not candidates,
/// which understates the hand instead of inventing a yaku it may
/// not have.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Context {
    /// Whether the hand will stay closed. Open hands give up the
    /// riichi han and score the flushes one lower.
    pub closed: bool,
    /// Seat wind, as a tile index, if known.
    pub seat: Option<u8>,
    /// Round wind, as a tile index, if known.
    pub round: Option<u8>,
}

impl Context {
    /// Whether the hand is the dealer's: its seat is East. An
    /// unknown seat is nobody's, and not the dealer.
    pub const fn dealer(&self) -> bool {
        matches!(self.seat, Some(27))
    }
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
    /// Every block contains a terminal or an honor, and one at
    /// least is a run.
    Chanta,
    /// Every block contains a terminal, no honors appear, and
    /// one block at least is a run.
    Junchan,
    /// All triplets: four kotsu and a pair.
    Toitoi,
    /// Honroutou: terminals and honors only, at least one of
    /// each. In four mentsu and a pair that is all triplets, so
    /// it always comes with toitoi.
    Honroutou,
    /// Tsuuiisou: honors only. A yakuman, in four mentsu and a
    /// pair or as seven honor pairs.
    Tsuuiisou,
    /// Chinroutou: terminals only. A yakuman, and only ever four
    /// triplets and a pair: six terminal kinds are too few for
    /// seven pairs.
    Chinroutou,
    /// All runs, a pair that scores no yakuhai, and a two-sided
    /// wait. The wait is only known one draw from home, so
    /// further out pinfu is credited on its blocks alone.
    Pinfu,
    /// Ittsu: 123, 456 and 789 of one suit.
    Ittsu(u8),
    /// Sanshoku doujun: the same run in all three suits, named
    /// by the number it starts on, 0 for 123.
    Sanshoku(u8),
    /// Sanshoku doukou: the same triplet in all three suits,
    /// named by its number, 0 for 111.
    Doukou(u8),
    /// Iipeiko: one run twice, named by the tile it starts on.
    Iipeiko(u8),
    /// Sanankou: three concealed triplets. Like the two below
    /// it, an outcome a reading lands rather than a goal to plan
    /// toward: it is never in [`Yaku::all`], and only
    /// [`credit_outcome`] produces it.
    Sanankou,
    /// Suuankou: four concealed triplets, won on the pair. A
    /// yakuman, so it replaces every other credit.
    Suuankou,
    /// Ryanpeiko: two iipeiko in one closed hand, worth three han
    /// rather than their two.
    Ryanpeiko,
    /// Kokushi musou, and the next, chiitoitsu: hands that are
    /// not four mentsu and a pair at all. Each is a goal of its
    /// own, read and priced apart ([`Form`]), and never in
    /// [`Yaku::all`]: no standard reading lands either.
    Kokushi,
    /// Chiitoitsu: seven pairs, at 25 fu.
    Chiitoitsu,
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
    /// analysis — the blocks the yaku demands and you have yet
    /// to fill.
    pub prepaid: u8,
    /// The blocks held back, with what the hand already holds
    /// toward each. One for yakuhai; three for ittsu and the
    /// sanshoku pair; empty for a yaku that demands nothing.
    pub committed: Vec<PlannedBlock>,
}

/// The three suits, in the order their tiles appear in a
/// 34-slot count array.
const SUITS: [&str; 3] = ["m", "p", "s"];

/// Haku, hatsu and chun: the honors that score a triplet
/// whatever the seat and round are.
const DRAGONS: [u8; 3] = [31, 32, 33];

/// The tile every run in the game starts on: 1m through 7m,
/// then the same in pinzu and souzu.
const RUNS: [u8; 21] = {
    let mut res = [0_u8; 21];
    let mut at = 0;
    while at < 21 {
        res[at] = (at / 7 * 9 + at % 7) as u8;
        at += 1;
    }
    res
};

/// How the honors are written in a hand string, in tile order.
const HONORS: [&str; 7] = ["E", "S", "W", "N", "P", "F", "C"];

impl Yaku {
    /// Every yaku this module can plan toward, whether or not
    /// it is offered by default; see [`Yaku::suppressed`] and
    /// [`Yaku::candidates`].
    ///
    /// Still deliberately small. Sanankou, suuankou and
    /// ryanpeiko are absent: they are credited to readings that
    /// land them ([`credit_outcome`]) but are not goals. Two runs
    /// each doubled is a pair of runs to name, two hundred-odd
    /// variants no goal list can prune to one useful row, and a
    /// concealed triplet is only concealed if nobody calls it,
    /// which a plan cannot promise.
    pub fn all() -> impl Iterator<Item = Self> {
        std::iter::once(Self::Tanyao)
            .chain((0..3).map(Self::Honitsu))
            .chain((0..3).map(Self::Chinitsu))
            .chain(DRAGONS.map(Self::Yakuhai))
            .chain([
                Self::Chanta,
                Self::Junchan,
                Self::Pinfu,
                Self::Toitoi,
                Self::Honroutou,
                Self::Tsuuiisou,
                Self::Chinroutou,
            ])
            .chain((0..3).map(Self::Ittsu))
            .chain((0..7).map(Self::Sanshoku))
            .chain((0..9).map(Self::Doukou))
            .chain(RUNS.map(Self::Iipeiko))
    }

    /// Yaku left out of the default candidate list, however
    /// close they are, because the analyzer would price them
    /// wrongly rather than merely roughly.
    ///
    /// Toitoi, honroutou and the triplet sanshoku are the list,
    /// for one reason. Their unfinished blocks are pairs waiting on two
    /// live copies, which is a terrible draw and a fine *call*
    /// — and calls are not modelled, so the analyzer sees only
    /// the bad half. Ranked against goals whose cost it does
    /// model they would lose every time and say nothing true in
    /// the process. `--yaku toitoi` and `--yaku doukou` ask for
    /// them anyway, which is the honest way to offer them.
    pub const fn suppressed(self) -> bool {
        matches!(self, Self::Toitoi | Self::Honroutou | Self::Doukou(_))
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
            Self::Honroutou => "honroutou".to_owned(),
            Self::Tsuuiisou => "tsuuiisou".to_owned(),
            Self::Chinroutou => "chinroutou".to_owned(),
            Self::Pinfu => "pinfu".to_owned(),
            Self::Ittsu(s) => format!("ittsu({})", SUITS[s as usize]),
            Self::Sanshoku(n) => format!("sanshoku({}{}{})", n + 1, n + 2, n + 3),
            Self::Doukou(n) => format!("doukou({})", n + 1),
            Self::Iipeiko(t) => {
                let (num, suit) = (t % 9 + 1, SUITS[(t / 9) as usize]);
                format!("iipeiko({}{}{}{suit})", num, num + 1, num + 2)
            }
            Self::Sanankou => "sanankou".to_owned(),
            Self::Suuankou => "suuankou".to_owned(),
            Self::Ryanpeiko => "ryanpeiko".to_owned(),
            Self::Kokushi => "kokushi".to_owned(),
            Self::Chiitoitsu => "chiitoitsu".to_owned(),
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
            "honroutou" => return Some(vec![Self::Honroutou]),
            "tsuuiisou" => return Some(vec![Self::Tsuuiisou]),
            "chinroutou" => return Some(vec![Self::Chinroutou]),
            "kokushi" => return Some(vec![Self::Kokushi]),
            "chiitoitsu" => return Some(vec![Self::Chiitoitsu]),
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
        // A sanshoku or a doukou is named by a number rather
        // than a suit, since it spans all three. Only the first
        // digit is read, so `sanshoku(123)` and `sanshoku(1)`
        // are the same request.
        if let Some((kind, count)) = match kind {
            "sanshoku" => Some((Self::Sanshoku as fn(u8) -> Self, 7_u8)),
            "doukou" => Some((Self::Doukou as fn(u8) -> Self, 9_u8)),
            _ => None,
        } {
            return match suit {
                None => Some((0..count).map(kind).collect()),
                Some(num) => {
                    let n = num.chars().next()?.to_digit(10)? as u8;
                    (1..=count).contains(&n).then(|| vec![kind(n - 1)])
                }
            };
        }
        // An iipeiko is named by the run itself, `123m`, since
        // it is one run in one suit rather than a number or a
        // suit alone. Only the first digit and the suit letter
        // are read.
        if kind == "iipeiko" {
            return match suit {
                None => Some(RUNS.map(Self::Iipeiko).to_vec()),
                Some(run) => {
                    let num = run.chars().next()?.to_digit(10)? as u8;
                    let suit = SUITS.iter().position(|&s| run.ends_with(s))? as u8;
                    (1..=7)
                        .contains(&num)
                        .then(|| vec![Self::Iipeiko(suit * 9 + num - 1)])
                }
            };
        }
        let suits: Vec<u8> = match suit {
            None => (0..3).collect(),
            Some(s) => vec![SUITS.iter().position(|&x| x == s)? as u8],
        };
        match kind {
            "honitsu" => Some(suits.into_iter().map(Self::Honitsu).collect()),
            "chinitsu" => Some(suits.into_iter().map(Self::Chinitsu).collect()),
            "ittsu" => Some(suits.into_iter().map(Self::Ittsu).collect()),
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
            Self::Honroutou => tile >= 27 || num % 8 == 0,
            Self::Tsuuiisou => tile >= 27,
            Self::Chinroutou => tile < 27 && num % 8 == 0,
            // Yakuhai and chanta constrain which *blocks* may
            // be built, not which tiles may be held, so neither
            // forbids a tile outright; see
            // [`Yaku::legal_blocks`]. Junchan at least bars the
            // honors.
            // The anchored yaku demand blocks rather than
            // forbidding tiles, so they forbid none either;
            // see [`Yaku::anchor`].
            Self::Yakuhai(_)
            | Self::Chanta
            | Self::Toitoi
            | Self::Pinfu
            | Self::Ittsu(_)
            | Self::Sanshoku(_)
            | Self::Doukou(_)
            | Self::Iipeiko(_)
            | Self::Sanankou
            | Self::Suuankou
            | Self::Ryanpeiko
            | Self::Kokushi
            | Self::Chiitoitsu => true,
            Self::Junchan => tile < 27,
        }
    }

    /// The blocks this yaku demands of a hand, for the yaku
    /// that demand rather than forbid.
    ///
    /// This is the third kind of constraint the module knows,
    /// and the one that makes the cross-block family
    /// expressible at all. Tanyao forbids tiles; chanta forbids
    /// blocks; ittsu forbids nothing and *asks* for 123, 456
    /// and 789 of a suit. A demand is a block already chosen,
    /// so the rest of the hand goes on being the ordinary
    /// question with those blocks pinned into it — which is
    /// what [`ConstrainedShape::anchored`] and [`Yaku::reduce`]
    /// each do with the answer.
    ///
    /// Yakuhai is one of these, and always was: it asks for a
    /// triplet of one honor and says nothing about the rest.
    pub fn anchor(self) -> Option<Vec<[u8; 34]>> {
        let run = |start: u8| {
            let mut want = [0_u8; 34];
            for tile in start..start + 3 {
                want[tile as usize] = 1;
            }
            want
        };
        let kotsu = |tile: u8| {
            let mut want = [0_u8; 34];
            want[tile as usize] = 3;
            want
        };
        match self {
            Self::Yakuhai(t) => Some(vec![kotsu(t)]),
            Self::Ittsu(s) => Some((0..3).map(|i| run(s * 9 + i * 3)).collect()),
            Self::Sanshoku(n) => Some((0..3).map(|s| run(s * 9 + n)).collect()),
            Self::Doukou(n) => Some((0..3).map(|s| kotsu(s * 9 + n)).collect()),
            Self::Iipeiko(t) => Some(vec![run(t), run(t)]),
            _ => None,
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
        if let Some(form) = self.form() {
            return ((mg, pg) == (4, 1))
                .then(|| FormShape::new(form, counts, live).reach(counts))
                .flatten();
        }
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
        if self.legal_blocks(ctx).is_some() || self.form().is_some() {
            return None;
        }
        let mut restricted_live = *live;
        for (tile, copies) in restricted_live.iter_mut().enumerate() {
            if !self.allows(tile as u8) {
                *copies = 0;
            }
        }
        let Some(anchor) = self.anchor() else {
            return Some(Reduction {
                tiles: self.restrict(counts),
                live: restricted_live,
                mg,
                pg,
                prepaid: 0,
                committed: Vec::new(),
            });
        };
        if usize::from(mg) < anchor.len() {
            return None;
        }
        let mut want = [0_u8; 34];
        for block in &anchor {
            for (w, b) in want.iter_mut().zip(block.iter()) {
                *w += b;
            }
        }
        // The anchor takes what the hand holds before it buys
        // anything: drawing a copy already in hand costs a draw
        // to save the remainder at most one, so it can tie and
        // never win.
        let mut tiles = *counts;
        for (tile, &wanted) in want.iter().enumerate() {
            if wanted == 0 {
                continue;
            }
            if wanted > counts[tile] + live[tile] {
                return None;
            }
            let held = counts[tile].min(wanted);
            tiles[tile] -= held;
            restricted_live[tile] = restricted_live[tile].saturating_sub(wanted - held);
            // What the anchor leaves behind may be a single
            // copy with no second to draw, and a lone honor is
            // no block: nothing but another copy of itself can
            // use it. Striking it is what lets a yakuhai
            // reduction stay exact.
            //
            // A number is not in that position, however few
            // copies are left. The fourth 3m the anchor's
            // triplet did not take still walks into 345m, so
            // striking it would price a run the hand already
            // half holds as one it has to buy.
            if tile >= 27 && tiles[tile] + restricted_live[tile] < 2 {
                tiles[tile] = 0;
                restricted_live[tile] = 0;
            }
        }
        // The held copies are shared out block by block, so
        // each one can say what it holds and what it still
        // wants.
        let mut pool: [u8; 34] = std::array::from_fn(|t| counts[t].min(want[t]));
        let committed: Vec<PlannedBlock> = anchor
            .iter()
            .map(|w| {
                let held = std::array::from_fn(|t| {
                    let take = w[t].min(pool[t]);
                    pool[t] -= take;
                    take
                });
                PlannedBlock {
                    want: *w,
                    held,
                    share: (1, 0),
                }
            })
            .collect();
        Some(Reduction {
            tiles,
            live: restricted_live,
            mg: mg - anchor.len() as u8,
            pg,
            prepaid: committed.iter().map(PlannedBlock::need).sum(),
            committed,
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
            // Ittsu and the run sanshoku are chanta's price
            // and lose their han the same way when the hand
            // opens. The triplet sanshoku, alone among the
            // three, keeps both.
            Self::Chanta | Self::Ittsu(_) | Self::Sanshoku(_) => 1 + u8::from(ctx.closed),
            Self::Toitoi | Self::Honroutou | Self::Doukou(_) | Self::Sanankou => 2,
            // Neither survives an open hand at all, rather than
            // merely scoring less; see [`Yaku::requires_closed`].
            Self::Pinfu | Self::Iipeiko(_) => u8::from(ctx.closed),
            Self::Ryanpeiko => 3 * u8::from(ctx.closed),
            Self::Chiitoitsu => 2 * u8::from(ctx.closed),
            Self::Kokushi => 13 * u8::from(ctx.closed),
            // A yakuman is priced at the han that reach the
            // yakuman limit; see [`Yaku::yakuman`].
            Self::Suuankou | Self::Tsuuiisou | Self::Chinroutou => 13,
        }
    }

    /// Whether `want` — a finished block, as copies of each
    /// tile — is one this yaku accepts in the role `share`
    /// gives it.
    ///
    /// A yaku that constrains tiles accepts any block built
    /// from tiles it allows; one that constrains blocks accepts
    /// only the blocks on its own list, and cares which of them
    /// is the pair.
    pub fn permits_block(self, ctx: Context, want: &[u8; 34], share: (u8, u8)) -> bool {
        match self.legal_blocks(ctx) {
            None => (0..34_u8).all(|t| want[t as usize] == 0 || self.allows(t)),
            Some(legal) => {
                let candidates = if share.1 > 0 {
                    &legal.pairs
                } else {
                    &legal.mentsu
                };
                candidates.iter().any(|b| b.counts() == *want)
            }
        }
    }

    /// Copies of each tile a hand may still draw if it is to
    /// score every yaku in `set`, given what is left in the
    /// wall. A tile any of them forbids is dead.
    pub fn live_for(set: &[Self], live: &[u8; 34]) -> [u8; 34] {
        let mut res = *live;
        for (tile, copies) in res.iter_mut().enumerate() {
            if !set.iter().all(|y| y.allows(tile as u8)) {
                *copies = 0;
            }
        }
        res
    }

    /// Whether `self` already implies `other`, so that counting
    /// both would count one hand's han twice. A flush is the
    /// case that matters: every chinitsu is a honitsu.
    pub const fn supersedes(self, other: Self) -> bool {
        match (self, other) {
            (Self::Chinitsu(a), Self::Honitsu(b)) => a == b,
            (Self::Junchan, Self::Chanta) => true,
            _ => false,
        }
    }

    /// The sets of yaku whose blocks, beside this one's, leave
    /// only the hands this one's own constraint admits but the
    /// rules do not credit it on. A honitsu in a second suit
    /// leaves the honors alone: a hand of nothing else is
    /// tsuuiisou, a flush in no suit, and not a honitsu in every
    /// suit at once. Toitoi beside chanta leaves no run, and
    /// chanta needs one: terminal and honor triplets alone are
    /// honroutou, and without the honors chinroutou. Honroutou
    /// needs a terminal and an honor both: junchan's tiles leave
    /// it no honor (chinroutou), and two honitsu leave it no
    /// terminal (tsuuiisou).
    ///
    /// A set is credited with this yaku only where the reading
    /// cannot just as freely finish as each of those hands. The
    /// hand it finishes as instead is credited apart — tsuuiisou
    /// and chinroutou are yaku of their own, honroutou too — so
    /// dropping the credit loses nothing.
    pub(crate) fn degenerate(self) -> Vec<Vec<Self>> {
        match self {
            Self::Honitsu(s) => vec![vec![Self::Honitsu((s + 1) % 3)]],
            Self::Chanta | Self::Junchan => vec![vec![Self::Toitoi]],
            Self::Honroutou => vec![
                vec![Self::Junchan],
                vec![Self::Honitsu(0), Self::Honitsu(1)],
            ],
            _ => Vec::new(),
        }
    }

    /// Yaku that are one plan at a different number, of which
    /// only the closest is worth offering.
    ///
    /// Nine doukou and seven sanshoku are the same advice nine
    /// and seven times over, and a goal list that showed them
    /// all would bury the hand under near-identical rows. The
    /// flushes are deliberately not a family: honitsu in manzu
    /// and honitsu in souzu are different hands to build, not
    /// one hand at two prices.
    pub const fn family(self) -> Option<u8> {
        match self {
            Self::Ittsu(_) => Some(0),
            Self::Sanshoku(_) => Some(1),
            Self::Doukou(_) => Some(2),
            Self::Iipeiko(_) => Some(3),
            _ => None,
        }
    }

    /// Whether the hand must stay closed to score this yaku at
    /// all. Only pinfu is: the flushes and chanta merely score
    /// better closed.
    pub const fn requires_closed(self) -> bool {
        matches!(
            self,
            Self::Pinfu | Self::Iipeiko(_) | Self::Ryanpeiko | Self::Kokushi | Self::Chiitoitsu
        )
    }

    /// Whether this is a yakuman: it pays the limit by itself,
    /// and nothing else in the hand is counted beside it.
    pub const fn yakuman(self) -> bool {
        matches!(
            self,
            Self::Suuankou | Self::Kokushi | Self::Tsuuiisou | Self::Chinroutou
        )
    }

    /// The irregular form this yaku is, for the two that are one.
    pub const fn form(self) -> Option<Form> {
        match self {
            Self::Kokushi => Some(Form::Kokushi),
            Self::Chiitoitsu => Some(Form::Chiitoitsu),
            _ => None,
        }
    }

    /// Whether this yaku constrains which tiles may be held and
    /// nothing else: the yaku a chiitoitsu can carry.
    pub const fn tile_mask(self) -> bool {
        matches!(
            self,
            Self::Tanyao
                | Self::Honitsu(_)
                | Self::Chinitsu(_)
                | Self::Honroutou
                | Self::Tsuuiisou
                | Self::Chinroutou
        )
    }
}

/// One cell of a finished reading of a hand: the tiles it
/// holds, the share of the goal it is committed to, and the
/// draws it still owes toward that share.
///
/// A plan is a list of these covering the whole hand, which is
/// what [`Pricer`] prices.
#[derive(Debug, Clone, Copy)]
pub struct Cell {
    pub counts: [u8; 34],
    pub share: (u8, u8),
    pub dist: u8,
    /// The finished block this cell is already committed to,
    /// as copies of each tile, where it is committed to one —
    /// the triplet a yakuhai goal holds out of its tree, or a
    /// block a constrained arrangement has chosen.
    ///
    /// Saying so is load-bearing: a cell owing three draws and
    /// holding nothing otherwise reads as *any* block, which
    /// hands a hand every yakuhai at once and hands pinfu a run
    /// it is never going to get.
    pub block: Option<[u8; 34]>,
}

/// Which yaku a finished reading of a hand reaches, and at what
/// extra cost.
///
/// This is the other half of the module. [`Yaku::distance`]
/// asks "what would it cost to aim the whole hand at this
/// yaku"; the pricer asks the reverse — given a reading the
/// analyzer has already chosen, which yaku come with it for
/// free. That is the question a plan row needs answered, and it
/// is the question that lets several yaku be counted at once
/// instead of one per goal.
///
/// It works because every yaku here except yakuhai is a
/// predicate on blocks, and a plan already partitions the hand
/// into cells whose blocks never span two cells. So the cost of
/// a yaku is the sum of what it costs each cell, and a yaku is
/// free exactly when that sum is the plan's own distance.
/// Yakuhai is the exception and is handled apart: it is not a
/// constraint on every block but the demand for one, so it
/// costs the cheapest cell that can carry it.
pub struct Pricer {
    ctx: Context,
    live: [u8; 34],
    candidates: Vec<Yaku>,
    /// The shape of a set of yaku with some of its demanded
    /// blocks pinned into it, kept because the same questions
    /// recur across every cell of every reading of a hand and
    /// because each shape's own cost tables stay warm inside
    /// it. `None` where the set says nothing a shape could
    /// carry, and the tile masks say it all.
    shapes: HashMap<ShapeKey, Option<ConstrainedShape>>,
}

/// One question a cell is asked: the yaku that must accept
/// everything it builds, and the blocks it has been asked to
/// build. The blocks are sorted, so two orders of the same
/// demand are one entry.
type ShapeKey = (Vec<Yaku>, Vec<[u8; 34]>);

/// Where a reading builds a set's demands: the yaku that only
/// forbid, and the finished blocks asked of each cell.
pub type Placement = (Vec<Yaku>, Vec<Vec<[u8; 34]>>);

/// The blocks one group accepts: mentsu, then pairs.
type GroupBlocks = (Vec<BlockShape>, Vec<BlockShape>);

/// Stands in for "this cell cannot serve this yaku at all".
const UNREACHABLE: u8 = u8::MAX;

/// How many demanded blocks one reading is checked for at
/// once. The assignment search doubles with each one, so the
/// cap matters — but it costs nothing, because it is the hand
/// itself: every demanded block is a mentsu, a hand has four,
/// and a set wanting more than four distinct blocks cannot be
/// satisfied by any hand at all. Refusing it is the right
/// answer and not merely an affordable one.
///
/// That holds only because a set's demands are merged rather
/// than piled up: sanshoku and iipeiko both wanting 123m want
/// one block between them, not two. See [`Pricer::jointly_free`].
const MAX_DEMANDS: usize = 4;

impl Pricer {
    /// Prices against every yaku worth han in this context.
    ///
    /// Note that [`Yaku::suppressed`] does not apply here.
    /// Toitoi and the triplet sanshoku are held out of the
    /// *goal* list because the analyzer misprices the cost of
    /// aiming at them, having no model of calls. Crediting a
    /// reading that already has the triplets involves no such
    /// estimate — the reading is in front of us — so there is
    /// nothing to suppress.
    pub fn new(ctx: Context, live: &[u8; 34]) -> Self {
        let mut candidates: Vec<Yaku> = Yaku::all()
            .chain(
                [ctx.seat, ctx.round]
                    .into_iter()
                    .flatten()
                    .map(Yaku::Yakuhai),
            )
            .filter(|y| y.han(ctx) > 0)
            .collect();
        candidates.sort_unstable();
        candidates.dedup();
        Self {
            ctx,
            live: *live,
            candidates,
            shapes: HashMap::new(),
        }
    }

    /// The yaku this reading reaches without paying a draw for
    /// them, with the ones another already implies dropped; see
    /// [`Yaku::supersedes`].
    pub fn yaku_of(&mut self, cells: &[Cell]) -> Vec<Yaku> {
        let dist: u32 = cells.iter().map(|c| u32::from(c.dist)).sum();
        let mut free: Vec<Yaku> = self
            .candidates
            .clone()
            .into_iter()
            .filter(|&yaku| self.jointly_free(&[yaku], cells, dist))
            .collect();

        // Free one at a time is not free together, and asking
        // one at a time is the mistake this module keeps making.
        // A cell that has not decided what it is looks free to
        // toitoi and free to pinfu; three dragons all point at
        // the same three draws; an ittsu and a dragon triplet
        // want the same cell to be two different mentsu. So the
        // set is built up rather than collected, richest first,
        // and a yaku joins it only while the whole set still
        // fits one reading.
        let ctx = self.ctx;
        free.sort_by_key(|y| std::cmp::Reverse(y.han(ctx)));
        let mut kept: Vec<Yaku> = Vec::new();
        for yaku in free {
            kept.push(yaku);
            if !self.jointly_free(&kept, cells, dist) {
                kept.pop();
            }
        }
        let implied: Vec<Yaku> = kept
            .iter()
            .copied()
            .filter(|&y| kept.iter().any(|&other| other.supersedes(y)))
            .collect();
        kept.retain(|y| !implied.contains(y));
        kept.sort_unstable();
        kept
    }

    /// Whether one reading of `cells` satisfies every yaku in
    /// `set` at once, without paying a draw for any of them.
    ///
    /// The set splits in two. What the yaku that *forbid* cost
    /// is the sum of what they cost each cell, because a plan
    /// partitions the hand into cells whose blocks never span
    /// two of them. What the yaku that *demand* cost is not a
    /// sum at all — their blocks have to be found somewhere,
    /// and a cell can only be spent once — so their blocks are
    /// distributed over the cells and the whole reading is
    /// priced once per distribution; see [`Self::carry`].
    ///
    /// A yaku whose constraint also admits a hand it is not —
    /// see [`Yaku::degenerate`] — is free only where that hand
    /// is not.
    fn jointly_free(&mut self, set: &[Yaku], cells: &[Cell], dist: u32) -> bool {
        self.placement(set, cells, dist).is_some()
            && set.iter().flat_map(|y| y.degenerate()).all(|other| {
                let with: Vec<Yaku> = set.iter().copied().chain(other).collect();
                self.placement(&with, cells, dist).is_none()
            })
    }

    /// Where a reading builds the blocks `set` demands: the
    /// yaku that merely forbid, whose constraint every cell
    /// carries, and one list of finished blocks per cell.
    /// `None` when no distribution of the demands leaves the
    /// reading at `dist` draws — which is what "the set does
    /// not fit this reading" means.
    ///
    /// The caller that wants the *odds* of landing a set needs
    /// this and not just the yes: a cell's chance of arriving
    /// as an ittsu's 456m is not its chance of arriving as any
    /// mentsu, and nothing but the placement says which cell
    /// was asked for what.
    pub fn placement(&mut self, set: &[Yaku], cells: &[Cell], dist: u32) -> Option<Placement> {
        let (demanding, rest): (Vec<Yaku>, Vec<Yaku>) =
            set.iter().partition(|y| y.anchor().is_some());
        // Two yaku asking for the same block ask for it once.
        // Sanshoku(123) wants a 123m and iipeiko wants two, and
        // between them they want two, not three: a hand is
        // both exactly when it holds the larger demand. Piling
        // the anchors up instead would charge a mentsu the
        // hand never has to build, and 123m 123m 123p 123s 55z
        // would come back one han short of what it is.
        let mut demands: Vec<[u8; 34]> = Vec::new();
        for anchor in demanding.iter().filter_map(|y| y.anchor()) {
            for block in &anchor {
                let wants = anchor.iter().filter(|b| *b == block).count();
                let has = demands.iter().filter(|b| *b == block).count();
                if has < wants {
                    demands.push(*block);
                }
            }
        }
        if demands.len() > MAX_DEMANDS {
            return None;
        }
        demands.sort_unstable();
        let placed = self.carry(&rest, &demands, cells, dist)?;
        Some((rest, placed))
    }

    /// Whether `cells` can build every block in `demands` and
    /// still reach their shares in `dist` draws, with
    /// everything they build acceptable to `rest`.
    ///
    /// Several demands may land in the same cell — a group
    /// holding 123456789m carries a whole ittsu — so this is a
    /// distribution and not a matching. Forcing a block on a
    /// cell can only make its obligation harder, never easier,
    /// which is what lets a partial sum over the draws already
    /// spent prune the search.
    fn carry(
        &mut self,
        rest: &[Yaku],
        demands: &[[u8; 34]],
        cells: &[Cell],
        dist: u32,
    ) -> Option<Vec<Vec<[u8; 34]>>> {
        // What each cell owes carrying each subset of the
        // demands. Computed up front so the search below is
        // arithmetic over a table rather than a walk that has
        // to borrow the shape cache at every step.
        let masks = 1_usize << demands.len();
        let mut table: Vec<Vec<u32>> = Vec::with_capacity(cells.len());
        for cell in cells {
            let mut row = Vec::with_capacity(masks);
            for mask in 0..masks {
                let picked: Vec<[u8; 34]> = (0..demands.len())
                    .filter(|i| mask >> i & 1 == 1)
                    .map(|i| demands[i])
                    .collect();
                // A cell cannot build more blocks than its
                // share has room for, so most subsets are out
                // before any work is done.
                let owed = if u32::from(cell.share.0) < picked.len() as u32 {
                    u32::from(UNREACHABLE)
                } else {
                    u32::from(self.cell_cost(rest, &picked, cell))
                };
                row.push(owed);
            }
            table.push(row);
        }

        // Hand out the demands. The base is every cell carrying
        // nothing; giving a cell a subset swaps its base for
        // that subset's cost, and the reading is free exactly
        // when some hand-out leaves the total where it was.
        let base: u32 = table
            .iter()
            .map(|row| row[0])
            .try_fold(0_u32, |acc, c| {
                (c != u32::from(UNREACHABLE)).then(|| acc + c)
            })
            .unwrap_or(u32::MAX);
        if base == u32::MAX {
            return None;
        }
        if demands.is_empty() {
            return (base == dist).then(|| vec![Vec::new(); cells.len()]);
        }
        /// The subset each cell was given, in cell order, for
        /// the first hand-out that leaves the total at `dist`.
        fn walk(
            table: &[Vec<u32>],
            at: usize,
            left: usize,
            total: u32,
            dist: u32,
            out: &mut Vec<usize>,
        ) -> bool {
            if left == 0 {
                return total == dist;
            }
            if at == table.len() || total > dist {
                return false;
            }
            // Every subset of what is left, this cell first.
            let mut sub = left;
            loop {
                let swapped = total - table[at][0] + table[at][sub];
                if table[at][sub] != u32::from(UNREACHABLE) && swapped <= dist {
                    out.push(sub);
                    if walk(table, at + 1, left ^ sub, swapped, dist, out) {
                        return true;
                    }
                    out.truncate(at);
                }
                if sub == 0 {
                    break;
                }
                sub = (sub - 1) & left;
            }
            false
        }
        let mut given = Vec::new();
        if !walk(&table, 0, masks - 1, base, dist, &mut given) {
            return None;
        }
        // Cells past the last one to be given anything carry
        // nothing.
        given.resize(cells.len(), 0);
        Some(
            given
                .into_iter()
                .map(|mask| {
                    (0..demands.len())
                        .filter(|i| mask >> i & 1 == 1)
                        .map(|i| demands[i])
                        .collect()
                })
                .collect(),
        )
    }

    /// Draws `cell` owes toward its share while building
    /// `demands`, with everything else it builds acceptable to
    /// `rest`, or [`UNREACHABLE`].
    fn cell_cost(&mut self, rest: &[Yaku], demands: &[[u8; 34]], cell: &Cell) -> u8 {
        // A cut cell is discarded before the hand is scored, so
        // its tiles constrain nothing — and can carry nothing.
        if cell.share == (0, 0) {
            return if demands.is_empty() { 0 } else { UNREACHABLE };
        }
        // A committed block costs what it costs. All a demand
        // can do is be it, and all the rest can do is accept it.
        if let Some(want) = cell.block.as_ref() {
            let served = match demands {
                [] => true,
                [one] => one == want,
                _ => false,
            };
            return if served
                && rest
                    .iter()
                    .all(|y| y.permits_block(self.ctx, want, cell.share))
            {
                cell.dist
            } else {
                UNREACHABLE
            };
        }
        let key = (rest.to_vec(), demands.to_vec());
        let mut shape = match self.shapes.remove(&key) {
            Some(hit) => hit,
            None => ConstrainedShape::intersect(rest, demands, self.ctx, &self.live),
        };
        let (mg, pg) = cell.share;
        let res = match shape.as_mut() {
            Some(shape) => shape
                .constrained_distance(&cell.counts, mg, pg)
                .unwrap_or(UNREACHABLE),
            // No shape, and a block demanded: the intersection
            // is empty, which is a contradiction and not an
            // absence. Ittsu wants 456m and chanta will not
            // have it, so this cell cannot serve both at any
            // price — and falling through to the tile masks
            // would price it as though neither had spoken.
            None if !demands.is_empty() => UNREACHABLE,
            // Nothing in the set constrains blocks and nothing
            // demands one, so what is left is the intersection
            // of their tile masks.
            None => {
                let mut counts = cell.counts;
                for (tile, held) in counts.iter_mut().enumerate() {
                    if !rest.iter().all(|y| y.allows(tile as u8)) {
                        *held = 0;
                    }
                }
                super::structure::shape_distance(&counts, mg, pg)
            }
        };
        self.shapes.insert(key, shape);
        res
    }

    pub const fn context(&self) -> Context {
        self.ctx
    }
}

/// Triplets a reading already holds complete and concealed: the
/// floor under sanankou and suuankou.
///
/// Only complete cells count, and in each only the triplets
/// every way of reading it agrees on, so whatever the rest of
/// the hand becomes and whichever reading the yaku beside it
/// chose, these are still triplets nobody called. A triplet
/// still forming is not counted even where it will finish: under
/// the ron assumption the winning tile may be the one that
/// completes it, and then it is open. One draw from home that
/// makes the count exact — the winning tile finishes the one
/// cell that is not complete — and further out it is a floor.
pub fn concealed_triplets(cells: &[Cell]) -> u8 {
    cells
        .iter()
        .filter(|c| c.dist == 0 && c.share != (0, 0))
        .map(|c| {
            let mut counts = c.counts;
            fewest_kotsu(&mut counts, c.share.0, c.share.1).unwrap_or(0)
        })
        .sum()
}

/// The fewest triplets any reading of `counts` as exactly `mg`
/// mentsu and `pg` pairs contains, or `None` if it has no such
/// reading.
fn fewest_kotsu(counts: &mut [u8; 34], mg: u8, pg: u8) -> Option<u8> {
    let Some(at) = counts.iter().position(|&c| c > 0) else {
        return (mg == 0 && pg == 0).then_some(0);
    };
    let mut best: Option<u8> = None;
    let mut keep = |found: Option<u8>| {
        if let Some(n) = found {
            best = Some(best.map_or(n, |b| b.min(n)));
        }
    };
    if mg > 0 && counts[at] >= 3 {
        counts[at] -= 3;
        keep(fewest_kotsu(counts, mg - 1, pg).map(|n| n + 1));
        counts[at] += 3;
    }
    if mg > 0 && at < 27 && at % 9 <= 6 && counts[at + 1] > 0 && counts[at + 2] > 0 {
        for c in &mut counts[at..at + 3] {
            *c -= 1;
        }
        keep(fewest_kotsu(counts, mg - 1, pg));
        for c in &mut counts[at..at + 3] {
            *c += 1;
        }
    }
    if pg > 0 && counts[at] >= 2 {
        counts[at] -= 2;
        keep(fewest_kotsu(counts, mg, pg - 1));
        counts[at] += 2;
    }
    best
}

/// Whether `counts`, a finished cell read as `share`, can be
/// read with `tile` — the winning tile — finishing a run from a
/// two-sided wait, which is what pinfu asks of the wait.
///
/// Any reading will do: the winner chooses the reading that
/// pays, so 23456m won on the 4m is a two-sided wait (23m+4m,
/// or 56m+4m) whatever else it could be read as. Only runs and
/// pairs are tried, since pinfu has nothing else.
pub fn two_sided_win(counts: &[u8; 34], share: (u8, u8), tile: u8) -> bool {
    fn walk(counts: &mut [u8; 34], mg: u8, pg: u8, tile: u8, found: bool) -> bool {
        let Some(at) = counts.iter().position(|&c| c > 0) else {
            return found && mg == 0 && pg == 0;
        };
        if pg > 0 && counts[at] >= 2 {
            counts[at] -= 2;
            let ok = walk(counts, mg, pg - 1, tile, found);
            counts[at] += 2;
            if ok {
                return true;
            }
        }
        if mg > 0 && at < 27 && at % 9 <= 6 && counts[at + 1] > 0 && counts[at + 2] > 0 {
            let num = at % 9;
            // Won on the low end, the wait was the upper two
            // tiles, which is a penchan when they are 89; won on
            // the high end, the lower two, a penchan when 12.
            let two_sided =
                (tile as usize == at && num < 6) || (tile as usize == at + 2 && num > 0);
            for c in &mut counts[at..at + 3] {
                *c -= 1;
            }
            let ok = walk(counts, mg - 1, pg, tile, found || two_sided);
            for c in &mut counts[at..at + 3] {
                *c += 1;
            }
            if ok {
                return true;
            }
        }
        false
    }
    let mut counts = *counts;
    walk(&mut counts, share.0, share.1, tile, false)
}

/// The yaku an outcome is credited with, from the yaku its
/// reading lands and the triplets it holds concealed
/// ([`concealed_triplets`]): two iipeiko are one ryanpeiko,
/// three concealed triplets add sanankou, and four are a
/// suuankou. A yakuman replaces every yaku that is not one, as
/// agari reports it: tsuuiisou is not also toitoi and yakuhai.
///
/// Four concealed triplets in a complete reading can only be won
/// on the pair, since every triplet was complete before the
/// winning tile: that is the tanki wait suuankou asks for on ron.
pub fn credit_outcome(set: &[Yaku], concealed: u8) -> Vec<Yaku> {
    let mut res: Vec<Yaku> = set.to_vec();
    if concealed >= 4 {
        res.push(Yaku::Suuankou);
    }
    if res.iter().any(|y| y.yakuman()) {
        res.retain(|y| y.yakuman());
        res.sort_unstable();
        return res;
    }
    if res.iter().filter(|y| matches!(y, Yaku::Iipeiko(_))).count() >= 2 {
        res.retain(|y| !matches!(y, Yaku::Iipeiko(_)));
        res.push(Yaku::Ryanpeiko);
    }
    if concealed >= 3 {
        res.push(Yaku::Sanankou);
    }
    res.sort_unstable();
    res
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
    /// The finished block, as copies of each tile.
    fn counts(self) -> [u8; 34] {
        let mut res = [0_u8; 34];
        for (tile, copies) in self.demand() {
            res[tile as usize] += copies;
        }
        res
    }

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
    groups: [GroupBlocks; 4],
    /// Blocks each group must supply, whatever else it
    /// supplies. Empty for a yaku that constrains every block
    /// rather than demanding particular ones; see
    /// [`Self::anchored`].
    forced: [Vec<BlockShape>; 4],
    /// Groups an anchored goal leaves alone, whose blocks are
    /// therefore the ordinary question [`shape_distance`]
    /// already answers — exactly, since no block spans two
    /// groups, and much faster than enumerating every block in
    /// the game. An anchor lives in one group, so this is true
    /// of the other three; see [`Self::holdout_exact`].
    ///
    /// Only [`Self::anchored`] ever sets one, and it must stay
    /// that way: the shortcut is right because an anchored goal
    /// permits every block, so a group its anchor does not
    /// touch is genuinely the ordinary question. A shape that
    /// both pins blocks and narrows the legal ones — what
    /// [`Self::intersect`] would build for ittsu beside chanta
    /// — has to enumerate every group.
    ///
    /// [`shape_distance`]: super::structure::shape_distance
    holdout: [bool; 4],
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
        // Yakuhai is anchored too and does not come here. Its
        // reduction is already exact: the triplet takes three
        // of the four copies and a single fourth can serve no
        // block, so striking the honor out of the sub-problem
        // loses nothing. The cross-block anchors have no such
        // luck — 1m goes on being useful after 123m is pinned,
        // and only the search knows what the anchor has spoken
        // for. See [`Self::holdout_exact`].
        if !matches!(yaku, Yaku::Yakuhai(_))
            && let Some(anchor) = yaku.anchor()
        {
            return Self::anchored(&anchor, live);
        }
        Some(Self::of_legal(&yaku.legal_blocks(ctx)?, live))
    }

    /// The goal of one triplet of a single tile, and nothing
    /// else.
    ///
    /// This is what a yakuhai block held out of a tree is
    /// waiting for, and it has to be asked as its own goal:
    /// scoring those draws as "some mentsu" lets any tile in
    /// the wall count toward them, which prices three specific
    /// honors as though they were three free draws.
    pub fn kotsu(tile: u8, live: &[u8; 34]) -> Self {
        let mut want = [0_u8; 34];
        want[tile as usize] = 3;
        Self::of_block(&want, live).expect("a triplet is a block")
    }

    /// The goal of one named block and nothing else, from the
    /// finished block's tile counts.
    pub fn of_block(want: &[u8; 34], live: &[u8; 34]) -> Option<Self> {
        let tiles = expand(want);
        let shape = match tiles.as_slice() {
            [a, b, c] if a == b && b == c => BlockShape::Kotsu(*a),
            [a, b, c] if *b == a + 1 && *c == a + 2 && *a < 27 && a / 9 == c / 9 => {
                BlockShape::Shuntsu(*a)
            }
            [a, b] if a == b => BlockShape::Pair(*a),
            _ => return None,
        };
        let mut groups: [GroupBlocks; 4] = Default::default();
        let group = group_of(block_tile(shape)) as usize;
        if matches!(shape, BlockShape::Pair(_)) {
            groups[group].1.push(shape);
        } else {
            groups[group].0.push(shape);
        }
        Some(Self {
            groups,
            forced: Default::default(),
            holdout: [false; 4],
            live: *live,
            cache: HashMap::new(),
        })
    }

    /// The shape a *set* of yaku jointly constrains blocks to,
    /// or `None` when none of them constrains blocks at all.
    ///
    /// Yaku are not independent, and asked one at a time they
    /// will happily contradict each other: a cell that has not
    /// decided what it is looks free to toitoi and free to
    /// pinfu, and a hand ends up credited with all triplets and
    /// all runs at once. The intersection is the honest
    /// question — which blocks satisfy every one of them — and
    /// an empty answer is how a contradiction announces itself.
    pub fn intersect(
        yaku: &[Yaku],
        forced: &[[u8; 34]],
        ctx: Context,
        live: &[u8; 34],
    ) -> Option<Self> {
        let mut legal: Option<LegalBlocks> = None;
        for y in yaku {
            let Some(next) = y.legal_blocks(ctx) else {
                continue;
            };
            legal = Some(match legal {
                None => next,
                Some(have) => LegalBlocks {
                    mentsu: have
                        .mentsu
                        .into_iter()
                        .filter(|b| next.mentsu.contains(b))
                        .collect(),
                    pairs: have
                        .pairs
                        .into_iter()
                        .filter(|b| next.pairs.contains(b))
                        .collect(),
                },
            });
        }
        // Nothing in the set constrains blocks and nothing
        // demands one, so there is no shape to build: the
        // caller's tile masks say everything there is to say.
        let constrained = legal.is_some();
        if !constrained && forced.is_empty() {
            return None;
        }
        let legal = legal.unwrap_or_else(|| {
            let every = Self::every_block();
            LegalBlocks {
                mentsu: every.iter().flat_map(|g| g.0.clone()).collect(),
                pairs: every.iter().flat_map(|g| g.1.clone()).collect(),
            }
        });
        // A block whose tiles one of them forbids is out too,
        // however happy the others are with its shape.
        let allowed = |block: &BlockShape| {
            let counts = block.counts();
            (0..34_u8).all(|t| counts[t as usize] == 0 || yaku.iter().all(|y| y.allows(t)))
        };
        let legal = LegalBlocks {
            mentsu: legal.mentsu.into_iter().filter(allowed).collect(),
            pairs: legal.pairs.into_iter().filter(allowed).collect(),
        };
        let mut shape = Self::of_legal(&legal, live);
        // A demanded block the rest of the set will not accept
        // is how a contradiction announces itself: ittsu wants
        // 456m and chanta will not have it.
        for want in forced {
            let block = *legal.mentsu.iter().find(|b| b.counts() == *want)?;
            shape.forced[group_of(block_tile(block)) as usize].push(block);
        }
        // Only an unconstrained set may take the shortcut; a
        // narrowed one has to enumerate every group.
        shape.holdout = std::array::from_fn(|g| !constrained && shape.forced[g].is_empty());
        shape.cache.clear();
        Some(shape)
    }

    fn of_legal(legal: &LegalBlocks, live: &[u8; 34]) -> Self {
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
        Self {
            groups,
            forced: Default::default(),
            holdout: [false; 4],
            live: *live,
            cache: HashMap::new(),
        }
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
        let forced = &self.forced[group as usize];
        // A free group's own tiles, so the ordinary analysis
        // can be asked about them alone.
        let mut own = [0_u8; 34];
        own[lo as usize..hi as usize].copy_from_slice(&counts[lo as usize..hi as usize]);
        let mut table = [[NO_COST; 2]; 5];
        for (k, row) in table.iter_mut().enumerate() {
            for (p, cell) in row.iter_mut().enumerate() {
                *cell = if self.holdout[group as usize] {
                    group_holdout_cost(&own, &self.live, forced, k as u8, p as u8)
                } else {
                    group_min_cost(counts, &self.live, mentsu, pairs, forced, k as u8, p as u8)
                }
                .unwrap_or(NO_COST);
            }
        }
        self.cache.insert((group, key), table);
        table
    }

    /// The goal of a hand that must contain `anchor` — a
    /// specific multiset of mentsu — and is otherwise
    /// unconstrained.
    ///
    /// This is the shape of the cross-block yaku. Ittsu wants
    /// 123, 456 and 789 of one suit; sanshoku the same run in
    /// all three; iipeiko one run twice. None of them is a
    /// predicate on blocks — every block in the game is legal
    /// beside them — so none can be written as a
    /// [`LegalBlocks`] list. What they are is a *demand*, and a
    /// demand is a block already chosen: the anchor takes its
    /// share of the goal and its share of the tiles, and the
    /// rest of the hand answers the ordinary question with what
    /// is left.
    ///
    /// The factoring survives because an anchor block lives in
    /// one group, so pinning it constrains that group and
    /// leaves the others free. What crosses suits is only the
    /// *choice* of anchor, and there is a small fixed list of
    /// those to try.
    pub fn anchored(anchor: &[[u8; 34]], live: &[u8; 34]) -> Option<Self> {
        let mut forced: [Vec<BlockShape>; 4] = Default::default();
        for want in anchor {
            let block = match expand(want).as_slice() {
                [a, b, c] if a == b && b == c => BlockShape::Kotsu(*a),
                [a, b, c] if *b == a + 1 && *c == a + 2 && *a < 27 && a / 9 == c / 9 => {
                    BlockShape::Shuntsu(*a)
                }
                _ => return None,
            };
            forced[group_of(block_tile(block)) as usize].push(block);
        }
        let holdout = std::array::from_fn(|g| Self::holdout_exact(&forced[g]));
        Some(Self {
            groups: Self::every_block(),
            forced,
            holdout,
            live: *live,
            cache: HashMap::new(),
        })
    }

    /// Whether an anchor can be priced by holding it out —
    /// letting it take the tiles it wants and asking the
    /// ordinary analysis about what is left — rather than
    /// enumerating the free blocks around it.
    ///
    /// The hold-out gives the remainder the tiles the anchor
    /// did not take, but it cannot tell it what the anchor
    /// spoke *for*, and the ordinary analysis assumes four
    /// copies of everything. So the remainder happily plans
    /// blocks the anchor has already priced out of existence,
    /// and the answer comes back short.
    ///
    /// It is tempting to think a one-copy anchor is safe, since
    /// it leaves three and no block wants more than three.
    /// Two blocks do: 345m anchored beside a remainder reading
    /// 555m and 456m asks for five copies of 5m. So the
    /// reduction is exact for an empty anchor and no other —
    /// which is still most of the work, because an anchor lives
    /// in one group and leaves the other three alone.
    ///
    /// The tests hold both counterexamples, and sweep the empty
    /// case against the search to show the split is where it is
    /// claimed to be.
    const fn holdout_exact(forced: &[BlockShape]) -> bool {
        forced.is_empty()
    }

    /// Every block the game has, by group. An anchored goal
    /// forbids none of them; the list is what lets the exact
    /// search enumerate the free remainder when it is asked to
    /// check the fast one.
    fn every_block() -> [GroupBlocks; 4] {
        std::array::from_fn(|group| {
            let (lo, hi) = group_range(group as u8);
            let mut mentsu = Vec::new();
            let mut pairs = Vec::new();
            for tile in lo..hi {
                mentsu.push(BlockShape::Kotsu(tile));
                pairs.push(BlockShape::Pair(tile));
                if group < 3 && tile + 2 < hi {
                    mentsu.push(BlockShape::Shuntsu(tile));
                }
            }
            (mentsu, pairs)
        })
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

/// The group a tile belongs to: its suit, or the honors.
const fn group_of(tile: u8) -> u8 {
    if tile < 27 { tile / 9 } else { 3 }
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

/// One block of a finished hand under a block-constrained
/// yaku: what the block will be, what the hand already holds
/// toward it, and therefore what it still owes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlannedBlock {
    /// Copies of each tile the finished block uses.
    pub want: [u8; 34],
    /// Copies of those the hand already holds.
    pub held: [u8; 34],
    /// The share this block fills: one mentsu, or the pair.
    pub share: (u8, u8),
}

impl PlannedBlock {
    /// Draws this block still owes.
    pub fn need(&self) -> u8 {
        self.want
            .iter()
            .zip(self.held.iter())
            .map(|(w, h)| w - h)
            .sum()
    }

    /// The tiles it holds, and the tiles it wants, expanded.
    pub fn held_tiles(&self) -> Vec<u8> {
        expand(&self.held)
    }

    pub fn want_tiles(&self) -> Vec<u8> {
        expand(&self.want)
    }
}

/// The odds every one of `blocks` arrives in the draws `scorer`
/// has left, together.
///
/// Each is asked as its own goal, for the same reason a yakuhai
/// triplet is: this block wants these tiles, and scoring it as
/// "some block" would let the whole wall count toward it.
pub fn blocks_odds(blocks: &[PlannedBlock], scorer: &mut PlanScorer) -> f64 {
    let mut shapes = Vec::with_capacity(blocks.len());
    for block in blocks.iter().filter(|b| b.need() > 0) {
        let Some(shape) = ConstrainedShape::of_block(&block.want, scorer.live()) else {
            return 0.;
        };
        shapes.push((block, shape));
    }
    let mut cells: Vec<ShapedCell<'_>> = shapes
        .iter_mut()
        .map(|(block, shape)| ShapedCell {
            id: ShapeId::Block(block.want),
            shape,
            counts: block.held,
            share: block.share,
        })
        .collect();
    scorer.joint(&mut cells)
}

/// One complete way to read a hand under a block-constrained
/// yaku: five blocks and whatever is left over.
///
/// This is what such a yaku has instead of a decomposition. The
/// ordinary one cannot be used — it would plan blocks the yaku
/// forbids — but it is also not needed, because the constraint
/// is what makes the answer small: the legal blocks are a fixed
/// list, so the arrangements can simply be enumerated, and each
/// one is already a plan. There is nothing left to interpret
/// below it, which is why these readings have no subtrees.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Arrangement {
    pub blocks: Vec<PlannedBlock>,
    /// Tiles no block uses.
    pub cut: [u8; 34],
    /// Draws the whole arrangement owes.
    pub cost: u8,
}

impl Arrangement {
    /// Tile types this arrangement still wants and could still
    /// draw, with the copies of each left in the wall.
    pub fn acceptance(&self, live: &[u8; 34]) -> (Vec<u8>, u8) {
        let mut tiles = Vec::new();
        let mut count = 0_u8;
        for (tile, &left) in live.iter().enumerate() {
            let owed: u8 = self
                .blocks
                .iter()
                .map(|b| b.want[tile] - b.held[tile])
                .sum();
            if owed > 0 && left > 0 {
                tiles.push(tile as u8);
                count += left;
            }
        }
        (tiles, count)
    }

    /// The odds every block of it arrives in the draws `scorer`
    /// has left, as an ordinary plan's cells are scored, and used
    /// the same way: to divide one goal's odds between the
    /// arrangements that serve it.
    pub fn odds(&self, scorer: &mut PlanScorer) -> f64 {
        blocks_odds(&self.blocks, scorer)
    }

    fn key(&self) -> Vec<(Vec<u8>, (u8, u8))> {
        self.blocks
            .iter()
            .map(|b| (b.want_tiles(), b.share))
            .collect()
    }

    /// What this arrangement holds and what for, plus what it
    /// throws away — everything about it except which of the
    /// legal completions each unfinished block is named for.
    ///
    /// Arrangements sharing it are one reading of the hand: a
    /// lone 7s under pinfu is a 7s growing into a run, and 567s,
    /// 678s and 789s are the same advice at three names. Which
    /// arrives is the draws' business, not the reader's, so the
    /// three belong together — and the cap on how many
    /// arrangements a hand may offer counts readings by this
    /// key rather than names, or it would spend its whole budget
    /// on one cell's spelling.
    pub fn reading_key(&self) -> ReadingKey {
        let mut cells: Vec<(Vec<u8>, (u8, u8))> = self
            .blocks
            .iter()
            .map(|b| (b.held_tiles(), b.share))
            .collect();
        cells.sort();
        (cells, self.cut)
    }
}

fn expand(counts: &[u8; 34]) -> Vec<u8> {
    (0..34_u8)
        .flat_map(|t| std::iter::repeat_n(t, counts[t as usize] as usize))
        .collect()
}

/// One group's cheapest answer: the cost, and the block
/// multisets that achieve it.
/// A group's cheapest cost, the block sets that reach it, and
/// whether more reached it than [`GROUP_ALTERNATIVES`] kept.
type GroupWays = (u8, Vec<Vec<BlockShape>>, bool);

/// What every arrangement of one reading agrees on; see
/// [`Arrangement::reading_key`].
pub type ReadingKey = (Vec<(Vec<u8>, (u8, u8))>, [u8; 34]);

/// How many arrangements one group may offer, and how many the
/// whole hand may. Ties are common — a hand two draws from
/// chanta is usually two draws from several chantas — and past
/// a handful they stop being alternatives a reader is choosing
/// between.
const GROUP_ALTERNATIVES: usize = 6;
const HAND_ARRANGEMENTS: usize = 8;

/// How many block assignments the search may build before it
/// knows which of them are the same reading.
///
/// The reading cap cannot be applied until the blocks have been
/// dealt their tiles, so the raw search needs headroom for the
/// several namings of each reading it will keep. Bounded only
/// to keep the work finite: every candidate past this point is
/// a spelling of a reading already found.
const RAW_ARRANGEMENTS: usize = HAND_ARRANGEMENTS * 32;

/// Every cheapest arrangement a search found, widest reading
/// first; see [`ConstrainedShape::found_arrangements`].
#[derive(Debug, Clone, Default)]
pub struct Found {
    pub arrangements: Vec<Arrangement>,
    /// How many of `arrangements`, from the front, belong to the
    /// [`HAND_ARRANGEMENTS`] widest readings: the ones worth
    /// showing. The rest are found and counted, not shown.
    pub shown: usize,
    /// Whether the search itself stopped short — a group with
    /// more tied block sets than [`GROUP_ALTERNATIVES`], or more
    /// combinations than [`RAW_ARRANGEMENTS`] — so that there are
    /// cheapest arrangements it never found.
    pub incomplete: bool,
}

impl ConstrainedShape {
    /// Every cheapest way to reach `mg` mentsu and `pg` pairs
    /// from legal blocks, up to [`HAND_ARRANGEMENTS`] readings of
    /// them; see [`Self::found_arrangements`].
    pub fn arrangements(&mut self, counts: &[u8; 34], mg: u8, pg: u8) -> Vec<Arrangement> {
        let mut found = self.found_arrangements(counts, mg, pg);
        found.arrangements.truncate(found.shown);
        found.arrangements
    }

    /// Every cheapest way to reach `mg` mentsu and `pg` pairs
    /// from legal blocks that the search finds, widest reading
    /// first, with how many of them are worth showing.
    ///
    /// The same search [`Self::constrained_distance`] runs,
    /// keeping the blocks instead of only their cost. What is cut
    /// for display is still returned: a reading's share of its
    /// goal is divided among everything found, so what it is
    /// worth cannot depend on how many of its siblings fit under
    /// a cap.
    pub fn found_arrangements(&mut self, counts: &[u8; 34], mg: u8, pg: u8) -> Found {
        // group_best[g][k][p]: cheapest ways for group g to
        // supply k mentsu and p pairs.
        let mut best: [[[Option<GroupWays>; 2]; 5]; 4] = Default::default();
        for (group, slot) in best.iter_mut().enumerate() {
            let (mentsu, pairs) = &self.groups[group];
            for (k, row) in slot.iter_mut().enumerate() {
                for (p, cell) in row.iter_mut().enumerate() {
                    *cell = group_best(
                        counts,
                        &self.live,
                        mentsu,
                        pairs,
                        &self.forced[group],
                        k as u8,
                        p as u8,
                    );
                }
            }
        }

        let Some(target) = self.constrained_distance(counts, mg, pg) else {
            return Found::default();
        };
        let mut chosen: Vec<Vec<BlockShape>> = Vec::new();
        let mut incomplete = false;
        for m0 in 0..=mg {
            for m1 in 0..=(mg - m0) {
                for m2 in 0..=(mg - m0 - m1) {
                    let mentsu = [m0, m1, m2, mg - m0 - m1 - m2];
                    for pair_group in 0..4 {
                        if pg == 0 && pair_group > 0 {
                            continue;
                        }
                        let picks: Option<Vec<&GroupWays>> = (0..4)
                            .map(|g| {
                                let p = usize::from(pg > 0 && g == pair_group);
                                best[g][mentsu[g] as usize][p].as_ref()
                            })
                            .collect();
                        let Some(picks) = picks else { continue };
                        if picks.iter().map(|(c, ..)| u16::from(*c)).sum::<u16>()
                            != u16::from(target)
                        {
                            continue;
                        }
                        incomplete |= picks.iter().any(|(.., cut)| *cut);
                        incomplete |= combine(&picks, &mut chosen);
                    }
                }
            }
        }

        let mut res: Vec<Arrangement> = chosen
            .iter()
            .map(|blocks| assign(counts, blocks, pg))
            .collect();
        res.sort_by_key(Arrangement::key);
        res.dedup_by_key(|a| a.key());
        let (arrangements, shown) = self.widest_readings(res);
        Found {
            arrangements,
            shown,
            incomplete,
        }
    }

    /// The arrangements, widest reading first, and how many of
    /// them are worth offering: [`HAND_ARRANGEMENTS`] *readings*
    /// rather than names for them.
    ///
    /// A reading is kept whole or not at all, so a caller
    /// gathering the namings of one cell back together is never
    /// handed some of them — a hand could otherwise spend its
    /// whole budget on which run a single lone tile grows into
    /// and report a wait narrower than the one it has.
    ///
    /// Which readings survive is not arbitrary either: the
    /// widest go first. Every arrangement here costs the same
    /// number of draws, so what separates them is how many
    /// tiles bring each one home, and the cap should fall on
    /// the readings a player is least likely to be waiting on.
    fn widest_readings(&self, res: Vec<Arrangement>) -> (Vec<Arrangement>, usize) {
        let mut readings: Vec<(ReadingKey, u8, Vec<Arrangement>)> = Vec::new();
        for arrangement in res {
            let key = arrangement.reading_key();
            match readings.iter_mut().find(|(had, ..)| *had == key) {
                Some((_, _, group)) => group.push(arrangement),
                None => readings.push((key, 0, vec![arrangement])),
            }
        }
        for (_, width, group) in &mut readings {
            let mut tiles: Vec<u8> = group
                .iter()
                .flat_map(|a| a.acceptance(&self.live).0)
                .collect();
            tiles.sort_unstable();
            tiles.dedup();
            // At most 34 types of four copies, so the count
            // cannot overflow.
            *width = tiles.iter().map(|&t| self.live[t as usize]).sum::<u8>();
        }
        readings.sort_by(|a, b| b.1.cmp(&a.1));
        let shown = readings
            .iter()
            .take(HAND_ARRANGEMENTS)
            .map(|(.., group)| group.len())
            .sum();
        let all = readings
            .into_iter()
            .flat_map(|(_, _, group)| group)
            .collect();
        (all, shown)
    }
}

/// Every combination of one block set per group, capped;
/// whether the cap cut any.
fn combine(picks: &[&GroupWays], out: &mut Vec<Vec<BlockShape>>) -> bool {
    let mut cut = false;
    let mut acc: Vec<Vec<BlockShape>> = vec![Vec::new()];
    for (_, options, _) in picks {
        let mut next = Vec::new();
        for base in &acc {
            for option in options {
                let mut blocks = base.clone();
                blocks.extend(option.iter().copied());
                next.push(blocks);
            }
        }
        cut |= next.len() > RAW_ARRANGEMENTS;
        next.truncate(RAW_ARRANGEMENTS);
        acc = next;
    }
    for blocks in acc {
        if out.len() < RAW_ARRANGEMENTS {
            out.push(blocks);
        } else {
            cut = true;
        }
    }
    cut
}

/// Hand the tiles out to the blocks that want them.
///
/// The cost model counts a tile once however many blocks ask
/// for it, so an arrangement's blocks have to be told which
/// copies are theirs before any of them can say what it still
/// owes. First come, first served is enough: the total is fixed
/// by the demand either way, and a copy is a copy.
fn assign(counts: &[u8; 34], blocks: &[BlockShape], pg: u8) -> Arrangement {
    let mut left = *counts;
    let mut planned: Vec<PlannedBlock> = Vec::new();
    let mut pair_seen = false;
    for &block in blocks {
        let want = block.counts();
        let is_pair = matches!(block, BlockShape::Pair(_));
        let share = if is_pair && pg > 0 && !pair_seen {
            pair_seen = true;
            (0, 1)
        } else {
            (1, 0)
        };
        let mut held = [0_u8; 34];
        for tile in 0..34_usize {
            let take = want[tile].min(left[tile]);
            held[tile] = take;
            left[tile] -= take;
        }
        planned.push(PlannedBlock { want, held, share });
    }
    // The same five blocks reached by two different splits of
    // the goal across the suits are one arrangement, not two,
    // so they are put in tile order before anyone compares them.
    planned.sort_by_key(|b| (b.want_tiles(), b.share));
    let cost = planned.iter().map(|b| u16::from(b.need())).sum::<u16>();
    Arrangement {
        blocks: planned,
        cut: left,
        cost: cost.min(u16::from(u8::MAX)) as u8,
    }
}

/// Cheapest arrangements of one group, as their shared cost and
/// the block multisets that achieve it.
fn group_best(
    counts: &[u8; 34],
    live: &[u8; 34],
    mentsu: &[BlockShape],
    pairs: &[BlockShape],
    forced: &[BlockShape],
    k: u8,
    p: u8,
) -> Option<GroupWays> {
    /// The multiset being built and the best found so far.
    struct Search {
        chosen: Vec<BlockShape>,
        best: Option<GroupWays>,
    }

    fn walk(
        counts: &[u8; 34],
        live: &[u8; 34],
        blocks: &[BlockShape],
        from: usize,
        left: u8,
        demand: &mut [u8; 34],
        acc: &mut Search,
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
            match &mut acc.best {
                Some((b, ways, cut)) if *b == cost => {
                    if ways.len() < GROUP_ALTERNATIVES {
                        ways.push(acc.chosen.clone());
                    } else {
                        *cut = true;
                    }
                }
                Some((b, ..)) if *b < cost => {}
                _ => acc.best = Some((cost, vec![acc.chosen.clone()], false)),
            }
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
                acc.chosen.push(block);
                walk(counts, live, blocks, i, left - 1, demand, acc);
                acc.chosen.pop();
            }
            for &(tile, copies) in wanted.iter().take(applied) {
                demand[tile as usize] -= copies;
            }
        }
    }

    let mut demand = [0_u8; 34];
    let k = k.checked_sub(forced.len() as u8)?;
    for block in forced {
        for (tile, copies) in block.demand() {
            if demand[tile as usize] + copies > 4 {
                return None;
            }
            demand[tile as usize] += copies;
        }
    }
    let mut acc = Search {
        chosen: forced.to_vec(),
        best: None,
    };
    if p == 0 {
        walk(counts, live, mentsu, 0, k, &mut demand, &mut acc);
        return acc.best;
    }
    for &pair in pairs {
        let wanted = pair.demand();
        let mut applied = 0;
        for &(tile, copies) in &wanted {
            if demand[tile as usize] + copies > 4 {
                break;
            }
            demand[tile as usize] += copies;
            applied += 1;
        }
        if applied == wanted.len() {
            acc.chosen.push(pair);
            walk(counts, live, mentsu, 0, k, &mut demand, &mut acc);
            acc.chosen.pop();
        }
        for &(tile, copies) in wanted.iter().take(applied) {
            demand[tile as usize] -= copies;
        }
    }
    acc.best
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
    forced: &[BlockShape],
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

    // The forced blocks are simply blocks already chosen: they
    // seed the demand and use up that many of the `k` mentsu,
    // and the free ones are enumerated around them. Seeding
    // rather than filtering is what makes this exact — a free
    // block that wants a copy the forced blocks already spoke
    // for is refused by the same fifth-copy check as any other
    // collision.
    let mut demand = [0_u8; 34];
    let k = k.checked_sub(forced.len() as u8)?;
    for block in forced {
        for (tile, copies) in block.demand() {
            if demand[tile as usize] + copies > 4 {
                return None;
            }
            demand[tile as usize] += copies;
        }
    }
    let mut best = None;
    if p == 0 {
        walk(counts, live, mentsu, 0, k, &mut demand, &mut best);
        return best;
    }
    for &pair in pairs {
        let wanted = pair.demand();
        let mut applied = 0;
        for &(tile, copies) in &wanted {
            if demand[tile as usize] + copies > 4 {
                break;
            }
            demand[tile as usize] += copies;
            applied += 1;
        }
        if applied == wanted.len() {
            walk(counts, live, mentsu, 0, k, &mut demand, &mut best);
        }
        for &(tile, copies) in wanted.iter().take(applied) {
            demand[tile as usize] -= copies;
        }
    }
    best
}

/// The same question [`group_min_cost`] answers with `forced`
/// blocks, answered instead by holding those blocks out: they
/// take what the group already holds, buy the rest, and the
/// tiles left over face the ordinary question of supplying the
/// mentsu and pairs that remain.
///
/// This is the fast form, and the one a cross-block yaku wants
/// — it needs no list of legal blocks at all, so the free
/// remainder costs one shanten call instead of an enumeration
/// over every block in the game. Letting the forced blocks take
/// held copies before drawing any is safe: drawing a copy the
/// group already holds costs a draw to save the remainder at
/// most one, so it can tie and never win.
///
/// Whether it is *exact* is the open question, and
/// [`group_min_cost`] is the oracle it is checked against.
fn group_holdout_cost(
    counts: &[u8; 34],
    live: &[u8; 34],
    forced: &[BlockShape],
    k: u8,
    p: u8,
) -> Option<u8> {
    let k = k.checked_sub(forced.len() as u8)?;
    let mut want = [0_u8; 34];
    for block in forced {
        for (tile, copies) in block.demand() {
            want[tile as usize] += copies;
        }
    }
    let mut rest = *counts;
    let mut owed = 0_u16;
    for (tile, &wanted) in want.iter().enumerate() {
        if wanted == 0 {
            continue;
        }
        if wanted > counts[tile] + live[tile] || wanted > 4 {
            return None;
        }
        let held = counts[tile].min(wanted);
        rest[tile] -= held;
        owed += u16::from(wanted - held);
    }
    let free = super::structure::shape_distance(&rest, k, p);
    Some((owed + u16::from(free)).min(u16::from(NO_COST - 1)) as u8)
}

/// Value of a hand worth `han`, in points, as a ron: the dealer's
/// when `ctx` is the dealer's ([`Context::dealer`]).
///
/// Fu is pinned at 30, the overwhelmingly common value, and
/// matters only below 5 han where it moves the result by well
/// under a han. Tsumo, ippatsu and ura are not counted: they
/// depend on how the hand is played rather than on its shape, so
/// including them would price a plan for decisions it does not
/// describe. Every number here is therefore a floor.
pub fn points(ctx: Context, han: u8) -> i32 {
    points_at(ctx, 30, han)
}

/// As [`points`], at `fu`: chiitoitsu is always 25.
pub fn points_at(ctx: Context, fu: u8, han: u8) -> i32 {
    if han == 0 {
        return 0;
    }
    Point::calc(ctx.dealer(), fu, han.min(13)).ron
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hand::hand;

    /// The cap on how many arrangements a hand may offer counts
    /// readings, not names for them, so a reading arrives with
    /// every completion its cells allow.
    ///
    /// `2345678p 11z 227s 3m` under pinfu holds a lone 7s that
    /// can grow into 567s, 678s or 789s. Those are one cell, and
    /// a caller merging them back together has to be handed all
    /// of them or it reports a wait narrower than the hand has.
    #[test]
    fn a_reading_arrives_with_every_completion_of_its_cells() {
        let tiles = hand("2345678p11z227s3m").unwrap();
        let live = [4_u8; 34];
        let mut shape = ConstrainedShape::new(Yaku::Pinfu, CLOSED, &live).unwrap();
        let res = shape.arrangements(&tiles, 4, 1);
        let mut readings: HashMap<ReadingKey, usize> = HashMap::new();
        for arrangement in &res {
            *readings.entry(arrangement.reading_key()).or_default() += 1;
        }
        assert!(
            readings.len() <= HAND_ARRANGEMENTS,
            "the cap is on readings: {} of them",
            readings.len()
        );
        // The lone 7s reading is one of them, and it arrives
        // whole: three runs, so the merged wait is 5s, 6s, 8s
        // and 9s rather than any single pair of them.
        let lone = res
            .iter()
            .filter(|a| {
                a.blocks
                    .iter()
                    .any(|b| b.held_tiles() == vec![24] && b.share == (1, 0))
            })
            .max_by_key(|a| readings[&a.reading_key()])
            .expect("a reading that grows the 7s into a run");
        let mut wait: Vec<u8> = res
            .iter()
            .filter(|a| a.reading_key() == lone.reading_key())
            .flat_map(|a| a.acceptance(&live).0)
            .filter(|&t| (18..27).contains(&t))
            .collect();
        wait.sort_unstable();
        wait.dedup();
        assert_eq!(wait, vec![22, 23, 25, 26], "5s6s8s9s, not a subset");
    }

    /// A deterministic stream of hands, so a sweep that finds a
    /// counterexample finds the same one again.
    struct Lcg(u64);

    impl Lcg {
        fn next(&mut self) -> u64 {
            self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1);
            self.0 >> 33
        }

        /// One suit's worth of tiles: up to `tiles` copies
        /// spread over the nine numbers, four of each at most.
        fn suit(&mut self, tiles: u8) -> [u8; 34] {
            let mut counts = [0_u8; 34];
            for _ in 0..tiles {
                let at = (self.next() % 9) as usize;
                if counts[at] < 4 {
                    counts[at] += 1;
                }
            }
            counts
        }
    }

    /// The anchors the cross-block yaku would ask about, in one
    /// suit: ittsu's three runs, iipeiko's doubled run, and the
    /// single blocks sanshoku contributes to a suit.
    fn anchor_cases() -> Vec<Vec<BlockShape>> {
        let mut res = vec![vec![
            BlockShape::Shuntsu(0),
            BlockShape::Shuntsu(3),
            BlockShape::Shuntsu(6),
        ]];
        for start in 0..7_u8 {
            res.push(vec![BlockShape::Shuntsu(start)]);
            res.push(vec![BlockShape::Shuntsu(start), BlockShape::Shuntsu(start)]);
        }
        for num in 0..9_u8 {
            res.push(vec![BlockShape::Kotsu(num)]);
        }
        res
    }

    #[test]
    fn an_unanchored_group_costs_what_enumerating_it_costs() {
        // A group with nothing forced in it can be priced two
        // ways: enumerate every legal way to fill it, or just
        // ask the ordinary analysis about its tiles. The second
        // is what an anchored goal does with the three groups
        // its anchor does not touch, and it is the whole reason
        // such a goal is affordable — so it had better be the
        // same number.
        //
        // The wall is left non-binding on purpose. That the
        // ordinary analysis prices a shape without consulting
        // it is a blindness the plain goal already has; what is
        // being checked here is the reduction.
        let (mentsu, pairs) = &ConstrainedShape::every_block()[0];
        let mut rng = Lcg(0x5eed);
        let mut checked = 0_u32;
        for _ in 0..200 {
            for tiles in [4_u8, 7, 9, 11, 13] {
                let counts = rng.suit(tiles);
                let live: [u8; 34] = std::array::from_fn(|t| 4 - counts[t]);
                for k in 0..=4_u8 {
                    for p in 0..=1_u8 {
                        assert_eq!(
                            group_min_cost(&counts, &live, mentsu, pairs, &[], k, p),
                            group_holdout_cost(&counts, &live, &[], k, p),
                            "({k}, {p}) of {:?}",
                            &counts[..9],
                        );
                        checked += 1;
                    }
                }
            }
        }
        assert!(checked > 5_000, "the sweep is meant to be a sweep");
    }

    #[test]
    fn holding_an_anchor_out_is_optimistic_but_never_pessimistic() {
        // Holding the anchor out drops a constraint — that the
        // blocks around it must share a wall with it — so it
        // can only ever come back low. That makes it a usable
        // lower bound and an unusable price, and the sweep says
        // how often the two part company at all.
        let (mentsu, pairs) = &ConstrainedShape::every_block()[0];
        let mut rng = Lcg(0xd1ce);
        let (mut checked, mut differed) = (0_u32, 0_u32);
        for _ in 0..50 {
            for tiles in [4_u8, 7, 9, 11, 13] {
                let counts = rng.suit(tiles);
                let live: [u8; 34] = std::array::from_fn(|t| 4 - counts[t]);
                for anchor in &anchor_cases() {
                    for k in 0..=4_u8 {
                        for p in 0..=1_u8 {
                            let exact = group_min_cost(&counts, &live, mentsu, pairs, anchor, k, p);
                            let fast = group_holdout_cost(&counts, &live, anchor, k, p);
                            match (exact, fast) {
                                (Some(slow), Some(quick)) => {
                                    assert!(
                                        quick <= slow,
                                        "anchor {anchor:?} for ({k}, {p}) of {:?}",
                                        &counts[..9],
                                    );
                                    differed += u32::from(quick < slow);
                                }
                                // Both refuse a goal with fewer
                                // mentsu than the anchor has
                                // blocks, and nothing else here
                                // is out of reach.
                                (a, b) => assert_eq!(a, b, "anchor {anchor:?} for ({k}, {p})"),
                            }
                            checked += 1;
                        }
                    }
                }
            }
        }
        assert!(checked > 50_000, "the sweep is meant to be a sweep");
        assert!(differed > 0, "the gap is real, not hypothetical");
    }

    #[test]
    fn a_doubled_anchor_outruns_the_wall() {
        // 1111m 33m 55m 67m, asked for four mentsu with 123m
        // twice among them. Holding the anchor out leaves two
        // 1m, two 5m and 67m, from which the ordinary analysis
        // reads 567m and 111m — one draw — for three in all.
        //
        // But 111m is not there to be had: four 1m exist, the
        // anchor has claimed two, and the remainder cannot have
        // three of the two that are left. The enumeration knows,
        // because the anchor sits in the same demand array the
        // free blocks are checked against, and says four.
        let counts = counts_of(&[(0, 4), (2, 2), (4, 2), (5, 1), (6, 1)]);
        let live: [u8; 34] = std::array::from_fn(|t| 4 - counts[t]);
        let anchor = [BlockShape::Shuntsu(0), BlockShape::Shuntsu(0)];
        let (mentsu, pairs) = &ConstrainedShape::every_block()[0];
        assert_eq!(
            group_min_cost(&counts, &live, mentsu, pairs, &anchor, 4, 0),
            Some(4),
        );
        assert_eq!(group_holdout_cost(&counts, &live, &anchor, 4, 0), Some(3));
    }

    #[test]
    fn even_a_single_copy_anchor_outruns_the_wall() {
        // The tempting theorem is that an anchor wanting one
        // copy of a tile leaves three, and no block wants more
        // than three, so holding it out is safe.
        //
        // Two blocks want more. 3m 44m 5555m 6m 89m, asked for
        // four mentsu with 345m among them: hold the anchor out
        // and the remainder reads 456m, 555m and 789m for two
        // draws — while between them they and the anchor ask
        // for five copies of 5m. The enumeration says three.
        //
        // So the reduction is exact for an empty anchor and no
        // other, and [`ConstrainedShape::holdout_exact`] says
        // exactly that.
        let counts = counts_of(&[(2, 1), (3, 2), (4, 4), (5, 1), (7, 1), (8, 1)]);
        let live: [u8; 34] = std::array::from_fn(|t| 4 - counts[t]);
        let anchor = [BlockShape::Shuntsu(2)];
        let (mentsu, pairs) = &ConstrainedShape::every_block()[0];
        assert_eq!(
            group_min_cost(&counts, &live, mentsu, pairs, &anchor, 4, 0),
            Some(3),
        );
        assert_eq!(group_holdout_cost(&counts, &live, &anchor, 4, 0), Some(2));
        assert!(!ConstrainedShape::holdout_exact(&anchor));
        assert!(ConstrainedShape::holdout_exact(&[]));
    }

    /// A hand from (tile, copies) pairs.
    fn counts_of(held: &[(usize, u8)]) -> [u8; 34] {
        let mut res = [0_u8; 34];
        for &(tile, copies) in held {
            res[tile] = copies;
        }
        res
    }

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
        for yaku in Yaku::all().chain([Yaku::Kokushi, Yaku::Chiitoitsu]) {
            assert_eq!(Yaku::parse(&yaku.name()), Some(vec![yaku]));
        }
        // The forms are goals of their own, never a standard
        // reading's credit.
        assert!(Yaku::all().all(|y| y.form().is_none()));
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
        assert!(points(CLOSED, 6) > points(CLOSED, 3));
        assert!(points(CLOSED, 3) > points(CLOSED, 1));
        assert_eq!(points(CLOSED, 0), 0);
        // Seven pairs is 25 fu.
        assert_eq!(
            (points_at(CLOSED, 25, 3), points_at(CLOSED, 25, 4)),
            (3200, 6400)
        );
        assert_eq!(Yaku::Chiitoitsu.han(CLOSED) + Yaku::Chiitoitsu.han(open), 2);
        assert_eq!(Yaku::Kokushi.han(open), 0);
        // The dealer is paid the dealer's ron, at every han.
        let dealer = Context {
            seat: Some(27),
            ..CLOSED
        };
        assert!(dealer.dealer() && !CLOSED.dealer());
        for han in 1..=13 {
            assert_eq!(points(dealer, han), Point::calc(true, 30, han).ron);
            assert_eq!(points(CLOSED, han), Point::calc(false, 30, han).ron);
        }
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
        let live: [u8; 34] = std::array::from_fn(|t| 4 - tiles[t]);
        let red = Yaku::Yakuhai(33)
            .reduce(CLOSED, &tiles, &live, 4, 1)
            .unwrap();
        assert_eq!(red.prepaid, 1);
        assert_eq!(red.committed.len(), 1);
        assert_eq!(red.committed[0].want[33], 3);
        assert_eq!(red.committed[0].held[33], 2);
        assert_eq!(red.committed[0].need(), 1);
        assert_eq!((red.mg, red.pg), (3, 1));
        assert_eq!(red.tiles[33], 0, "the chun is held back");
        assert_eq!(
            red.live[33], 0,
            "and the fourth copy, which no block can use alone, with it",
        );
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
        assert!(red.committed.is_empty());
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

    /// A reading of a hand, as (tiles, mentsu share, pair
    /// share) per cell. Distances come from the cells
    /// themselves, so a test only has to name the split.
    fn reading(cells: &[(&str, u8, u8)]) -> Vec<Cell> {
        cells
            .iter()
            .map(|&(tiles, mg, pg)| {
                let counts = hand(tiles).unwrap();
                Cell {
                    counts,
                    share: (mg, pg),
                    dist: super::super::structure::shape_distance(&counts, mg, pg),
                    block: None,
                }
            })
            .collect()
    }

    #[test]
    fn a_reading_is_priced_for_every_yaku_it_lands_at_once() {
        // 234m 567m 234p 456p 55s: all simples, all runs, a pair
        // that scores nothing. Tanyao and pinfu both, which is
        // the whole point — a goal-at-a-time table can only ever
        // report one of them.
        let cells = reading(&[
            ("234m", 1, 0),
            ("567m", 1, 0),
            ("234p", 1, 0),
            ("456p", 1, 0),
            ("55s", 0, 1),
        ]);
        let mut pricer = Pricer::new(CLOSED, &[4; 34]);
        let mut got = pricer.yaku_of(&cells);
        got.sort_unstable();
        assert_eq!(got, vec![Yaku::Tanyao, Yaku::Pinfu]);
    }

    #[test]
    fn a_kotsu_costs_the_reading_its_pinfu_but_not_its_tanyao() {
        let cells = reading(&[
            ("222m", 1, 0),
            ("567m", 1, 0),
            ("234p", 1, 0),
            ("456p", 1, 0),
            ("55s", 0, 1),
        ]);
        let mut pricer = Pricer::new(CLOSED, &[4; 34]);
        assert_eq!(pricer.yaku_of(&cells), vec![Yaku::Tanyao]);
    }

    #[test]
    fn a_cut_cell_constrains_nothing() {
        // The 1m is being discarded, so it does not cost the
        // reading its tanyao.
        let cells = reading(&[
            ("234m", 1, 0),
            ("567m", 1, 0),
            ("234p", 1, 0),
            ("456p", 1, 0),
            ("55s", 0, 1),
            ("1m", 0, 0),
        ]);
        let mut pricer = Pricer::new(CLOSED, &[4; 34]);
        assert!(pricer.yaku_of(&cells).contains(&Yaku::Tanyao));
    }

    #[test]
    fn yakuhai_is_priced_against_the_cell_that_can_carry_it() {
        // The chun pair is one draw from the triplet, and that
        // draw is the reading's own distance, so the yakuhai is
        // free. The souzu pair carries the hand's pair.
        let cells = reading(&[
            ("234m", 1, 0),
            ("567m", 1, 0),
            ("234p", 1, 0),
            ("CC", 1, 0),
            ("55s", 0, 1),
        ]);
        let mut pricer = Pricer::new(CLOSED, &[4; 34]);
        assert!(pricer.yaku_of(&cells).contains(&Yaku::Yakuhai(33)));
        // Read the other way — the chun as the pair — the hand
        // owes a whole triplet elsewhere, so it is not free.
        let paired = reading(&[
            ("234m", 1, 0),
            ("567m", 1, 0),
            ("234p", 1, 0),
            ("55s", 1, 0),
            ("CC", 0, 1),
        ]);
        assert!(!pricer.yaku_of(&paired).contains(&Yaku::Yakuhai(33)));
    }

    #[test]
    fn three_dragons_cannot_share_one_cell() {
        // The honor cell owes three draws and can pay for one
        // dragon triplet. Asked one at a time, every dragon
        // points at the same three draws and every one of them
        // looks free.
        let cells = reading(&[
            ("123p", 1, 0),
            ("456p", 1, 0),
            ("789p", 1, 0),
            ("11z", 1, 1),
        ]);
        let mut pricer = Pricer::new(CLOSED, &[4; 34]);
        let dragons = pricer
            .yaku_of(&cells)
            .into_iter()
            .filter(|y| matches!(y, Yaku::Yakuhai(_)))
            .count();
        assert_eq!(dragons, 1, "one spare mentsu, one yakuhai");
    }

    #[test]
    fn an_ittsu_is_credited_to_the_reading_that_holds_it() {
        // 123m 456m 789m 234p 55s. Nothing about any one block
        // says ittsu — it is a fact about three of them at
        // once, which is why the per-block predicates the rest
        // of the module is built from could never see it.
        let cells = reading(&[
            ("123m", 1, 0),
            ("456m", 1, 0),
            ("789m", 1, 0),
            ("234p", 1, 0),
            ("55s", 0, 1),
        ]);
        let mut pricer = Pricer::new(CLOSED, &[4; 34]);
        let got = pricer.yaku_of(&cells);
        assert!(got.contains(&Yaku::Ittsu(0)), "{got:?}");
        assert!(!got.contains(&Yaku::Ittsu(1)), "pinzu has one run: {got:?}");
    }

    #[test]
    fn an_ittsu_and_two_dragons_do_not_fit_in_four_mentsu() {
        // 123m 456m 789m CC FF. Ittsu takes three of the four
        // mentsu and each dragon wants the fourth, so the hand
        // is worth ittsu and one dragon — and asked one at a
        // time, both dragons point at the same spare mentsu and
        // both look free.
        let cells = reading(&[
            ("123m", 1, 0),
            ("456m", 1, 0),
            ("789m", 1, 0),
            ("66z", 1, 0),
            ("77z", 0, 1),
        ]);
        let mut pricer = Pricer::new(CLOSED, &[4; 34]);
        let got = pricer.yaku_of(&cells);
        assert!(got.contains(&Yaku::Ittsu(0)), "{got:?}");
        assert_eq!(
            got.iter().filter(|y| matches!(y, Yaku::Yakuhai(_))).count(),
            1,
            "one spare mentsu, one dragon: {got:?}",
        );
    }

    #[test]
    fn the_set_a_reading_keeps_is_the_richest_one_that_fits() {
        // yaku_of builds its set greedily: richest han first,
        // keep a yaku while the whole set still fits one
        // reading. Greedy is not obviously optimal — a rich
        // yaku taken early can shut out two cheaper ones worth
        // more together — so it is checked against the honest
        // answer, which is every subset of the individually
        // free yaku.
        let mut rng = Lcg(0xfa11);
        for _ in 0..40 {
            let mut counts = [0_u8; 34];
            for _ in 0..13 {
                let at = (rng.next() % 34) as usize;
                if counts[at] < 4 {
                    counts[at] += 1;
                }
            }
            let cells = cells_of(&counts);
            let dist: u32 = cells.iter().map(|c| u32::from(c.dist)).sum();
            let mut pricer = Pricer::new(CLOSED, &[4; 34]);
            let got = pricer.yaku_of(&cells);

            let free: Vec<Yaku> = pricer
                .candidates
                .clone()
                .into_iter()
                .filter(|&y| pricer.jointly_free(&[y], &cells, dist))
                .collect();
            assert!(free.len() < 16, "too many to enumerate: {free:?}");
            let mut best = 0_u32;
            for mask in 0..(1_u32 << free.len()) {
                let set: Vec<Yaku> = (0..free.len())
                    .filter(|i| mask >> i & 1 == 1)
                    .map(|i| free[i])
                    .collect();
                if pricer.jointly_free(&set, &cells, dist) {
                    best = best.max(worth(&set));
                }
            }
            assert_eq!(
                worth(&got),
                best,
                "greedy took {got:?} from {free:?} on {counts:?}",
            );
        }
    }

    /// The han a set is worth once the yaku another already
    /// implies are dropped, the way [`Pricer::yaku_of`] drops
    /// them.
    fn worth(set: &[Yaku]) -> u32 {
        set.iter()
            .filter(|&&y| !set.iter().any(|&other| other.supersedes(y)))
            .map(|y| u32::from(y.han(CLOSED)))
            .sum()
    }

    /// A hand cut into five cells serving four mentsu and a
    /// pair: three tiles each to the mentsu, two to the pair.
    fn cells_of(counts: &[u8; 34]) -> Vec<Cell> {
        let tiles = expand(counts);
        let mut cells = Vec::new();
        let mut at = 0;
        for (take, share) in [
            (3, (1, 0)),
            (3, (1, 0)),
            (3, (1, 0)),
            (2, (1, 0)),
            (2, (0, 1)),
        ] {
            let mut own = [0_u8; 34];
            for &tile in tiles.iter().skip(at).take(take) {
                own[tile as usize] += 1;
            }
            at += take;
            cells.push(Cell {
                counts: own,
                share,
                dist: super::super::structure::shape_distance(&own, share.0, share.1),
                block: None,
            });
        }
        cells
    }

    #[test]
    fn two_yaku_wanting_the_same_block_want_it_once() {
        // 123m 123m 123p 123s 55z is chanta, sanshoku and
        // iipeiko at once. Sanshoku wants one 123m and iipeiko
        // wants two, and between them they want two — a hand
        // holds both demands exactly when it holds the larger.
        // Piling the anchors up asks for five blocks from four
        // mentsu and drops a han that is really there.
        let cells = reading(&[
            ("123m", 1, 0),
            ("123m", 1, 0),
            ("123p", 1, 0),
            ("123s", 1, 0),
            ("55z", 0, 1),
        ]);
        let mut pricer = Pricer::new(CLOSED, &[4; 34]);
        let got = pricer.yaku_of(&cells);
        assert!(got.contains(&Yaku::Sanshoku(0)), "{got:?}");
        assert!(got.contains(&Yaku::Iipeiko(0)), "{got:?}");
        assert!(got.contains(&Yaku::Chanta), "{got:?}");
    }

    #[test]
    fn an_iipeiko_and_a_dragon_cannot_both_have_the_last_mentsu() {
        // The fourth cell has chosen nothing and owes three
        // draws, which buys a second 123m or a chun triplet at
        // the same price. Asked one at a time both are free.
        let cells = reading(&[
            ("123m", 1, 0),
            ("456p", 1, 0),
            ("789s", 1, 0),
            ("", 1, 0),
            ("55m", 0, 1),
        ]);
        let mut pricer = Pricer::new(CLOSED, &[4; 34]);
        let got = pricer.yaku_of(&cells);
        assert!(
            !(got.contains(&Yaku::Iipeiko(0)) && got.contains(&Yaku::Yakuhai(33))),
            "{got:?}",
        );
    }

    #[test]
    fn iipeiko_is_a_closed_hands_yaku_only() {
        let open = Context {
            closed: false,
            ..CLOSED
        };
        assert_eq!(Yaku::Iipeiko(0).han(CLOSED), 1);
        assert_eq!(Yaku::Iipeiko(0).han(open), 0);
        assert!(Yaku::Iipeiko(0).requires_closed());
    }

    #[test]
    fn an_iipeiko_is_named_by_the_run_it_doubles() {
        assert_eq!(Yaku::Iipeiko(9).name(), "iipeiko(123p)");
        assert_eq!(Yaku::parse("iipeiko(123p)"), Some(vec![Yaku::Iipeiko(9)]));
        assert_eq!(Yaku::parse("iipeiko(567s)"), Some(vec![Yaku::Iipeiko(22)]));
        assert_eq!(Yaku::parse("iipeiko").map(|y| y.len()), Some(21));
        // 8m starts no run.
        assert_eq!(Yaku::parse("iipeiko(890m)"), None);
    }

    #[test]
    fn a_sanshoku_is_not_three_readings_of_one_suit() {
        // 345m 345p 345s 678p 99s is the sanshoku; 345m 345p
        // 345m again is not, and a check that only counted runs
        // by number would not know the difference.
        let mut pricer = Pricer::new(CLOSED, &[4; 34]);
        let got = pricer.yaku_of(&reading(&[
            ("345m", 1, 0),
            ("345p", 1, 0),
            ("345s", 1, 0),
            ("678p", 1, 0),
            ("99s", 0, 1),
        ]));
        assert!(got.contains(&Yaku::Sanshoku(2)), "{got:?}");
        let got = pricer.yaku_of(&reading(&[
            ("345m", 1, 0),
            ("345p", 1, 0),
            ("345345m", 2, 0),
            ("99s", 0, 1),
        ]));
        assert!(!got.contains(&Yaku::Sanshoku(2)), "no souzu run: {got:?}");
    }

    #[test]
    fn ittsu_holds_its_three_runs_back_and_shortens_the_goal() {
        // 123m 45m 234p 55s: the anchor takes what the hand
        // holds toward 123m, 456m and 789m, owes the rest, and
        // leaves one mentsu and a pair for the tree.
        let tiles = hand("12345m234p55s").unwrap();
        let live: [u8; 34] = std::array::from_fn(|t| 4 - tiles[t]);
        let red = Yaku::Ittsu(0).reduce(CLOSED, &tiles, &live, 4, 1).unwrap();
        assert_eq!((red.mg, red.pg), (1, 1));
        assert_eq!(red.committed.len(), 3);
        // 123m whole, 45m of 456m, nothing of 789m.
        let need: Vec<u8> = red.committed.iter().map(PlannedBlock::need).collect();
        assert_eq!(need, vec![0, 1, 3]);
        assert_eq!(red.prepaid, 4);
        assert_eq!(red.tiles[0], 0, "the manzu are spoken for");
        assert_eq!(red.tiles[10], 1, "the pinzu are not");
    }

    #[test]
    fn an_anchor_that_the_wall_cannot_supply_is_out_of_reach() {
        let tiles = hand("12345m234p55s").unwrap();
        let mut live: [u8; 34] = std::array::from_fn(|t| 4 - tiles[t]);
        assert!(Yaku::Ittsu(0).reduce(CLOSED, &tiles, &live, 4, 1).is_some());
        live[8] = 0;
        assert!(
            Yaku::Ittsu(0).reduce(CLOSED, &tiles, &live, 4, 1).is_none(),
            "no 9m left, no 789m",
        );
        // Three runs will not fit in two mentsu either.
        assert!(Yaku::Ittsu(0).reduce(CLOSED, &tiles, &live, 2, 1).is_none());
    }

    #[test]
    fn a_hand_is_not_all_triplets_and_all_runs_at_once() {
        // A cell four draws from four mentsu has not decided
        // what it will be, so toitoi and pinfu each look free
        // in it. They cannot both be.
        let cells = reading(&[("22p", 0, 1), ("33445566s", 4, 0)]);
        let mut pricer = Pricer::new(CLOSED, &[4; 34]);
        let got = pricer.yaku_of(&cells);
        assert!(
            !(got.contains(&Yaku::Toitoi) && got.contains(&Yaku::Pinfu)),
            "{got:?}"
        );
        assert!(got.contains(&Yaku::Tanyao), "still all simples: {got:?}");
    }

    #[test]
    fn the_richer_of_two_incompatible_yaku_wins() {
        let cells = reading(&[("22p", 0, 1), ("33445566s", 4, 0)]);
        let mut pricer = Pricer::new(CLOSED, &[4; 34]);
        let got = pricer.yaku_of(&cells);
        assert!(
            got.contains(&Yaku::Toitoi),
            "toitoi is two han and pinfu one: {got:?}"
        );
    }

    #[test]
    fn a_flush_is_not_counted_twice() {
        let cells = reading(&[
            ("123p", 1, 0),
            ("456p", 1, 0),
            ("789p", 1, 0),
            ("111p", 1, 0),
            ("99p", 0, 1),
        ]);
        let mut pricer = Pricer::new(CLOSED, &[4; 34]);
        let got = pricer.yaku_of(&cells);
        assert!(got.contains(&Yaku::Chinitsu(1)), "{got:?}");
        assert!(
            !got.contains(&Yaku::Honitsu(1)),
            "chinitsu implies it: {got:?}"
        );
    }

    #[test]
    fn a_reading_still_short_of_a_yaku_does_not_claim_it() {
        // One draw from four mentsu and a pair, but the draw it
        // wants is a 9s: the reading is not tanyao and cannot be
        // made one for free.
        let cells = reading(&[
            ("234m", 1, 0),
            ("567m", 1, 0),
            ("234p", 1, 0),
            ("99s", 1, 0),
            ("55s", 0, 1),
        ]);
        let mut pricer = Pricer::new(CLOSED, &[4; 34]);
        let got = pricer.yaku_of(&cells);
        assert!(!got.contains(&Yaku::Tanyao), "{got:?}");
    }

    /// An arrangement written the way a plan row shows it.
    fn blocks_of(a: &Arrangement) -> Vec<String> {
        let name = |tiles: &[u8]| {
            tiles
                .iter()
                .map(|&t| {
                    let (num, suit) = if t < 27 {
                        (t % 9 + 1, ["m", "p", "s"][(t / 9) as usize])
                    } else {
                        (t - 26, "z")
                    };
                    format!("{num}{suit}")
                })
                .collect::<String>()
        };
        a.blocks.iter().map(|b| name(&b.want_tiles())).collect()
    }

    #[test]
    fn chanta_arranges_a_finished_hand_into_its_blocks() {
        // 123m 789p 111s EEE 99s: every block touches an end,
        // and the arrangement names all five of them.
        let tiles = hand("123m789p111s99sEE1z").unwrap();
        let mut shape = ConstrainedShape::new(Yaku::Chanta, CLOSED, &[4; 34]).unwrap();
        let plans = shape.arrangements(&tiles, 4, 1);
        assert!(!plans.is_empty());
        let done = plans.iter().find(|a| a.cost == 0).unwrap();
        let mut got = blocks_of(done);
        got.sort();
        assert_eq!(
            got,
            vec!["1m2m3m", "1s1s1s", "1z1z1z", "7p8p9p", "9s9s"],
            "{got:?}"
        );
        assert_eq!(done.cut.iter().sum::<u8>(), 0, "nothing left over");
    }

    #[test]
    fn an_arrangement_owes_exactly_the_goals_distance() {
        // 123m 789p 111s EE and a lone 9s, two draws from
        // chanta. Every arrangement it offers is two draws out.
        let tiles = hand("123m789p111s9sEE").unwrap();
        let mut shape = ConstrainedShape::new(Yaku::Chanta, CLOSED, &[4; 34]).unwrap();
        let distance = shape.constrained_distance(&tiles, 4, 1).unwrap();
        assert_eq!(distance, 2);
        let plans = shape.arrangements(&tiles, 4, 1);
        assert!(!plans.is_empty());
        for plan in &plans {
            assert_eq!(plan.cost, distance, "{:?}", blocks_of(plan));
            let owed: u8 = plan.blocks.iter().map(PlannedBlock::need).sum();
            assert_eq!(owed, distance);
        }
    }

    #[test]
    fn an_arrangement_uses_each_copy_once() {
        // 123m twice: the second 123m may not borrow the first
        // one's tiles, so it has to owe three draws of its own.
        let tiles = hand("123m789p111s99sEE").unwrap();
        let mut shape = ConstrainedShape::new(Yaku::Chanta, CLOSED, &[4; 34]).unwrap();
        for plan in shape.arrangements(&tiles, 4, 1) {
            let mut used = [0_u8; 34];
            for block in &plan.blocks {
                for (u, h) in used.iter_mut().zip(block.held.iter()) {
                    *u += h;
                }
            }
            for (tile, &count) in used.iter().enumerate() {
                assert!(
                    count + plan.cut[tile] <= tiles[tile],
                    "tile {tile} handed out {count} times of {}",
                    tiles[tile]
                );
            }
        }
    }

    #[test]
    fn pinfu_arranges_itself_out_of_runs_alone() {
        let tiles = hand("123m456m789m123p55p").unwrap();
        let east = Context {
            seat: Some(27),
            round: Some(27),
            ..CLOSED
        };
        let mut shape = ConstrainedShape::new(Yaku::Pinfu, east, &[4; 34]).unwrap();
        let plans = shape.arrangements(&tiles, 4, 1);
        let done = plans.iter().find(|a| a.cost == 0).unwrap();
        for block in &done.blocks {
            let tiles = block.want_tiles();
            let run = tiles.len() == 3 && tiles[1] == tiles[0] + 1 && tiles[2] == tiles[0] + 2;
            assert!(run || block.share == (0, 1), "{:?}", blocks_of(done));
        }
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
    fn a_kotsu_anchor_leaves_a_fourth_copy_a_run_can_still_use() {
        // 11 3333 4 55 8m 134p, aiming at 333m/333p/333s. The
        // triplet takes three of the four 3m; the one it leaves
        // is not a spare pair waiting on a wall with nothing in
        // it, it is the 3m of 345m, and the hand holds the 4m
        // and the 5m already. So the hand is five draws out —
        // two 3p, three 3s — and the reduction the plan tree
        // runs on has to agree with the exact goal distance.
        let tiles = hand("1133334558m134p").unwrap();
        let live: [u8; 34] = std::array::from_fn(|t| 4 - tiles[t]);
        let doukou = Yaku::Doukou(2);
        assert_eq!(doukou.distance(CLOSED, &tiles, &live, 4, 1), Some(5));
        let red = doukou.reduce(CLOSED, &tiles, &live, 4, 1).unwrap();
        assert_eq!(red.tiles[2], 1, "the fourth 3m stays in the hand");
        let via = red.prepaid + super::super::structure::shape_distance(&red.tiles, red.mg, red.pg);
        assert_eq!(via, 5, "prepaid {} on {:?}", red.prepaid, &red.tiles[..9]);
    }

    #[test]
    fn a_lone_honor_the_anchor_leaves_behind_is_still_struck() {
        // The fourth chun after the triplet has taken three is
        // no block and never will be: nothing but another chun
        // can use it, and there are none.
        let tiles = hand("234m567p11s CCCC").unwrap();
        let live: [u8; 34] = std::array::from_fn(|t| 4 - tiles[t]);
        let red = Yaku::Yakuhai(33)
            .reduce(CLOSED, &tiles, &live, 4, 1)
            .unwrap();
        assert_eq!(red.tiles[33], 0);
        assert_eq!(red.live[33], 0);
    }

    #[test]
    fn a_chanta_reading_cannot_also_be_an_ittsu_one() {
        // 123m, 789m, 999s and an east, all chanta blocks, plus
        // a 1245m group one draw from either 123m or 456m. Read
        // as chanta it draws the 3m; read as the middle of an
        // ittsu it draws the 6m. Both goals are one draw away,
        // and asked one at a time both look free — but 456m is
        // not a chanta block, so no single reading is both.
        let cells = reading(&[
            ("123m", 1, 0),
            ("789m", 1, 0),
            ("1245m", 1, 0),
            ("999s", 1, 0),
            ("E", 0, 1),
        ]);
        let mut pricer = Pricer::new(CLOSED, &[4; 34]);
        let got = pricer.yaku_of(&cells);
        assert!(
            !(got.contains(&Yaku::Chanta) && got.contains(&Yaku::Ittsu(0))),
            "{got:?}"
        );
        assert!(got.contains(&Yaku::Chanta), "{got:?}");
    }

    #[test]
    fn a_pinfu_reading_cannot_also_carry_a_dragon_triplet() {
        // Three runs, a pair, and a cell three draws from a
        // mentsu it has not chosen. Pinfu says that mentsu is a
        // run; the yakuhai says it is a chun triplet. The cell
        // pays the same three draws either way, which is what
        // makes both look free until they are asked together.
        let cells = reading(&[
            ("234m", 1, 0),
            ("567m", 1, 0),
            ("234p", 1, 0),
            ("", 1, 0),
            ("55s", 0, 1),
        ]);
        let mut pricer = Pricer::new(CLOSED, &[4; 34]);
        let got = pricer.yaku_of(&cells);
        assert!(
            !(got.contains(&Yaku::Pinfu) && got.contains(&Yaku::Yakuhai(33))),
            "{got:?}"
        );
    }

    #[test]
    fn an_all_honor_reading_is_no_flush() {
        // 111z 222z 333z 555z 66z holds no suited tile, so it is
        // a honitsu in no suit — tsuuiisou — rather than a
        // honitsu in all three, which is what the three tile
        // masks each say on their own.
        let cells = reading(&[
            ("111z", 1, 0),
            ("222z", 1, 0),
            ("333z", 1, 0),
            ("555z", 1, 0),
            ("66z", 0, 1),
        ]);
        let mut pricer = Pricer::new(CLOSED, &[4; 34]);
        let got = pricer.yaku_of(&cells);
        assert!(
            !got.iter()
                .any(|y| matches!(y, Yaku::Honitsu(_) | Yaku::Chinitsu(_))),
            "{got:?}"
        );
        assert!(got.contains(&Yaku::Toitoi), "{got:?}");
        assert!(got.contains(&Yaku::Tsuuiisou), "{got:?}");
        // Nor is it honroutou: with no terminal it is tsuuiisou.
        assert!(!got.contains(&Yaku::Honroutou), "{got:?}");
        // And the yakuman is the whole credit, as agari has it.
        assert_eq!(credit_outcome(&got, 0), vec![Yaku::Tsuuiisou]);
        // One manzu triplet makes it the manzu honitsu, and only
        // that one.
        let cells = reading(&[
            ("111m", 1, 0),
            ("222z", 1, 0),
            ("333z", 1, 0),
            ("555z", 1, 0),
            ("66z", 0, 1),
        ]);
        let got = pricer.yaku_of(&cells);
        let flushes: Vec<Yaku> = got
            .into_iter()
            .filter(|y| matches!(y, Yaku::Honitsu(_) | Yaku::Chinitsu(_)))
            .collect();
        assert_eq!(flushes, vec![Yaku::Honitsu(0)]);
    }

    #[test]
    fn chanta_and_junchan_need_a_run() {
        // 111m 999p 111s 111z 99s: every block holds a terminal
        // or an honor, and not one is a run. That is honroutou
        // beside toitoi, not chanta beside toitoi — which no
        // hand can be, since chanta needs a run.
        let cells = reading(&[
            ("111m", 1, 0),
            ("999p", 1, 0),
            ("111s", 1, 0),
            ("111z", 1, 0),
            ("99s", 0, 1),
        ]);
        let mut pricer = Pricer::new(CLOSED, &[4; 34]);
        let got = pricer.yaku_of(&cells);
        assert!(!got.contains(&Yaku::Chanta), "{got:?}");
        assert!(got.contains(&Yaku::Toitoi), "{got:?}");
        assert!(got.contains(&Yaku::Honroutou), "{got:?}");
        // Without the honor it is chinroutou, not junchan, and
        // not honroutou either.
        let cells = reading(&[
            ("111m", 1, 0),
            ("999p", 1, 0),
            ("111s", 1, 0),
            ("999m", 1, 0),
            ("99s", 0, 1),
        ]);
        let got = pricer.yaku_of(&cells);
        assert!(!got.contains(&Yaku::Junchan), "{got:?}");
        assert!(!got.contains(&Yaku::Honroutou), "{got:?}");
        assert!(got.contains(&Yaku::Toitoi), "{got:?}");
        assert!(got.contains(&Yaku::Chinroutou), "{got:?}");
        // Swap a triplet for a run and it is chanta again.
        let cells = reading(&[
            ("123m", 1, 0),
            ("999p", 1, 0),
            ("111s", 1, 0),
            ("111z", 1, 0),
            ("99s", 0, 1),
        ]);
        let got = pricer.yaku_of(&cells);
        assert!(got.contains(&Yaku::Chanta), "{got:?}");
        assert!(!got.contains(&Yaku::Toitoi), "{got:?}");
    }

    #[test]
    fn credited_han_never_exceeds_what_agari_scores() {
        // Random finished hands, read as their own blocks and
        // won by ron on each of their tiles in turn, the way a
        // reading one draw from home is priced. Whatever the
        // pricer credits must be no more than agari scores the
        // same hand, less the yaku the pricer does not model:
        // the price is a floor. The pools lean toward flushes
        // and terminal hands, where the masks admit the most,
        // and include honors alone and terminals alone, so that
        // tsuuiisou and chinroutou are landed and checked too.
        use crate::algo::agari::{Agari, AgariCalculator};
        let ctx = Context {
            closed: true,
            seat: Some(28),
            round: Some(27),
        };
        let terminals = [0, 8, 9, 17, 18, 26];
        let pools: [Vec<u8>; 6] = [
            (0..34).collect(),
            (0..9).chain(27..34).collect(),
            terminals.into_iter().chain(27..34).collect(),
            (0..27).collect(),
            (27..34).collect(),
            terminals.to_vec(),
        ];
        let mut rng = Lcg(0x5eed);
        let mut pricer = Pricer::new(ctx, &[4; 34]);
        let mut landed = [0; 2];
        for _ in 0..4000 {
            let at = (rng.next() % 6) as usize;
            let pool = &pools[at];
            let mut pick = || pool[rng.next() as usize % pool.len()];
            let mut blocks: Vec<Cell> = Vec::new();
            for share in [(1, 0), (1, 0), (1, 0), (1, 0), (0, 1)] {
                // A run would take the terminals pool out of
                // terminals, so it builds triplets alone.
                let (t, run) = (pick(), at != 5 && pick() % 2 == 0);
                let mut want = [0_u8; 34];
                if share.1 == 1 {
                    want[t as usize] = 2;
                } else if run && t < 27 {
                    let start = t - (t % 9).saturating_sub(6);
                    want[start as usize..start as usize + 3].fill(1);
                } else {
                    want[t as usize] = 3;
                }
                blocks.push(Cell {
                    counts: want,
                    share,
                    dist: 0,
                    block: Some(want),
                });
            }
            let mut counts = [0_u8; 34];
            for b in &blocks {
                for (c, w) in counts.iter_mut().zip(b.counts) {
                    *c += w;
                }
            }
            if counts.iter().any(|&c| c > 4) {
                continue;
            }
            // Shousangen is scored by agari and not modelled
            // here.
            let dragons = &counts[31..34];
            let shousangen =
                dragons.iter().filter(|&&c| c >= 3).count() == 2 && dragons.contains(&2);
            let unmodelled = 2 * u8::from(shousangen);
            let yaku = pricer.yaku_of(&blocks);
            for (at, b) in blocks.iter().enumerate() {
                for tile in (0..34_u8).filter(|&t| b.counts[t as usize] > 0) {
                    let mut before = blocks.clone();
                    before[at].counts[tile as usize] -= 1;
                    before[at].dist = 1;
                    let mut set = yaku.clone();
                    if !two_sided_win(&b.counts, b.share, tile) {
                        set.retain(|&y| y != Yaku::Pinfu);
                    }
                    let credited = credit_outcome(&set, concealed_triplets(&before));
                    for (n, yakuman) in [Yaku::Tsuuiisou, Yaku::Chinroutou].iter().enumerate() {
                        landed[n] += usize::from(credited.contains(yakuman));
                    }
                    let han: u8 = credited.iter().map(|y| y.han(ctx)).sum();
                    let calc = AgariCalculator {
                        tehai: &counts,
                        is_menzen: true,
                        chis: &[],
                        pons: &[],
                        minkans: &[],
                        ankans: &[],
                        bakaze: 27,
                        jikaze: 28,
                        winning_tile: tile,
                        is_ron: true,
                    };
                    let truth = match calc.search_yakus() {
                        Some(Agari::Normal { han, .. }) => han - unmodelled,
                        Some(Agari::Yakuman(n)) => 13 * n,
                        None => 0,
                    };
                    assert!(
                        han <= truth,
                        "{:?} won on {tile}: {credited:?} is {han} han, agari {truth}",
                        expand(&counts)
                    );
                }
            }
        }
        assert!(landed.iter().all(|&n| n > 0), "{landed:?}");
    }
}
