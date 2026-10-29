//! The goals a hand can aim at: the plain shape goal, and each
//! yaku goal worth pricing, with its tree, odds and price.

use super::forms::form_goal;
use super::price::{Pricing, count_aka};
use crate::algo::forms::FormReading;
use crate::algo::plan_view::{TreeOpts, fold_interchangeable, value_role};
use crate::algo::structure::{
    Draws, FULL_HAND, GoalShape, HandError, MAX_EXACT_DISTANCE, PlainShape, PlainWithin,
    PlanScorer, ShapeId, ShapedCell, TileGroup, ViewStyle, analyze_hand_slack,
    analyze_hand_with_live, hand_goal, shape_completion, tiles_of,
};
use crate::algo::yaku::{
    ConstrainedShape, Context, Found, PlannedBlock, Reduction, Yaku, count_dora, points,
};
use std::cmp::Ordering;
use std::collections::HashMap;

/// One goal the hand can aim at: the plain shape goal, or a
/// yaku goal, whose tiles are the hand restricted to what that
/// yaku can use. A restricted hand is a smaller hand, so its
/// distance is the price of aiming at the yaku and every other
/// number falls out of the ordinary analysis of it.
#[derive(Debug, Clone)]
pub struct Goal {
    /// The yaku aimed at, or `None` for the plain goal.
    pub yaku: Option<Yaku>,
    /// The tree that plans this goal, when one can be built.
    /// Absent for the yaku whose constraint is on block shape:
    /// the ordinary decomposition would plan blocks they forbid,
    /// so their readings are `arrangements` instead.
    pub root: Option<TileGroup>,
    /// Copies of each tile still out *and usable by this goal*.
    /// A yaku restricts the draws that help as much as the tiles
    /// already held, so its unusable tiles are dead: zero here.
    pub live: [u8; 34],
    /// Blocks held out of the tree — the yakuhai triplet, or an
    /// ittsu's three runs — with what the hand already holds
    /// toward each.
    pub committed: Vec<PlannedBlock>,
    /// The ways a block-constrained yaku can read this hand. Its
    /// legal blocks are a fixed list, so the readings can simply
    /// be enumerated, and each one is already a plan with
    /// nothing left to interpret below it. Everything the search
    /// found, widest reading first; only the first
    /// `found.shown` are worth showing.
    pub arrangements: Found,
    /// Tiles of the hand this goal's tree does not contain,
    /// because aiming at it means discarding them. They are part
    /// of every reading of it, so a restricted reading still
    /// accounts for the whole hand.
    pub cut: Vec<u8>,
    /// Tiles from completing the goal: the hand's tiles away,
    /// not shanten.
    pub distance: u8,
    /// What completing it pays: a non-dealer ron at 30 fu.
    pub points: i32,
    /// The odds the goal completes within the horizon, as one
    /// whole-hand recursion, or `None` for a block-constrained
    /// yaku with no shape to measure it by.
    pub odds: Option<f64>,
    /// Named in [`Situation::yaku`], so offered whatever it
    /// costs.
    pub forced: bool,
    /// For kokushi and chiitoitsu, the one reading the goal is:
    /// they have no blocks to plan, and so no tree.
    pub form: Option<FormReading>,
}

impl Goal {
    /// Its odds times what it pays.
    pub fn ev(&self) -> Option<f64> {
        Some(self.odds? * f64::from(self.points))
    }

    /// Whether it can finish at all in `horizon` draws: its
    /// distance counts every tile it still owes, the blocks it
    /// holds back included.
    pub const fn finishes(&self, horizon: u8) -> bool {
        self.distance <= horizon
    }
}

/// The odds that a goal is reached within the horizon, as one
/// whole-hand recursion rather than a product over cells.
///
/// A plan's odds are those of its own cells, which a nested
/// plan shares with the rest of the hand it does not see. The
/// reading list compares goals, so it asks the whole hand at
/// once, and asks every goal the same way: the only difference
/// between a plain goal and a chanta one is which [`GoalShape`]
/// measures the distance.
fn goal_odds(shape: &mut dyn GoalShape, counts: &[u8; 34], share: (u8, u8), draws: Draws) -> f64 {
    shape_completion(
        shape,
        counts,
        share,
        &draws.live,
        draws.unseen,
        draws.horizon,
    )
}

/// The tiles a restricted goal leaves behind: what the hand
/// holds, less what its tree plans and less the block it holds
/// out. Rendering them keeps a restricted reading honest — it
/// is still a reading of all thirteen tiles, and the ones it
/// throws away are the price of aiming at it.
fn cut_tiles(tehai: &[u8; 34], kept: &[u8; 34], held: &[PlannedBlock]) -> Vec<u8> {
    let mut left = *tehai;
    for (l, &k) in left.iter_mut().zip(kept.iter()) {
        *l -= k;
    }
    for block in held {
        for (l, &h) in left.iter_mut().zip(block.held.iter()) {
            *l = l.saturating_sub(h);
        }
    }
    tiles_of(&left)
}

/// The yaku [`Situation::yaku`] asks for, checked.
///
/// One argument can name many: bare `iipeiko` is every run,
/// bare `honitsu` every suit. So a member that scores nothing
/// or cannot be reached is dropped quietly, and only an
/// argument left with no member at all is an error — otherwise
/// naming a family would fail on whichever of its members the
/// hand happens to have no tiles for.
///
/// Asking is the point: silence in answer to a direct question
/// is indistinguishable from a typo, so an argument that names
/// nothing showable says which of the three things went wrong
/// rather than printing a list without it.
fn forced_yaku(
    names: &[String],
    ctx: Context,
    tehai: &[u8; 34],
    live: &[u8; 34],
    mg: u8,
    pg: u8,
) -> Result<Vec<Yaku>, YakuArgError> {
    let mut forced: Vec<Yaku> = Vec::new();
    for name in names {
        let Some(members) = Yaku::parse(name) else {
            return Err(YakuArgError::Unknown(name.clone()));
        };
        let scoring: Vec<Yaku> = members.iter().copied().filter(|y| y.han(ctx) > 0).collect();
        if scoring.is_empty() {
            return Err(YakuArgError::ScoresNothing {
                name: name.clone(),
                needs_closed: members.iter().all(|y| y.requires_closed()),
            });
        }
        if (mg, pg) != (4, 1) && scoring.iter().all(|y| y.form().is_some()) {
            return Err(YakuArgError::NeedsStandardGoal(name.clone()));
        }
        let reachable: Vec<Yaku> = scoring
            .into_iter()
            .filter(|y| y.distance(ctx, tehai, live, mg, pg).is_some())
            .collect();
        if reachable.is_empty() {
            return Err(YakuArgError::Unreachable(name.clone()));
        }
        forced.extend(reachable);
    }
    Ok(forced)
}

/// Why a name in [`Situation::yaku`] was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum YakuArgError {
    /// No yaku goes by this name.
    Unknown(String),
    /// Every member is worth no han here: it needs a closed
    /// hand, or it is a wind that is neither seat nor round.
    ScoresNothing {
        name: String,
        /// Whether that is because it needs a closed hand,
        /// rather than being a wind of neither seat nor round.
        needs_closed: bool,
    },
    /// Every scoring member needs tiles the hand can no longer
    /// get.
    Unreachable(String),
    /// It is kokushi or chiitoitsu, and the hand is read toward
    /// some goal other than four mentsu and a pair.
    NeedsStandardGoal(String),
}

impl std::fmt::Display for YakuArgError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unknown(name) => write!(
                f,
                "unknown yaku: {name}. Known: tanyao, pinfu, chanta, junchan, \
                 toitoi, honroutou, tsuuiisou, chinroutou, honitsu, chinitsu and \
                 ittsu (optionally with a suit, as honitsu(s)), yakuhai (or \
                 yakuhai(E/S/W/N/P/F/C)), sanshoku(1-7), doukou(1-9), iipeiko (or iipeiko(123m)), chiitoitsu and kokushi"
            ),
            Self::ScoresNothing { name, needs_closed } => {
                let why = if *needs_closed {
                    "it needs a closed hand"
                } else {
                    "it is neither this seat's wind nor the round's"
                };
                write!(f, "{name} scores nothing here: {why}")
            }
            Self::Unreachable(name) => write!(
                f,
                "{name} cannot be reached from this hand: the tiles it needs are gone"
            ),
            Self::NeedsStandardGoal(name) => {
                write!(f, "{name} needs a full hand read toward 4 mentsu + 1 pair")
            }
        }
    }
}

/// Why a hand's goals could not be built.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GoalsError {
    /// The hand cannot be read toward the goal at all.
    Hand(HandError),
    /// The hand holds this many tiles, short of [`FULL_HAND`]: a
    /// fragment holds no yaku, so it has no value to price.
    Partial(u8),
    /// A name in [`Situation::yaku`] was refused.
    Yaku(YakuArgError),
}

impl std::fmt::Display for GoalsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Hand(e) => e.fmt(f),
            Self::Partial(count) => write!(
                f,
                "{count} tiles is short of a full hand, and only a full hand has a value"
            ),
            Self::Yaku(e) => e.fmt(f),
        }
    }
}

impl From<HandError> for GoalsError {
    fn from(e: HandError) -> Self {
        Self::Hand(e)
    }
}

impl From<YakuArgError> for GoalsError {
    fn from(e: YakuArgError) -> Self {
        Self::Yaku(e)
    }
}

/// What the analysis is told about the hand beyond its tiles.
#[derive(Debug, Clone, Default)]
pub struct Situation {
    pub ctx: Context,
    /// Dora indicators, as tile ids.
    pub dora_indicators: Vec<u8>,
    /// Red fives the hand holds, per suit (m, p, s). The tiles
    /// themselves are counted as plain fives: a red five is a
    /// five for every purpose but its han.
    pub red_fives: [u8; 3],
    /// Yaku to analyse whatever they cost, by the names
    /// [`Yaku::parse`] reads. One name can stand for several
    /// yaku (bare `iipeiko` is every run); it is refused only
    /// when none of them scores here and is reachable.
    pub yaku: Vec<String>,
    /// How many tiles over the plain goal's distance a yaku
    /// goal may cost before it is dropped unanalysed.
    pub yaku_slack: u8,
    /// How a yaku goal's own tree is factored.
    pub view_style: ViewStyle,
}

/// Every goal worth pricing for one hand, and what they are
/// priced against.
#[derive(Debug, Clone)]
pub struct Goals {
    /// Best expected value first; goals with no odds last,
    /// nearest first.
    pub goals: Vec<Goal>,
    pub ctx: Context,
    /// Dora indicators, as copies of each tile type.
    pub dora: [u8; 34],
    /// Red fives the hand holds, per suit.
    pub red: [u8; 3],
    /// The tree options the goals were built under, with the
    /// hand's own live counts.
    pub tree: TreeOpts,
}

impl Goals {
    /// Every goal worth pricing for a full hand aiming at `mg`
    /// mentsu and `pg` pairs: the plain one, plus each yaku whose
    /// restricted hand is within `situation.yaku_slack` tiles of
    /// the plain distance, plus any named in `situation.yaku`
    /// however far off they are. Of a family of yaku (the seven
    /// sanshoku) only the members at its closest distance are
    /// goals, unless others are named; the reading list then
    /// chooses one of them.
    ///
    /// The plain goal's tree is the hand's, factored by
    /// `situation.view_style` with `tree.slack` of upside. In it,
    /// as in every yaku goal's tree, the lone tiles that are
    /// worth the same are folded into one cell each (see
    /// [`fold_interchangeable`]), each tree against what its
    /// goal can draw.
    pub fn new(
        tehai: &[u8; 34],
        mg: u8,
        pg: u8,
        situation: &Situation,
        tree: TreeOpts,
    ) -> Result<Self, GoalsError> {
        hand_goal(tehai, Some(mg), Some(pg))?;
        let count: u8 = tehai.iter().sum();
        if count < FULL_HAND {
            return Err(GoalsError::Partial(count));
        }
        let root = analyze_hand_slack(tehai, mg, pg, situation.view_style, tree.slack);
        Ok(Self::with_root(tehai, root, mg, pg, situation, tree, true)?)
    }

    /// The plain goal: the hand as it stands.
    pub fn plain(&self) -> &Goal {
        self.goals
            .iter()
            .find(|g| g.yaku.is_none())
            .expect("every hand has a plain goal")
    }

    /// As [`Goals::new`], with the plain goal read from `plain`,
    /// the hand's tree under `tree`, and the trees folded only
    /// when `fold`.
    pub(super) fn with_root(
        tehai: &[u8; 34],
        plain: TileGroup,
        mg: u8,
        pg: u8,
        situation: &Situation,
        tree: TreeOpts,
        fold: bool,
    ) -> Result<Self, YakuArgError> {
        let goals = value_goals(tehai, plain, mg, pg, situation, tree, fold)?;
        let mut dora = [0_u8; 34];
        for &tile in &situation.dora_indicators {
            dora[tile as usize] += 1;
        }
        Ok(Self {
            goals,
            ctx: situation.ctx,
            dora,
            red: situation.red_fives,
            tree,
        })
    }

    /// What `goal`'s readings are priced against.
    pub(super) fn pricing(&self, goal: &Goal) -> Pricing {
        Pricing {
            ctx: self.ctx,
            dora: self.dora,
            red: self.red,
            odds_to_divide: goal.odds.unwrap_or(0.),
        }
    }
}

/// The odds that a reduced goal's rest of the hand and the blocks
/// it holds back all complete, together, within the draws left.
fn held_odds(reduction: &Reduction, draws: Draws) -> f64 {
    let mut blocks = Vec::with_capacity(reduction.committed.len());
    for block in &reduction.committed {
        let Some(shape) = ConstrainedShape::of_block(&block.want, &draws.live) else {
            return 0.;
        };
        blocks.push((block, shape));
    }
    let mut rest = PlainWithin {
        held: reduction.tiles,
        cap: reduction.live,
    };
    let mut cells = vec![ShapedCell {
        id: ShapeId::Within(reduction.live),
        shape: &mut rest,
        counts: reduction.tiles,
        share: (reduction.mg, reduction.pg),
    }];
    cells.extend(blocks.iter_mut().map(|(block, shape)| ShapedCell {
        id: ShapeId::Block(block.want),
        shape,
        counts: block.held,
        share: block.share,
    }));
    PlanScorer::new(&draws.live, draws.unseen, draws.horizon).joint(&mut cells)
}

fn value_goals(
    tehai: &[u8; 34],
    plain: TileGroup,
    mg: u8,
    pg: u8,
    situation: &Situation,
    t: TreeOpts,
    fold: bool,
) -> Result<Vec<Goal>, YakuArgError> {
    let ctx = situation.ctx;
    let closed = ctx.closed;
    let dora_indicators = &situation.dora_indicators;
    let forced = forced_yaku(&situation.yaku, ctx, tehai, &t.draws.live, mg, pg)?;
    let role = value_role(ctx, dora_indicators);
    let fold = |root: TileGroup, draws: Draws| {
        if fold {
            fold_interchangeable(&root, draws, &role)
        } else {
            root
        }
    };
    let plain = fold(plain, t.draws);

    let plain_distance = plain.stats.distance;
    // A closed hand can always riichi, so the plain goal is
    // never worth nothing. An open one cannot: with no yaku
    // there is no legal win, however fast the shape. Dora do
    // not rescue it — they are not a yaku.
    let red = situation.red_fives;
    let base_han = u8::from(closed) + count_dora(tehai, dora_indicators) + count_aka(tehai, red);
    let plain_odds = goal_odds(&mut PlainShape, tehai, (mg, pg), t.draws);
    let mut goals = vec![Goal {
        odds: Some(plain_odds),
        yaku: None,
        live: t.draws.live,
        committed: Vec::new(),
        distance: plain_distance,
        points: if closed { points(base_han) } else { 0 },
        root: Some(plain),
        forced: false,
        arrangements: Found::default(),
        cut: Vec::new(),
        form: None,
    }];

    // Anything named in the situation joins the candidates
    // however far off it is; `forced_yaku` has already refused
    // the ones this context cannot score or reach.
    let mut candidates = Yaku::candidates(ctx);
    // The irregular forms are goals only for a closed hand read
    // toward four mentsu and a pair, the hand they replace.
    if closed && (mg, pg) == (4, 1) {
        candidates.extend([Yaku::Kokushi, Yaku::Chiitoitsu]);
    }
    for yaku in &forced {
        if !candidates.contains(yaku) {
            candidates.push(*yaku);
        }
    }
    // A family is one plan at several numbers, and only its
    // closest members are goals; see [`Yaku::family`]. Every
    // member tied at the family's distance is priced, and which
    // of them represents it is decided once they are, by what
    // each is worth after the reading list's own rules
    // ([`Valued::ranked`](super::Valued::ranked)): choosing by
    // anything cheaper picked one the furiten rule then dropped,
    // and the family vanished.
    //
    // Past the distance odds are scored to, every member's odds
    // are the same unscored zero, so pricing cannot tell them
    // apart and is not paid for: the member worth the most han
    // is the one, then the first. That is what makes
    // sanshoku(123) beat sanshoku(234) when only one of them
    // keeps junchan company.
    let distances: Vec<(Yaku, Option<u8>)> = candidates
        .into_iter()
        .map(|y| (y, y.distance(ctx, tehai, &t.draws.live, mg, pg)))
        .collect();
    let mut closest: HashMap<u8, (u8, u8, Yaku)> = HashMap::new();
    for &(yaku, d) in &distances {
        let (Some(family), Some(d)) = (yaku.family(), d) else {
            continue;
        };
        let rank = (d, u8::MAX - yaku.han(ctx), yaku);
        if closest.get(&family).is_none_or(|&best| rank < best) {
            closest.insert(family, rank);
        }
    }
    for (yaku, distance) in distances {
        let forced = forced.contains(&yaku);
        if !forced
            && let Some(&(nearest, _, best)) = yaku.family().and_then(|f| closest.get(&f))
            && (distance != Some(nearest) || (nearest > MAX_EXACT_DISTANCE && yaku != best))
        {
            continue;
        }
        // A yaku worth no han is one this seat and round do not
        // score — a wind that is neither of ours. Naming one is
        // an error rather than a row, so nothing reaching here
        // is worth showing.
        if yaku.han(ctx) == 0 {
            continue;
        }
        let Some(distance) = distance else {
            continue;
        };
        if !forced && distance > plain_distance.saturating_add(situation.yaku_slack) {
            continue;
        }
        if let Some(form) = yaku.form() {
            goals.extend(form_goal(
                yaku,
                form,
                tehai,
                dora_indicators,
                red,
                forced,
                t.draws,
            ));
            continue;
        }
        // A shape-constrained yaku has an exact distance and
        // odds, but no tree: the ordinary decomposition would
        // plan blocks it forbids, so it is priced and ranked
        // with nothing shown below the table.
        let Some(reduction) = yaku.reduce(ctx, tehai, &t.draws.live, mg, pg) else {
            let han = yaku.han(ctx)
                + u8::from(closed)
                + count_dora(tehai, dora_indicators)
                + count_aka(tehai, red);
            let mut shape = ConstrainedShape::new(yaku, ctx, &t.draws.live);
            let odds = shape
                .as_mut()
                .map(|shape| goal_odds(shape, tehai, (mg, pg), t.draws));
            let arrangements = shape
                .as_mut()
                .map(|shape| shape.found_arrangements(tehai, mg, pg))
                .unwrap_or_default();
            goals.push(Goal {
                yaku: Some(yaku),
                root: None,
                live: t.draws.live,
                committed: Vec::new(),
                odds,
                distance,
                points: points(han),
                forced,
                arrangements,
                cut: Vec::new(),
                form: None,
            });
            continue;
        };
        let root = fold(
            analyze_hand_with_live(
                &reduction.tiles,
                reduction.mg,
                reduction.pg,
                situation.view_style,
                t.slack,
                &reduction.live,
            ),
            t.draws.with_live(reduction.live),
        );
        // Dora among the tiles this goal can actually use, plus
        // any sitting in the blocks it holds back.
        let held: u8 = reduction
            .committed
            .iter()
            .map(|block| count_dora(&block.want, dora_indicators))
            .sum();
        // Red fives only where held: a five still to be drawn is
        // a plain one as far as a floor is concerned.
        let mut red_kept = reduction.tiles;
        for block in &reduction.committed {
            for (k, h) in red_kept.iter_mut().zip(block.held.iter()) {
                *k += h;
            }
        }
        let han = yaku.han(ctx)
            + u8::from(closed)
            + count_dora(&reduction.tiles, dora_indicators)
            + held
            + count_aka(&red_kept, red);
        // The blocks held back still have to arrive, from the
        // same draws as the rest of the hand, so the two are
        // scored together: one joint question of the rest's cell
        // and a cell per block. The reduction has struck what
        // each block still wants from the rest's live counts, so
        // the rest draws only the copies the blocks leave it.
        //
        // A goal further off than the draws left cannot finish,
        // and its odds are zero; the scorer would ask it over the
        // draws it owes.
        let odds = if distance > t.draws.horizon {
            0.
        } else {
            held_odds(&reduction, t.draws)
        };
        goals.push(Goal {
            odds: Some(odds),
            yaku: Some(yaku),
            live: reduction.live,
            distance,
            points: points(han),
            root: Some(root),
            forced,
            arrangements: Found::default(),
            cut: cut_tiles(tehai, &reduction.tiles, &reduction.committed),
            committed: reduction.committed,
            form: None,
        });
    }
    goals.sort_by(|a, b| match (a.ev(), b.ev()) {
        (Some(x), Some(y)) => y.total_cmp(&x),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => a.distance.cmp(&b.distance),
    });
    Ok(goals)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hand::hand;

    #[test]
    fn a_yaku_asked_for_by_name_is_answered_or_refused() {
        let ctx = Context {
            closed: true,
            seat: None,
            round: None,
        };
        let tehai = hand("1113999m1117999s").unwrap();
        let live = Draws::for_hand(&tehai, 12).live;
        let asked =
            |name: &str, ctx: Context| forced_yaku(&[name.to_owned()], ctx, &tehai, &live, 4, 1);
        assert_eq!(
            asked("pinfuu", ctx),
            Err(YakuArgError::Unknown("pinfuu".to_owned()))
        );
        assert!(
            asked("pinfuu", ctx)
                .unwrap_err()
                .to_string()
                .starts_with("unknown yaku: pinfuu. Known: tanyao")
        );
        // A family names many, and the hand having no tiles for
        // most of them is not a reason to refuse the question.
        assert!(asked("iipeiko", ctx).unwrap().len() > 1);
        assert_eq!(asked("junchan", ctx).unwrap(), vec![Yaku::Junchan]);
        let open = Context {
            closed: false,
            ..ctx
        };
        let refused = asked("pinfu", open).unwrap_err();
        assert_eq!(
            refused,
            YakuArgError::ScoresNothing {
                name: "pinfu".to_owned(),
                needs_closed: true
            }
        );
        assert_eq!(
            refused.to_string(),
            "pinfu scores nothing here: it needs a closed hand"
        );
        assert_eq!(
            asked("yakuhai(W)", ctx).unwrap_err().to_string(),
            "yakuhai(W) scores nothing here: it is neither this seat's wind nor the round's"
        );
        // Kokushi and chiitoitsu replace four mentsu and a pair,
        // and mean nothing toward any other goal.
        assert_eq!(
            forced_yaku(&["kokushi".to_owned()], ctx, &tehai, &live, 3, 1)
                .unwrap_err()
                .to_string(),
            "kokushi needs a full hand read toward 4 mentsu + 1 pair"
        );
        assert_eq!(
            asked("chiitoitsu", open).unwrap_err(),
            YakuArgError::ScoresNothing {
                name: "chiitoitsu".to_owned(),
                needs_closed: true
            }
        );
        // With every chun seen, a chun triplet is out of reach.
        let mut gone = live;
        gone[33] = 0;
        assert_eq!(
            forced_yaku(&["yakuhai(C)".to_owned()], ctx, &tehai, &gone, 4, 1)
                .unwrap_err()
                .to_string(),
            "yakuhai(C) cannot be reached from this hand: the tiles it needs are gone"
        );
    }
}
