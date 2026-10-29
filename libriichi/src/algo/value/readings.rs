//! The reading list: every way to read a hand, priced, and the
//! policy that decides which of them are worth offering.
//!
//! [`Goals::value`] scores every goal's plans; [`Valued::ranked`]
//! then admits goals against the hand as it stands, drops the
//! readings a player could not actually declare, and orders the
//! rest best first. The admission rules are a [`Policy`], kept
//! apart from the pricing so a client can apply its own.

use super::arrangements::{BlockReading, priced_arrangements};
use super::forms::form_price;
use super::goals::{Goal, Goals};
use super::plans::{Outside, PriceCtx, ScoredPlan, scored_plans};
use super::price::{Price, Valuers, combined_price};
use crate::algo::forms::FormReading;
use crate::algo::plan_view::{TreeOpts, flatten_plan_cells, member_choices, reach};
use crate::algo::structure::{Node, Plan, View};
use crate::algo::yaku::Yaku;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

/// One reading of the whole hand, with its price.
///
/// The price is the reading's own share of its goal, plus the
/// shares of any readings of the same goal it dominates; see
/// [`Valued::ranked`].
#[derive(Debug, Clone)]
pub enum Reading<'a> {
    /// One exact plan of a goal's tree.
    Plan {
        goal: &'a Goal,
        /// The goal's scored tree, which the plan's own subtrees
        /// are priced against.
        entry: &'a GoalPlans<'a>,
        nodes: &'a [Node],
        plan: &'a Plan,
        price: Price,
    },
    /// One reading of a block-constrained yaku: cells like any
    /// other reading's, and nothing below it.
    Blocks {
        goal: &'a Goal,
        reading: &'a BlockReading<'a>,
        price: Price,
    },
    /// The one reading of kokushi or chiitoitsu, which is the
    /// whole goal; see [`Goal::form`].
    Form {
        goal: &'a Goal,
        reading: &'a FormReading,
        price: Price,
    },
}

impl Reading<'_> {
    pub const fn goal(&self) -> &Goal {
        match self {
            Self::Plan { goal, .. } | Self::Blocks { goal, .. } | Self::Form { goal, .. } => goal,
        }
    }

    pub const fn price(&self) -> &Price {
        match self {
            Self::Plan { price, .. } | Self::Blocks { price, .. } | Self::Form { price, .. } => {
                price
            }
        }
    }

    pub const fn ev(&self) -> f64 {
        self.price().ev
    }

    /// Whether this reading's odds are a floor rather than a
    /// measurement; see [`Price::floored`].
    pub const fn floored(&self) -> bool {
        self.price().floored
    }

    /// Tiles from completing the hand as this reading.
    pub fn distance(&self) -> u16 {
        match self {
            Self::Plan { entry, plan, .. } => entry.price.distance(plan),
            Self::Blocks { reading, .. } => reading.merged[0].cost.into(),
            Self::Form { reading, .. } => reading.distance.into(),
        }
    }

    /// The tile types that advance this reading, and their live
    /// copies: the reading's own acceptance plus whatever the
    /// blocks its goal holds back still want, those weighed
    /// against the whole wall.
    pub fn acceptance(&self) -> (Vec<u8>, u8) {
        match self {
            Self::Plan { entry, plan, .. } => entry
                .price
                .acceptance(&plan.acceptance, plan.acceptance_count),
            Self::Blocks { goal, reading, .. } => reading.acceptance(&goal.live),
            Self::Form { goal, reading, .. } => {
                let count = reading
                    .acceptance
                    .iter()
                    .map(|&t| goal.live[t as usize])
                    .sum();
                (reading.acceptance.clone(), count)
            }
        }
    }

    /// Whether it is worth listing; see [`BlockReading::shown`].
    pub const fn shown(&self) -> bool {
        match self {
            Self::Plan { .. } | Self::Form { .. } => true,
            Self::Blocks { reading, .. } => reading.shown,
        }
    }

    const fn price_mut(&mut self) -> &mut Price {
        match self {
            Self::Plan { price, .. } | Self::Blocks { price, .. } | Self::Form { price, .. } => {
                price
            }
        }
    }
}

/// One goal's tree, scored and priced.
#[derive(Debug, Clone)]
pub struct GoalPlans<'a> {
    pub goal: &'a Goal,
    /// The tree options this goal's plans were read under: the
    /// hand's, with the goal's own live counts.
    pub tree: TreeOpts,
    /// The whole hand this goal's readings are read against.
    pub price: PriceCtx,
    /// The rest of the hand beyond the goal's tree: the blocks it
    /// holds back, which every reading is scored as completing
    /// beside.
    pub outside: Outside,
    /// The views of the goal's tree its plans were scored over.
    pub views: Vec<&'a View>,
    /// Every plan of each view, exact and upside.
    pub per_view: Vec<Vec<Plan>>,
    /// The exact plans, scored and priced, best first.
    pub exact: Vec<ScoredPlan>,
}

impl GoalPlans<'_> {
    /// What aiming at this goal is worth: its readings together.
    ///
    /// This is what a goal is admitted on, rather than its best
    /// reading alone. A goal's odds are divided between the ways
    /// it can resolve, so a goal with fifteen readings would be
    /// judged on a fifteenth of itself if only its widest
    /// counted.
    pub fn ev(&self) -> f64 {
        goal_ev(self)
    }
}

/// Which goals and readings the list offers. Goals named in
/// [`Situation::yaku`](super::Situation::yaku) bypass `bar`,
/// `supersede` and `furiten`, and are offered whatever their
/// readings cost in draws; they are still held to the rest: a
/// reading is one reading, listed once, however many goals
/// reach it, and `per_goal_cap` lists only their best.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Policy {
    /// Admit a yaku goal only when it is worth at least the
    /// *weakest* reading of the hand as it stands at its best
    /// shanten. The weakest rather than the best, because odds
    /// fall far faster than points climb: a bar at the best
    /// reading admits only goals the hand is already on.
    pub bar: bool,
    /// Drop a goal the hand as it stands already lands for
    /// certain on some reading, or one a yaku that supersedes it
    /// reaches no further off (junchan over chanta).
    pub supersede: bool,
    /// Drop a reading when another reading keeps the same tiles,
    /// is no further away, and accepts everything it does: it is
    /// dominated, since the other line takes every tile it would
    /// at least as soon. At tenpai this is furiten — you cannot
    /// narrow your own wait, because passing your winning tile
    /// is furiten. Within one goal its share passes to the
    /// dominating reading; see [`Valued::ranked`].
    pub furiten: bool,
    /// The least a goal is worth listing for: a yaku goal worth
    /// less is not offered, whatever the bar, and the hand as it
    /// stands, worth less, is a [`Verdict`] rather than readings.
    /// Half a point is what the list prints as zero, so a goal
    /// under it has no figure to rank it by.
    pub least_ev: f64,
    /// At most this many readings of any one goal, the best
    /// listed and the rest summed as [`RankedGoal::truncated`].
    /// `None` keeps every one; the readings of the hand as it
    /// stands are the choice in front of you, and are capped only
    /// if this says so.
    pub per_goal_cap: Option<usize>,
}

impl Default for Policy {
    fn default() -> Self {
        Self {
            bar: true,
            supersede: true,
            furiten: true,
            least_ev: 0.5,
            per_goal_cap: None,
        }
    }
}

/// The reading list: every goal the policy admits, with the
/// readings it keeps.
#[derive(Debug, Clone)]
pub struct Ranked<'a> {
    /// Best expected value first, every goal whose odds are a
    /// floor after every goal that was measured. The hand as it
    /// stands is one of them.
    pub goals: Vec<RankedGoal<'a>>,
    /// What the readings of the hand as it stands are worth
    /// together: its goal's [`RankedGoal::ev`].
    pub hand_ev: f64,
    /// Whether any goal shows fewer readings than it kept; see
    /// [`RankedGoal::truncated`].
    pub truncated: bool,
    /// The yaku goals left out for being worth less than
    /// [`Policy::least_ev`], each with why.
    pub dropped: Vec<(&'a Goal, Verdict)>,
}

impl<'a> Ranked<'a> {
    /// Every reading of every goal, goal by goal.
    pub fn readings(&self) -> impl Iterator<Item = &Reading<'a>> {
        self.goals.iter().flat_map(|g| g.readings.iter())
    }

    /// The hand as it stands.
    pub fn plain(&self) -> Option<&RankedGoal<'a>> {
        self.goals.iter().find(|g| g.goal.yaku.is_none())
    }
}

/// One goal the list offers, with the readings it keeps.
#[derive(Debug, Clone)]
pub struct RankedGoal<'a> {
    pub goal: &'a Goal,
    /// Its scored tree, for a goal that has one.
    pub plans: Option<&'a GoalPlans<'a>>,
    /// Its readings, best first, each carrying the shares of the
    /// readings of this goal it dominates.
    pub readings: Vec<Reading<'a>>,
    /// Its readings' prices combined: what aiming at it is worth.
    pub price: Price,
    /// Whether some of its readings were the same line as another
    /// goal's, and are listed there instead.
    pub restated: bool,
    /// The readings it kept but does not list, together: those
    /// past [`Policy::per_goal_cap`], and a block-constrained
    /// yaku's past the readings worth showing. They are part of
    /// its worth, so `price` is `readings` and these together.
    pub truncated: Option<Truncated<'a>>,
    /// Why it is worth less than [`Policy::least_ev`], for the
    /// hand as it stands when it is: it is still listed, and
    /// its readings still sum to it, but there is nothing in them
    /// to rank.
    pub verdict: Option<Verdict>,
    /// Whether the search for its readings stopped short, so that
    /// its readings divide the odds of those found rather than of
    /// every reading it has; see [`Found::incomplete`].
    ///
    /// [`Found::incomplete`]: crate::algo::yaku::Found::incomplete
    pub incomplete: bool,
}

/// Why a goal is worth less than [`Policy::least_ev`]: the first
/// of these that holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// It owes more tiles than there are draws left.
    CannotComplete,
    /// It can finish, but as an open hand with no yaku, which
    /// cannot win.
    NoYaku,
    /// Its odds are a floor, not a measurement: it is further out
    /// than they are scored to; see [`Price::floored`].
    NotMeasured,
    /// It was measured, and is worth less.
    UnderAPoint,
}

impl Verdict {
    fn of(goal: &Goal, price: &Price, horizon: u8) -> Self {
        if !goal.finishes(horizon) {
            Self::CannotComplete
        } else if price.outcomes.iter().all(|o| o.points == 0) {
            Self::NoYaku
        } else if price.floored {
            Self::NotMeasured
        } else {
            Self::UnderAPoint
        }
    }
}

/// Readings a goal kept but does not list.
#[derive(Debug, Clone)]
pub struct Truncated<'a> {
    /// The readings themselves, best first.
    pub hidden: Vec<Reading<'a>>,
    /// Their prices combined.
    pub price: Price,
}

impl RankedGoal<'_> {
    /// What aiming at this goal is worth: its readings together.
    pub const fn ev(&self) -> f64 {
        self.price.ev
    }
}

/// Every goal of a hand, scored and priced; see [`Goals::value`].
#[derive(Debug, Clone)]
pub struct Valued<'a> {
    goals: &'a Goals,
    /// Every goal with a tree, scored, in goal order.
    plans: Vec<GoalPlans<'a>>,
    /// Every goal without one, with its arrangements priced.
    arrangements: Vec<(&'a Goal, Vec<BlockReading<'a>>)>,
    /// Kokushi and chiitoitsu, each with its one reading priced.
    forms: Vec<(&'a Goal, &'a FormReading, Price)>,
}

impl Goals {
    /// Scores and prices every goal's readings.
    pub fn value(&self) -> Valued<'_> {
        let valuers = Rc::new(RefCell::new(Valuers::default()));
        let arrangements = self
            .goals
            .iter()
            .filter(|g| g.root.is_none() && g.form.is_none())
            .map(|g| {
                let pricing = self.pricing(g);
                let mut valuers = valuers.borrow_mut();
                let priced =
                    priced_arrangements(&g.arrangements, pricing, self.tree.draws, &mut valuers);
                (g, priced)
            })
            .collect();
        let forms = self
            .goals
            .iter()
            .filter_map(|g| {
                let reading = g.form.as_ref()?;
                Some((
                    g,
                    reading,
                    form_price(
                        g,
                        reading,
                        self.pricing(g),
                        self.tree.draws.with_live(g.live),
                    ),
                ))
            })
            .collect();
        Valued {
            goals: self,
            plans: scored_goals(self, self.tree, &valuers),
            arrangements,
            forms,
        }
    }
}

/// A goal the list might offer, with every reading it has.
struct Candidate<'a> {
    goal: &'a Goal,
    plans: Option<&'a GoalPlans<'a>>,
    readings: Vec<Reading<'a>>,
    /// What each reading keeps and waits for; see [`row_shapes`].
    shapes: Vec<Vec<Shape>>,
    /// Tiles each reading is from complete.
    distances: Vec<u16>,
}

impl Candidate<'_> {
    /// Which of two goals keeps a reading they both are: the
    /// hand as it stands first, then a goal with a tree, then a
    /// block-constrained one. Only the hand's own readings sum
    /// to the header, and a tree's reading unfolds.
    const fn precedence(&self) -> u8 {
        match (self.goal.yaku, self.plans) {
            (None, _) => 0,
            (Some(_), Some(_)) => 1,
            (Some(_), None) => 2,
        }
    }
}

impl<'a> Valued<'a> {
    pub const fn goals(&self) -> &'a Goals {
        self.goals
    }

    /// Every goal with a tree, scored, in goal order.
    pub fn plans(&self) -> &[GoalPlans<'a>] {
        &self.plans
    }

    /// The plain goal's scored tree: the hand as it stands.
    pub fn plain(&self) -> Option<&GoalPlans<'a>> {
        self.plans.iter().find(|g| g.goal.yaku.is_none())
    }

    /// Every goal `policy` admits, with the readings it keeps,
    /// best first. This is the one selection: every view of the
    /// list — readings, or goals hung on the shape tree — shows
    /// what it returns.
    ///
    /// A reading dominated by another — the same tiles kept, no
    /// nearer, and accepting only some of what the other accepts
    /// — is not a line you would play (see [`Policy::furiten`]),
    /// but what it says is still true: the dominating line
    /// sometimes pays what it does. So within one goal the
    /// dominated reading's share of the goal's odds passes to the
    /// dominating one, whose outcomes then name it, and the
    /// goal's readings still sum to the goal. Two goals' odds
    /// come from separate whole-hand recursions, so between goals
    /// nothing passes: the dominated reading is simply dropped,
    /// and the hand as it stands never gives a reading up to
    /// another goal.
    ///
    /// The same tiles at the same distance with the same
    /// acceptance is one reading, listed once: under one goal it
    /// is merged, and between goals it stays with the goal that
    /// comes first (the hand as it stands, then a goal with a
    /// tree), even when the other was asked for — one line quoted
    /// at two prices is a contradiction, not a comparison.
    ///
    /// Goals are then admitted against the bar (see
    /// [`Policy::bar`]) on what their surviving readings are worth
    /// together, and a family of yaku (the seven sanshoku, the
    /// iipeiko) is represented by its best admitted member: the
    /// highest ev, then the widest acceptance, then the first in
    /// [`Yaku`] order. Admission and selection repeat until they
    /// agree, since a goal left out can no longer take a reading
    /// from another.
    pub fn ranked(&self, policy: &Policy) -> Ranked<'_> {
        let skip = self.skips(policy);
        // The bar depends only on the hand as it stands, which
        // gives nothing up to another goal, and selection only
        // ever lowers a yaku goal's worth. So a goal already
        // under the bar before selection never clears it, and is
        // not worth comparing with anything.
        let bar = match self.plain() {
            Some(entry) if policy.bar => {
                let mut readings = Vec::new();
                expand(entry, &mut readings);
                let plain = Candidate {
                    goal: entry.goal,
                    plans: Some(entry),
                    shapes: readings.iter().map(row_shapes).collect(),
                    distances: readings.iter().map(Reading::distance).collect(),
                    readings,
                };
                let kept = select(std::slice::from_ref(&plain), &[true], policy.furiten);
                reading_bar(kept[0].readings.iter().map(|r| (entry.goal, r)))
            }
            _ => f64::NEG_INFINITY,
        }
        .max(policy.least_ev);
        let horizon = self.goals.tree.draws.horizon;
        let mut dropped: Vec<(&Goal, Verdict)> = Vec::new();
        let mut hopeless = |goal: &'a Goal, price: Price| {
            let under = goal.yaku.is_some() && !goal.forced && price.ev < bar;
            if under && price.ev < policy.least_ev {
                dropped.push((goal, Verdict::of(goal, &price, horizon)));
            }
            under
        };
        // A reading owing more tiles than there are draws left
        // cannot finish, so it is not on offer either; the hand as
        // it stands still lists its own, to show its shape, and a
        // goal asked for is shown whatever it costs.
        let finishes = |goal: &Goal, r: &Reading<'_>| {
            goal.yaku.is_none() || goal.forced || r.distance() <= u16::from(horizon)
        };
        let mut candidates: Vec<Candidate<'_>> = Vec::new();
        for entry in &self.plans {
            let price = combined_price(entry.exact.iter().filter_map(|e| e.price.as_ref()));
            if skip(entry.goal) || hopeless(entry.goal, price) {
                continue;
            }
            let mut readings = Vec::new();
            expand(entry, &mut readings);
            readings.retain(|r| finishes(entry.goal, r));
            candidates.push(Candidate {
                goal: entry.goal,
                plans: Some(entry),
                shapes: readings.iter().map(row_shapes).collect(),
                distances: readings.iter().map(Reading::distance).collect(),
                readings,
            });
        }
        for (goal, priced) in &self.arrangements {
            if skip(goal) || hopeless(goal, combined_price(priced.iter().map(|r| &r.price))) {
                continue;
            }
            let readings: Vec<Reading<'_>> = priced
                .iter()
                .map(|reading| Reading::Blocks {
                    goal,
                    reading,
                    price: reading.price.clone(),
                })
                .filter(|r| finishes(goal, r))
                .collect();
            candidates.push(Candidate {
                goal,
                plans: None,
                shapes: readings.iter().map(row_shapes).collect(),
                distances: readings.iter().map(Reading::distance).collect(),
                readings,
            });
        }
        for &(goal, reading, ref price) in &self.forms {
            if skip(goal) || hopeless(goal, price.clone()) {
                continue;
            }
            let readings: Vec<Reading<'_>> = std::iter::once(Reading::Form {
                goal,
                reading,
                price: price.clone(),
            })
            .filter(|r| finishes(goal, r))
            .collect();
            candidates.push(Candidate {
                goal,
                plans: None,
                shapes: readings.iter().map(row_shapes).collect(),
                distances: readings.iter().map(Reading::distance).collect(),
                readings,
            });
        }

        let mut admitted = vec![true; candidates.len()];
        let kept = loop {
            let kept = select(&candidates, &admitted, policy.furiten);
            let next = admit(&candidates, &kept, &admitted, policy);
            if next == admitted {
                break kept;
            }
            admitted = next;
        };

        let mut truncated = false;
        let mut goals: Vec<RankedGoal<'_>> = Vec::new();
        for ((candidate, selected), &admit) in candidates.iter().zip(kept).zip(&admitted) {
            if !admit {
                continue;
            }
            let Selected {
                mut readings,
                restated,
            } = selected;
            sort_best_first(&mut readings);
            let price = combined_price(readings.iter().map(Reading::price));
            // The cap decides only what is listed: what it cuts
            // is still the goal's, and is summed on one line.
            let (mut shown, mut hidden): (Vec<Reading<'_>>, Vec<Reading<'_>>) =
                readings.into_iter().partition(Reading::shown);
            if let Some(cap) = policy.per_goal_cap
                && shown.len() > cap
            {
                hidden.splice(0..0, shown.drain(cap..));
                sort_best_first(&mut hidden);
            }
            truncated |= !hidden.is_empty();
            goals.push(RankedGoal {
                goal: candidate.goal,
                plans: candidate.plans,
                truncated: (!hidden.is_empty()).then(|| Truncated {
                    price: combined_price(hidden.iter().map(Reading::price)),
                    hidden,
                }),
                readings: shown,
                verdict: (candidate.goal.yaku.is_none() && price.ev < policy.least_ev)
                    .then(|| Verdict::of(candidate.goal, &price, horizon)),
                price,
                restated,
                incomplete: candidate.goal.arrangements.incomplete,
            });
        }
        // A goal past the distance the odds are scored to has an
        // ev of zero that is a floor rather than a measurement,
        // so it cannot be ranked against one that was measured:
        // it sorts below every one of them.
        goals.sort_by(|a, b| {
            a.price
                .floored
                .cmp(&b.price.floored)
                .then_with(|| b.ev().total_cmp(&a.ev()))
        });
        let hand_ev = goals
            .iter()
            .find(|g| g.goal.yaku.is_none())
            .map_or(0., RankedGoal::ev);
        Ranked {
            goals,
            hand_ev,
            truncated,
            dropped,
        }
    }

    /// Which goals `policy` drops as already answered by the
    /// hand or by another goal.
    fn skips(&self, policy: &Policy) -> impl Fn(&Goal) -> bool + '_ {
        let landed = certain_yaku(self.plain());
        let supersede = policy.supersede;
        move |goal: &Goal| {
            !goal.forced
                && supersede
                && goal
                    .yaku
                    .is_some_and(|y| suppressed(&self.goals.goals, &landed, y, goal.distance))
        }
    }
}

/// Readings best first, every one whose odds are a floor after
/// every one that was measured.
fn sort_best_first(readings: &mut [Reading<'_>]) {
    readings.sort_by(|a, b| {
        a.floored()
            .cmp(&b.floored())
            .then_with(|| b.ev().total_cmp(&a.ev()))
    });
}

/// What one candidate keeps under the dominance rule.
struct Selected<'a> {
    readings: Vec<Reading<'a>>,
    /// Whether a reading of it was the same line as another
    /// goal's, and left to that goal.
    restated: bool,
}

/// The readings each admitted candidate keeps under the
/// dominance rule; see [`Valued::ranked`]. A candidate not admitted keeps
/// nothing and takes nothing from anyone.
fn select<'a>(candidates: &[Candidate<'a>], admitted: &[bool], furiten: bool) -> Vec<Selected<'a>> {
    // Within each goal: widest first, then nearest, so a reading
    // only ever folds into one that is itself kept, and chains
    // end at the dominant reading in one step.
    let mut kept: Vec<Vec<usize>> = Vec::with_capacity(candidates.len());
    let mut folded: Vec<Vec<Vec<usize>>> = Vec::with_capacity(candidates.len());
    for (c, &admit) in candidates.iter().zip(admitted) {
        let mut mine: Vec<usize> = Vec::new();
        let mut into: Vec<Vec<usize>> = Vec::new();
        if admit {
            let mut order: Vec<usize> = (0..c.readings.len()).collect();
            order.sort_by(|&a, &b| {
                c.shapes[b][0]
                    .1
                    .len()
                    .cmp(&c.shapes[a][0].1.len())
                    .then(c.distances[a].cmp(&c.distances[b]))
                    .then_with(|| c.readings[b].ev().total_cmp(&c.readings[a].ev()))
                    .then(a.cmp(&b))
            });
            // Only readings keeping the same tiles are compared,
            // so they are bucketed by them: the hand as it stands
            // can have thousands of readings.
            let mut by_tiles: HashMap<&[u8; 34], Vec<usize>> = HashMap::new();
            let narrows = furiten && !c.goal.forced;
            for i in order {
                let wider = c.shapes[i].iter().find_map(|(tiles, acc)| {
                    by_tiles.get(tiles)?.iter().copied().find(|&slot| {
                        let j = mine[slot];
                        c.shapes[j].iter().any(|(other, other_acc)| {
                            other == tiles
                                && dominance((c.distances[j], other_acc), (c.distances[i], acc))
                                    .is_some_and(|same| narrows || same)
                        })
                    })
                });
                match wider {
                    Some(slot) => into[slot].push(i),
                    None => {
                        for (tiles, _) in &c.shapes[i] {
                            by_tiles.entry(tiles).or_default().push(mine.len());
                        }
                        mine.push(i);
                        into.push(Vec::new());
                    }
                }
            }
        }
        kept.push(mine);
        folded.push(into);
    }

    // Between goals: drop without passing anything on.
    let mut by_tiles: HashMap<&[u8; 34], Vec<(usize, usize)>> = HashMap::new();
    for (cj, mine) in kept.iter().enumerate() {
        for &j in mine {
            for (tiles, _) in &candidates[cj].shapes[j] {
                by_tiles.entry(tiles).or_default().push((cj, j));
            }
        }
    }
    let mut res = Vec::with_capacity(candidates.len());
    for (ci, c) in candidates.iter().enumerate() {
        let mut out = Vec::new();
        let mut restated = false;
        for (slot, &i) in kept[ci].iter().enumerate() {
            // Dominated by another goal's reading, or the same
            // line as the reading of a goal that comes first.
            let mut narrower = false;
            let mut same = false;
            if c.goal.yaku.is_some() {
                for (tiles, acc) in &c.shapes[i] {
                    for &(cj, j) in by_tiles.get(tiles).into_iter().flatten() {
                        if cj == ci {
                            continue;
                        }
                        let other = &candidates[cj];
                        for (_, other_acc) in other.shapes[j].iter().filter(|(o, _)| o == tiles) {
                            match dominance((other.distances[j], other_acc), (c.distances[i], acc))
                            {
                                Some(false) => narrower |= furiten && !c.goal.forced,
                                Some(true) => {
                                    same |= (other.precedence(), cj) < (c.precedence(), ci);
                                }
                                None => {}
                            }
                        }
                    }
                }
            }
            restated |= same;
            if narrower || same {
                continue;
            }
            let mut reading = c.readings[i].clone();
            let merged = &folded[ci][slot];
            if !merged.is_empty() {
                let price = combined_price(
                    std::iter::once(c.readings[i].price())
                        .chain(merged.iter().map(|&m| c.readings[m].price())),
                );
                *reading.price_mut() = price;
            }
            out.push(reading);
        }
        res.push(Selected {
            readings: out,
            restated,
        });
    }
    res
}

/// Whether acceptance `wide` takes every tile `narrow` does.
fn covers(wide: &[u8], narrow: &[u8]) -> bool {
    narrow.iter().all(|t| wide.contains(t))
}

/// Whether a reading at `wide`'s distance and acceptance
/// dominates one at `narrow`'s, both keeping the same tiles: no
/// further away, and accepting every tile it does. `Some(true)`
/// when they tie on both counts — one line, not two — and
/// `Some(false)` when `wide` is strictly the better.
fn dominance(wide: (u16, &[u8]), narrow: (u16, &[u8])) -> Option<bool> {
    (wide.0 <= narrow.0 && covers(wide.1, narrow.1))
        .then_some(wide.0 == narrow.0 && wide.1.len() == narrow.1.len())
}

/// Which candidates `policy` admits given what each keeps.
fn admit(
    candidates: &[Candidate<'_>],
    kept: &[Selected<'_>],
    admitted: &[bool],
    policy: &Policy,
) -> Vec<bool> {
    let ev = |ci: usize| kept[ci].readings.iter().map(Reading::ev).sum::<f64>();
    let bar = if policy.bar {
        reading_bar(
            candidates
                .iter()
                .zip(kept)
                .filter(|(c, _)| c.goal.yaku.is_none())
                .flat_map(|(c, k)| k.readings.iter().map(move |r| (c.goal, r))),
        )
    } else {
        f64::NEG_INFINITY
    }
    .max(policy.least_ev);
    let mut next: Vec<bool> = candidates
        .iter()
        .enumerate()
        .map(|(ci, c)| {
            admitted[ci]
                && (c.goal.yaku.is_none()
                    || c.goal.forced
                    || (!kept[ci].readings.is_empty() && ev(ci) >= bar))
        })
        .collect();
    // One member per family: the best, then the widest, then
    // the first. Members asked for by name are each shown.
    let acceptance = |ci: usize| -> u16 {
        let mut tiles: Vec<u8> = kept[ci]
            .readings
            .iter()
            .flat_map(|r| r.acceptance().0)
            .collect();
        tiles.sort_unstable();
        tiles.dedup();
        tiles
            .iter()
            .map(|&t| u16::from(candidates[ci].goal.live[t as usize]))
            .sum()
    };
    for ci in 0..candidates.len() {
        let goal = candidates[ci].goal;
        let (Some(yaku), true, false) = (goal.yaku, next[ci], goal.forced) else {
            continue;
        };
        let Some(family) = yaku.family() else {
            continue;
        };
        let better = (0..candidates.len()).any(|cj| {
            let other = candidates[cj].goal;
            cj != ci
                && next[cj]
                && !other.forced
                && other.yaku.and_then(Yaku::family) == Some(family)
                && family_order(
                    (ev(cj), acceptance(cj), other.yaku),
                    (ev(ci), acceptance(ci), goal.yaku),
                )
                .is_lt()
        });
        if better {
            next[ci] = false;
        }
    }
    next
}

/// Which of two family members represents the family: the higher
/// ev (compared rounded, so float noise between members that
/// really tie cannot decide it), then the wider acceptance, then
/// the first in [`Yaku`] order. `Less` means `a` wins.
pub(super) fn family_order(
    a: (f64, u16, Option<Yaku>),
    b: (f64, u16, Option<Yaku>),
) -> std::cmp::Ordering {
    let key = |ev: f64| (ev * 1e6).round();
    key(b.0)
        .total_cmp(&key(a.0))
        .then(b.1.cmp(&a.1))
        .then(a.2.cmp(&b.2))
}

/// Every goal with a tree, scored and priced. A goal whose
/// constraint is on block shape has none and is absent here.
fn scored_goals<'a>(
    goals: &'a Goals,
    t: TreeOpts,
    valuers: &Rc<RefCell<Valuers>>,
) -> Vec<GoalPlans<'a>> {
    goals
        .goals
        .iter()
        .filter_map(|goal| {
            let root = goal.root.as_ref()?;
            let tree = t.with_live(goal.live);
            let price = PriceCtx::root(
                goals.pricing(goal),
                &goal.committed,
                &t.draws.live,
                Rc::clone(valuers),
            );
            let views = t.goal_views(root);
            let outside = Outside::held(&goal.committed, &t.draws.live);
            let (per_view, exact) = scored_plans(&views, &root.goals, tree, &outside, Some(&price));
            Some(GoalPlans {
                goal,
                tree,
                price,
                outside,
                views,
                per_view,
                exact,
            })
        })
        .collect()
}

/// The hand as it stands is the bar: a goal that throws tiles
/// away has to compete with what not throwing them already
/// offers.
///
/// The *weakest* plain reading at the best shanten is the line
/// to beat, not the best one. A goal two or three draws further
/// out can never match the best reading's ev — odds fall away
/// far faster than points climb — so a bar set there admits
/// nothing but goals the hand is already on, and the
/// expensive-but-distant line the reader most wants told about
/// is exactly what it hides. Readings past the best shanten are
/// excluded so a single stray one cannot drop the bar to the
/// floor, and so are readings that pay nothing — an open hand
/// with no yaku, or one that cannot finish in the draws left —
/// since a line that cannot win is not on offer. With none left
/// the bar is zero, and [`Policy::least_ev`] is what holds.
fn reading_bar<'a, 'b: 'a>(plain: impl Iterator<Item = (&'a Goal, &'a Reading<'b>)>) -> f64 {
    let floor = plain
        .filter(|(goal, r)| r.distance() == u16::from(goal.distance) && r.ev() > 0.)
        .map(|(_, r)| r.ev())
        .fold(f64::INFINITY, f64::min);
    if floor.is_finite() { floor } else { 0. }
}

/// One goal's readings, as rows.
fn expand<'a>(entry: &'a GoalPlans<'a>, rows: &mut Vec<Reading<'a>>) {
    for e in &entry.exact {
        if let Some(price) = e.price.as_ref() {
            rows.push(Reading::Plan {
                goal: entry.goal,
                entry,
                nodes: &entry.views[e.view].nodes,
                plan: &entry.per_view[e.view][e.plan],
                price: price.clone(),
            });
        }
    }
}

/// What aiming at a goal is worth: its readings together.
///
/// This is what a goal is admitted on, rather than its best
/// reading alone. A goal's odds are divided between the ways it
/// can resolve, so a goal with fifteen readings is judged on a
/// fifteenth of itself if only its widest counts, while a goal
/// with one is judged whole — and the flush that splits every
/// which way is exactly the distant, expensive line the list is
/// meant to volunteer.
fn goal_ev(entry: &GoalPlans<'_>) -> f64 {
    entry
        .exact
        .iter()
        .filter_map(|e| e.price.as_ref())
        .map(|p| p.ev)
        .sum()
}

/// The yaku the hand as it stands is *certain* to land on some
/// reading.
///
/// Such a yaku is not a goal to steer toward — it is an
/// outcome, already written in that reading's credits, and a
/// line of its own would quote the same hand twice at two
/// different prices. One the hand lands only sometimes is a
/// different matter: the reading above takes whatever arrives,
/// and the goal below is the line that holds out for it. Both
/// are real, and the pair of them is the choice.
///
/// Only a reading with odds to divide says anything here. One
/// with none — too far out to measure, or out of draws — is never
/// split, so its one outcome is every yaku it could reach rather
/// than the share it lands, and taking that for certainty hid
/// goals the list then named nowhere.
fn certain_yaku(plain: Option<&GoalPlans<'_>>) -> Vec<Yaku> {
    plain.map_or_else(Vec::new, |entry| {
        entry
            .exact
            .iter()
            .filter_map(|e| e.price.as_ref())
            .filter(|price| price.odds > 0.)
            .flat_map(|price| {
                price
                    .outcomes
                    .iter()
                    .filter(|o| o.share > 0.99)
                    .flat_map(|o| o.yaku.iter().copied())
            })
            .collect()
    })
}

/// Whether a goal the list would otherwise offer is already
/// answered by one of these.
///
/// Junchan and chanta are the same line on a hand that reaches
/// both at the same price, and the one that pays more is the
/// one to show. A superseding yaku that costs *more* supersedes
/// nothing in practice — chinitsu five draws out is no reason
/// to stop offering honitsu at three.
fn suppressed(goals: &[Goal], landed: &[Yaku], yaku: Yaku, distance: u8) -> bool {
    let shown = landed.contains(&yaku) || landed.iter().any(|l| l.supersedes(yaku));
    let implied = goals.iter().any(|g| {
        g.yaku
            .is_some_and(|other| other.supersedes(yaku) && g.distance <= distance)
    });
    shown || implied
}

/// What one reading keeps and what it is waiting for.
type Shape = ([u8; 34], Vec<u8>);

/// What one reading keeps and what it is waiting for, once for
/// each way of reading its classes.
///
/// The row's cells, not the plan's raw ones: a committed group
/// that resolves to a single plan is spliced into the row, and
/// what that plan cuts is cut. Counting the group whole kept
/// tiles the row visibly discards, and two rows holding the
/// same thirteen tiles then looked like different hands.
///
/// A [`Node::Class`] cell keeps only as many of its members as
/// its share has blocks, and stands for every choice of which
/// ([`member_choices`]): rows the tree would have listed apart
/// had it not folded them. Each choice is a shape of its own, keeping its members
/// and accepting what the plan accepts less what only the
/// members it passes would (no other cell reaches a member's
/// tiles), so the rows are compared just as unfolded ones are.
fn plan_shapes(nodes: &[Node], plan: &Plan, goal: &Goal, t: TreeOpts) -> Vec<Shape> {
    let mut shapes: Vec<Shape> = vec![([0; 34], plan.acceptance.clone())];
    for cell in flatten_plan_cells(nodes, plan, t) {
        if cell.share == (0, 0) {
            continue;
        }
        let members = match cell.node {
            Node::Class(members) if usize::from(cell.share.0 + cell.share.1) < members.len() => {
                members
            }
            node => {
                for (kept, _) in &mut shapes {
                    for (k, c) in kept.iter_mut().zip(node.counts().iter()) {
                        *k += c;
                    }
                }
                continue;
            }
        };
        // Which members a choice keeps is all a shape sees, so
        // choices handing the same members different blocks are
        // one shape.
        let mut choices: Vec<Vec<bool>> = member_choices(members, cell.share, cell.dist)
            .into_iter()
            .map(|choice| choice.into_iter().map(|s| s != (0, 0)).collect())
            .collect();
        choices.sort_unstable();
        choices.dedup();
        shapes = choices
            .iter()
            .flat_map(|chosen| {
                shapes.iter().map(move |(kept, acc)| {
                    let mut kept = *kept;
                    let mut acc = acc.clone();
                    for (&m, &keeps) in members.iter().zip(chosen) {
                        if keeps {
                            kept[m as usize] += 1;
                        } else {
                            let passed = reach(m);
                            acc.retain(|a| !passed.contains(a));
                        }
                    }
                    (kept, acc)
                })
            })
            .collect();
    }
    for (kept, acc) in &mut shapes {
        for block in &goal.committed {
            for (k, h) in kept.iter_mut().zip(block.held.iter()) {
                *k += h;
            }
            for tile in 0..34_u8 {
                let at = tile as usize;
                if block.want[at] > block.held[at] && !acc.contains(&tile) {
                    acc.push(tile);
                }
            }
        }
        acc.sort_unstable();
    }
    shapes
}

/// What a row keeps and what it is waiting for; see
/// [`plan_shapes`].
///
/// A goal that holds blocks out of its tree keeps their tiles
/// and wants what they still want, both of which the plan alone
/// knows nothing about — and a row compared on the tree alone
/// looks like a different line from one that reads the same
/// thirteen tiles without holding anything back.
fn row_shapes(row: &Reading<'_>) -> Vec<Shape> {
    match row {
        Reading::Plan {
            nodes,
            plan,
            goal,
            entry,
            ..
        } => plan_shapes(nodes, plan, goal, entry.tree),
        Reading::Blocks { reading, .. } => {
            let mut kept = [0_u8; 34];
            for block in &reading.merged[0].blocks {
                for (k, h) in kept.iter_mut().zip(block.held.iter()) {
                    *k += h;
                }
            }
            vec![(kept, reading.acceptance(&[4; 34]).0)]
        }
        Reading::Form { reading, .. } => reading.shapes(),
    }
}

#[cfg(test)]
mod tests {
    use super::dominance;

    #[test]
    fn a_reading_is_dominated_only_by_one_no_further_away() {
        let wide: &[u8] = &[1, 2, 3];
        let narrow: &[u8] = &[2];
        assert_eq!(dominance((2, wide), (2, narrow)), Some(false));
        assert_eq!(dominance((2, wide), (3, wide)), Some(false));
        assert_eq!(dominance((2, wide), (2, wide)), Some(true));
        // Wider but further off: the narrow reading is the faster
        // line, and nothing dominates it.
        assert_eq!(dominance((3, wide), (2, narrow)), None);
        assert_eq!(dominance((2, narrow), (2, wide)), None);
    }
}
