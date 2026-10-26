//! The reading list: every way to read a hand, priced, and the
//! policy that decides which of them are worth offering.
//!
//! [`Goals::value`] scores every goal's plans; [`Valued::ranked`]
//! then admits goals against the hand as it stands, drops the
//! readings a player could not actually declare, and orders the
//! rest best first. The admission rules are a [`Policy`], kept
//! apart from the pricing so a client can apply its own.

use super::arrangements::{BlockReading, priced_arrangements};
use super::goals::{Goal, Goals};
use super::plans::{PriceCtx, ScoredPlan, plan_distance, scored_plans};
use super::price::{Price, Valuers, combined_price};
use crate::algo::plan_view::{TreeOpts, flatten_plan_cells};
use crate::algo::structure::{Node, Plan, View};
use crate::algo::yaku::Yaku;
use std::cell::RefCell;
use std::rc::Rc;

/// One reading of the whole hand, with its price. A goal that
/// has nothing worth showing is left out of the list rather than
/// summarised in it.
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
        price: &'a Price,
    },
    /// One reading of a block-constrained yaku: cells like any
    /// other reading's, and nothing below it.
    Blocks {
        goal: &'a Goal,
        reading: &'a BlockReading<'a>,
    },
    /// A goal that throws tiles away, as one reading: what it
    /// cuts, the blocks it holds back, and everything left as a
    /// single group committed to the share the goal wants of it.
    /// Its own readings are that group's plans, one level down,
    /// and `price` is theirs together.
    Reduced {
        goal: &'a Goal,
        entry: &'a GoalPlans<'a>,
        price: Price,
    },
}

impl Reading<'_> {
    pub const fn goal(&self) -> &Goal {
        match self {
            Self::Plan { goal, .. } | Self::Blocks { goal, .. } | Self::Reduced { goal, .. } => {
                goal
            }
        }
    }

    pub const fn price(&self) -> &Price {
        match self {
            Self::Plan { price, .. } => price,
            Self::Blocks { reading, .. } => &reading.price,
            Self::Reduced { price, .. } => price,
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
            Self::Reduced { goal, .. } => goal.distance.into(),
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
            Self::Blocks { goal, reading } => reading.acceptance(&goal.live),
            Self::Reduced { goal, entry, .. } => {
                let root = goal.root.as_ref().expect("a reduced reading has a tree");
                entry
                    .price
                    .acceptance(&root.stats.acceptance, root.stats.acceptance_count)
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
/// [`Situation::yaku`](super::Situation::yaku) bypass every
/// rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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
    /// Drop a reading that holds the same tiles as another while
    /// accepting only some of what it accepts — you cannot narrow
    /// your own wait, because passing your winning tile is
    /// furiten — and a goal's reading that merely restates a
    /// reading of the hand as it stands.
    pub furiten: bool,
    /// At most this many readings of any one goal, the best
    /// kept. `None` keeps every one; the readings of the hand as
    /// it stands are the choice in front of you, and are capped
    /// only if this says so.
    pub per_goal_cap: Option<usize>,
}

impl Default for Policy {
    fn default() -> Self {
        Self {
            bar: true,
            supersede: true,
            furiten: true,
            per_goal_cap: None,
        }
    }
}

/// The reading list, best first.
#[derive(Debug, Clone)]
pub struct Ranked<'a> {
    /// Ordered by expected value, with every reading whose odds
    /// are a floor after every reading that was measured.
    pub readings: Vec<Reading<'a>>,
    /// What the readings of the hand as it stands are worth
    /// together, before any cap: the plain goal's readings that
    /// survive the furiten rule sum to it.
    pub hand_ev: f64,
    /// Whether [`Policy::per_goal_cap`] dropped any reading.
    pub truncated: bool,
}

/// One yaku goal the list would offer, as a whole rather than as
/// readings.
#[derive(Debug, Clone)]
pub struct RankedGoal<'a> {
    pub goal: &'a Goal,
    /// Its scored tree, for a goal that has one.
    pub plans: Option<&'a GoalPlans<'a>>,
    /// Its readings, for a block-constrained yaku with no tree.
    pub readings: &'a [BlockReading<'a>],
    /// What aiming at it is worth: its readings together.
    pub ev: f64,
    /// Its readings' prices combined, if it has any readings.
    pub price: Option<Price>,
}

/// The goals the list would offer, best first.
#[derive(Debug, Clone)]
pub struct RankedGoals<'a> {
    /// Ordered by expected value, with every goal whose odds are
    /// a floor after every goal that was measured.
    pub goals: Vec<RankedGoal<'a>>,
    /// As [`Ranked::hand_ev`].
    pub hand_ev: f64,
}

/// Every goal of a hand, scored and priced; see [`Goals::value`].
#[derive(Debug, Clone)]
pub struct Valued<'a> {
    goals: &'a Goals,
    /// Every goal with a tree, scored, in goal order.
    plans: Vec<GoalPlans<'a>>,
    /// Every goal without one, with its arrangements priced.
    arrangements: Vec<(&'a Goal, Vec<BlockReading<'a>>)>,
}

impl Goals {
    /// Scores and prices every goal's readings.
    pub fn value(&self) -> Valued<'_> {
        let valuers = Rc::new(RefCell::new(Valuers::default()));
        let arrangements = self
            .goals
            .iter()
            .filter(|g| g.root.is_none())
            .map(|g| {
                let pricing = self.pricing(g);
                let mut valuers = valuers.borrow_mut();
                let priced =
                    priced_arrangements(&g.arrangements, pricing, self.tree.draws, &mut valuers);
                (g, priced)
            })
            .collect();
        Valued {
            goals: self,
            plans: scored_goals(self, self.tree, &valuers),
            arrangements,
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

    /// Every reading `policy` admits, best first.
    pub fn ranked(&self, policy: &Policy) -> Ranked<'_> {
        let mut readings = self.reading_rows(policy);
        let hand_ev = hand_ev(&readings);
        // A reading past the distance the odds are scored to has
        // an ev of zero that is a floor rather than a
        // measurement, so it cannot be ranked against a reading
        // that was measured: it sorts below every one of them.
        readings.sort_by(|a, b| {
            a.floored()
                .cmp(&b.floored())
                .then_with(|| b.ev().total_cmp(&a.ev()))
        });
        let mut truncated = false;
        if let Some(cap) = policy.per_goal_cap {
            let mut shown: Vec<(*const Goal, usize)> = Vec::new();
            readings.retain(|r| {
                let goal: *const Goal = r.goal();
                let count = match shown.iter().position(|&(g, _)| g == goal) {
                    Some(at) => &mut shown[at].1,
                    None => {
                        shown.push((goal, 0));
                        &mut shown.last_mut().expect("just pushed").1
                    }
                };
                *count += 1;
                truncated |= *count > cap;
                *count <= cap
            });
        }
        Ranked {
            readings,
            hand_ev,
            truncated,
        }
    }

    /// Every yaku goal `policy` admits, each as a whole, best
    /// first: the same goals [`Valued::ranked`] offers readings
    /// of, for a view that shows goals rather than readings.
    pub fn ranked_goals(&self, policy: &Policy) -> RankedGoals<'_> {
        let t = self.goals.tree;
        let plain = self.plain();
        let bar = self.bar(policy);
        let skip = self.skips(policy);

        let mut ranked: Vec<RankedGoal<'_>> = Vec::new();
        for entry in &self.plans {
            let goal = entry.goal;
            if goal.yaku.is_none() || skip(goal) {
                continue;
            }
            // The goal view has no readings to compare, so it asks
            // the furiten question of the goal as a whole.
            if !goal.forced
                && (goal_ev(entry) < bar || (policy.furiten && !declinable(entry, plain, t)))
            {
                continue;
            }
            let prices: Vec<&Price> = entry
                .exact
                .iter()
                .filter_map(|e| e.price.as_ref())
                .collect();
            ranked.push(RankedGoal {
                goal,
                plans: Some(entry),
                readings: &[],
                ev: goal_ev(entry),
                price: (!prices.is_empty()).then(|| combined_price(prices.into_iter())),
            });
        }
        for (goal, priced) in &self.arrangements {
            if skip(goal) {
                continue;
            }
            let ev: f64 = priced.iter().map(|r| r.price.ev).sum();
            if !goal.forced && ev < bar {
                continue;
            }
            ranked.push(RankedGoal {
                goal,
                plans: None,
                readings: priced,
                ev,
                price: (!priced.is_empty())
                    .then(|| combined_price(priced.iter().map(|r| &r.price))),
            });
        }
        // Best first, and a goal whose odds are a floor rather
        // than a measurement below every goal that was scored.
        let horizon = t.draws.horizon;
        ranked.sort_by(|a, b| {
            let floored = |r: &RankedGoal<'_>| r.goal.floored(horizon);
            floored(a)
                .cmp(&floored(b))
                .then_with(|| b.ev.total_cmp(&a.ev))
        });
        RankedGoals {
            goals: ranked,
            hand_ev: hand_ev(&self.reading_rows(policy)),
        }
    }

    /// The ev a yaku goal must reach to be admitted.
    fn bar(&self, policy: &Policy) -> f64 {
        if policy.bar {
            reading_bar(self.plain())
        } else {
            f64::NEG_INFINITY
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

    /// The readings of the list, before ordering: the readings of
    /// the hand as it stands, then every goal `policy` admits,
    /// with the undeclinable ones dropped.
    fn reading_rows(&self, policy: &Policy) -> Vec<Reading<'_>> {
        let plain = self.plain();
        let bar = self.bar(policy);
        let skip = self.skips(policy);

        let mut rows: Vec<Reading<'_>> = Vec::new();
        if let Some(entry) = plain {
            expand(entry, &mut rows);
        }
        for entry in &self.plans {
            let goal = entry.goal;
            if goal.yaku.is_none() || skip(goal) {
                continue;
            }
            // A goal is shown as its readings or not at all: a
            // summary line is not a reading, and one standing
            // among readings invites every comparison it cannot
            // honour.
            if goal.forced || goal_ev(entry) >= bar {
                rows.push(Reading::Reduced {
                    goal,
                    entry,
                    price: combined_price(entry.exact.iter().filter_map(|e| e.price.as_ref())),
                });
            }
        }
        // A yaku with no tree has arrangements instead, and the
        // same rule decides whether they are shown: on what
        // aiming at it is worth, its readings together.
        for (goal, priced) in &self.arrangements {
            if skip(goal) {
                continue;
            }
            let total: f64 = priced.iter().map(|r| r.price.ev).sum();
            if goal.forced || total >= bar {
                for reading in priced {
                    rows.push(Reading::Blocks { goal, reading });
                }
            }
        }
        if policy.furiten {
            drop_undeclinable(&mut rows, self.goals.tree);
        }
        rows
    }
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
            let (per_view, exact) = scored_plans(&views, &root.goals, tree, Some(&price));
            Some(GoalPlans {
                goal,
                tree,
                price,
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
/// floor.
fn reading_bar(plain: Option<&GoalPlans<'_>>) -> f64 {
    plain.map_or(0., |g| {
        let floor = g
            .exact
            .iter()
            .filter(|e| plan_distance(&g.per_view[e.view][e.plan]) == g.goal.distance)
            .filter_map(|e| e.price.as_ref())
            .map(|p| p.ev)
            .fold(f64::INFINITY, f64::min);
        if floor.is_finite() { floor } else { 0. }
    })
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
                price,
            });
        }
    }
}

/// Whether any reading of this goal is a line you could
/// actually declare, given what the hand as it stands already
/// offers.
///
/// A reading holding the same tiles as another while accepting
/// fewer of them is not a choice — passing your own winning
/// tile is furiten — and a goal all of whose readings are that
/// is not a goal, however much it pays. The plan list learns
/// this by comparing its rows; the shape tree has no rows to
/// compare, so it asks the same question here rather than
/// offering a goal the other view refuses.
fn declinable(entry: &GoalPlans<'_>, plain: Option<&GoalPlans<'_>>, t: TreeOpts) -> bool {
    let Some(plain) = plain else { return true };
    let mut rows: Vec<Reading<'_>> = Vec::new();
    expand(plain, &mut rows);
    let base = rows.len();
    expand(entry, &mut rows);
    if rows.len() == base {
        return false;
    }
    drop_undeclinable(&mut rows, t);
    rows.iter()
        .any(|row| matches!(row, Reading::Plan { goal, .. } if std::ptr::eq(*goal, entry.goal)))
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
fn certain_yaku(plain: Option<&GoalPlans<'_>>) -> Vec<Yaku> {
    plain.map_or_else(Vec::new, |entry| {
        entry
            .exact
            .iter()
            .filter_map(|e| e.price.as_ref())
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

/// What the readings of the hand as it stands that the list
/// actually shows are worth together: the figure in the header.
/// Summed over the rows that survive [`drop_undeclinable`], so
/// a reading the list drops as unplayable does not count toward
/// a total the listed ones are said to add up to.
fn hand_ev(rows: &[Reading<'_>]) -> f64 {
    rows.iter()
        .filter(|row| matches!(row, Reading::Plan { goal, .. } if goal.yaku.is_none()))
        .map(Reading::ev)
        .sum()
}

/// What one reading keeps and what it is waiting for.
///
/// The row's cells, not the plan's raw ones: a committed group
/// that resolves to a single plan is spliced into the row, and
/// what that plan cuts is cut. Counting the group whole kept
/// tiles the row visibly discards, and two rows holding the
/// same thirteen tiles then looked like different hands.
fn plan_shape(nodes: &[Node], plan: &Plan, goal: &Goal, t: TreeOpts) -> ([u8; 34], Vec<u8>) {
    let mut kept = [0_u8; 34];
    for cell in flatten_plan_cells(nodes, plan, t) {
        if cell.share != (0, 0) {
            for (k, c) in kept.iter_mut().zip(cell.node.counts().iter()) {
                *k += c;
            }
        }
    }
    let mut acc = plan.acceptance.clone();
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
    (kept, acc)
}

/// What a row keeps and what it is waiting for.
///
/// A goal that holds blocks out of its tree keeps their tiles
/// and wants what they still want, both of which the plan alone
/// knows nothing about — and a row compared on the tree alone
/// looks like a different line from one that reads the same
/// thirteen tiles without holding anything back.
fn row_shape(row: &Reading<'_>, t: TreeOpts) -> Option<([u8; 34], Vec<u8>)> {
    match row {
        Reading::Plan {
            nodes, plan, goal, ..
        } => Some(plan_shape(nodes, plan, goal, t)),
        // A goal stands or falls on the best reading it has: if
        // that is a reading the hand as it stands already
        // offers, aiming at the goal adds nothing to aim at.
        Reading::Reduced { goal, entry, .. } => {
            let scored = entry.exact.first()?;
            Some(plan_shape(
                &entry.views[scored.view].nodes,
                &entry.per_view[scored.view][scored.plan],
                goal,
                entry.tree,
            ))
        }
        Reading::Blocks { reading, .. } => {
            let mut kept = [0_u8; 34];
            for block in &reading.merged[0].blocks {
                for (k, h) in kept.iter_mut().zip(block.held.iter()) {
                    *k += h;
                }
            }
            Some((kept, reading.acceptance(&[4; 34]).0))
        }
    }
}

/// Drop readings that hold the same tiles as another and accept
/// only some of what it accepts, and readings that are simply
/// the same line said twice.
///
/// A narrower row is not a line you can play. Narrowing a wait
/// means passing a tile that would have completed the hand, and
/// a hand that passes its own winning tile is furiten — so
/// "keep the same thirteen tiles but only take the 1m" is not
/// an alternative to "take the 1m or the 4m", it is the same
/// hand with a worse ending. What the narrow row was really
/// saying is that the wide one does not always pay the same,
/// and that now lives in the wide row's outcomes.
///
/// The same tiles and the *same* acceptance is not a choice at
/// all, and a yaku whose blocks the ordinary decomposition
/// happens to agree with produces one: an arrangement and a
/// plan saying the same five blocks. Then the arrangement gives
/// way, because the two are not quoting the same price. A plan
/// takes its share of the hand's own odds and an arrangement
/// its share of its goal's, so only the plans sum to the figure
/// in the header — and the plan row unfolds, which the
/// arrangement cannot.
fn drop_undeclinable(rows: &mut Vec<Reading<'_>>, t: TreeOpts) {
    let shapes: Vec<Option<([u8; 34], Vec<u8>)>> =
        rows.iter().map(|row| row_shape(row, t)).collect();
    let mut keep = vec![true; rows.len()];
    for (i, mine) in shapes.iter().enumerate() {
        let Some((kept, acc)) = mine else { continue };
        // A goal named on the command line is shown whatever it
        // costs, and that includes costing its own playability:
        // being told the line collapses into another is more use
        // than being told nothing.
        if matches!(
            rows[i],
            Reading::Plan { goal, .. } | Reading::Blocks { goal, .. } | Reading::Reduced { goal, .. }
            if goal.forced
        ) {
            continue;
        }
        // A goal's row and a block-constrained yaku's row both
        // restate a hand the plain readings may already offer;
        // a plain reading restates nothing.
        let restating = matches!(rows[i], Reading::Blocks { .. } | Reading::Reduced { .. });
        for (j, theirs) in shapes.iter().enumerate() {
            if i == j || !keep[j] {
                continue;
            }
            let Some((other_kept, other_acc)) = theirs else {
                continue;
            };
            if kept != other_kept || !acc.iter().all(|t| other_acc.contains(t)) {
                continue;
            }
            let narrower = acc.len() < other_acc.len();
            let restated = acc.len() == other_acc.len()
                && restating
                && matches!(rows[j], Reading::Plan { .. } | Reading::Reduced { .. });
            if narrower || restated {
                keep[i] = false;
                break;
            }
        }
    }
    let mut iter = keep.iter();
    rows.retain(|_| *iter.next().unwrap_or(&true));
}
