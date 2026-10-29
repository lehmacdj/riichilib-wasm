//! Scoring and pricing the plans of one group of a plan tree.

use super::price::{Outcome, Price, Pricing, Valuers, combined_price, outcomes_of, unscored};
use crate::algo::plan_view::{
    Choice, FlatCell, TreeOpts, committed_needs_expansion, flatten_plan_cells, holds_complete,
    plan_cells, row_cells,
};
use crate::algo::structure::{
    Draws, GoalShape, Node, PlainShape, PlainWithin, Plan, PlanScorer, ShapeId, ShapedCell,
    TileGroup, View,
};
use crate::algo::yaku::{Cell, ConstrainedShape, Context, PlannedBlock, Yaku};
use std::cell::RefCell;
use std::rc::Rc;

/// One part of a reading as the pricer reads it: the rows it
/// stands for (see [`FlatCell::alternatives`]). Anything but a
/// class is one row of one cell.
type Part = Vec<Choice>;

/// What it takes to price the rows of one subtree: the
/// situation, and the rest of the reading those rows are read
/// against.
///
/// A row at the root reads the whole hand, so the pricer sees
/// every block it will build. A row nested inside a committed
/// group reads one cell of a reading the rows above it have
/// already fixed, and on its own it is not a hand at all.
/// `outside` is that fixed remainder, so the pricer is handed a
/// whole hand either way, and `pricing.odds_to_divide` is the odds
/// the path down to here has already spent, so a nested ev is on
/// the same scale as a root one and the rows of a subtree sum to
/// the row above them.
#[derive(Debug, Clone)]
pub struct PriceCtx {
    pricing: Pricing,
    /// Cells of the reading that lie outside this subtree.
    outside: Vec<Part>,
    /// Copies of each tile left in the wall, unrestricted. Held
    /// apart from the tree's own live counts, which a yaku goal
    /// has already spent on the blocks it holds back: those
    /// blocks draw from the whole wall, so weighing what they
    /// still want against what is left over for the tree
    /// undercounts them.
    wall: [u8; 34],
    /// The pricing caches, shared with every context derived
    /// from the same root.
    valuers: Rc<RefCell<Valuers>>,
}

impl PriceCtx {
    /// What a whole-hand tree is read against: nothing but the
    /// blocks its goal holds back — the yakuhai triplet, an
    /// ittsu's three runs. They are part of every reading below
    /// them, so they join the cells being priced; without them
    /// the pricer would look at a yakuhai goal's tree and not
    /// find the yakuhai.
    pub(super) fn root(
        pricing: Pricing,
        held: &[PlannedBlock],
        wall: &[u8; 34],
        valuers: Rc<RefCell<Valuers>>,
    ) -> Self {
        let outside = held_cells(held)
            .into_iter()
            .map(|cell| {
                vec![Choice {
                    cells: vec![cell],
                    relabels: vec![Vec::new()],
                }]
            })
            .collect();
        Self {
            pricing,
            outside,
            wall: *wall,
            valuers,
        }
    }

    /// What one cell's subtree is read against: every other
    /// cell of the row joins the fixed remainder, and the
    /// row's own odds become the odds its subtree divides.
    fn nested(&self, siblings: Vec<Part>, odds: f64) -> Self {
        let mut outside = self.outside.clone();
        outside.extend(siblings);
        Self {
            pricing: Pricing {
                odds_to_divide: odds,
                ..self.pricing
            },
            outside,
            wall: self.wall,
            valuers: Rc::clone(&self.valuers),
        }
    }

    /// What the subtree of `row[at]` is read against, for a row
    /// whose own odds are `odds`: every other cell of the row
    /// joins the fixed remainder, and the row's odds become the
    /// odds its subtree divides.
    pub(super) fn nested_at(&self, row: &[FlatCell<'_>], at: usize, odds: f64) -> Self {
        let siblings: Vec<Part> = row
            .iter()
            .enumerate()
            .filter(|&(i, _)| i != at)
            .map(|(_, c)| c.alternatives())
            .collect();
        self.nested(siblings, odds)
    }

    /// The situation the hand is priced in.
    pub const fn ctx(&self) -> Context {
        self.pricing.ctx
    }

    /// Draws owed by the cells outside this subtree, which its
    /// own plans do not count but its reading still owes.
    pub fn extra_draws(&self) -> u8 {
        // Every row a part folds owes the same draws.
        self.outside
            .iter()
            .flat_map(|part| &part[0].cells)
            .fold(0_u8, |acc, c| acc.saturating_add(c.dist))
    }

    /// Tiles from completing the reading `plan` is a row of:
    /// what the plan owes, and what the cells outside it owe.
    pub fn distance(&self, plan: &Plan) -> u16 {
        plan.dists.iter().map(|&d| u16::from(d)).sum::<u16>() + u16::from(self.extra_draws())
    }

    /// A row's acceptance as the reading's rather than the
    /// tree's: `tiles` (with `count` live copies) plus whatever
    /// the blocks held outside the tree still want, those
    /// weighed against the whole wall. A goal whose tree is
    /// already complete wants nothing else, so an ittsu one draw
    /// from its 9m would otherwise say it accepts nothing.
    pub fn acceptance(&self, tiles: &[u8], count: u8) -> (Vec<u8>, u8) {
        let (mut tiles, mut count) = (tiles.to_vec(), count);
        for cell in self.outside.iter().flat_map(|part| &part[0].cells) {
            let Some(want) = cell.block else { continue };
            for tile in 0..34_u8 {
                let at = tile as usize;
                if want[at] > cell.counts[at] && !tiles.contains(&tile) {
                    tiles.push(tile);
                    count += self.wall[at];
                }
            }
        }
        tiles.sort_unstable();
        (tiles, count)
    }
}

/// One exact plan of a group, scored and, where the group is
/// being priced, priced.
#[derive(Debug, Clone)]
pub struct ScoredPlan {
    /// Index of the plan's view in the views it was scored over.
    pub view: usize,
    /// Index of the plan in its view's plan list.
    pub plan: usize,
    /// The chance the hand completes by this plan in the draws
    /// left, playing as [`PlanScorer`] plays: the plan's cells
    /// with every cell of the hand outside its group (see
    /// [`scored_plans`]), or its own cells alone where the hand
    /// reads 0 whatever its group does.
    pub odds: f64,
    pub price: Option<Price>,
}

/// A plan row as it reads: its cells, and the options everything
/// below it is read with.
#[derive(Debug, Clone)]
pub struct Row<'a> {
    /// The plan's cells as the row shows them; see [`row_cells`].
    pub cells: Vec<FlatCell<'a>>,
    /// The options below the row; see [`TreeOpts::below`].
    pub below: TreeOpts,
}

/// A group cell of a row that unfolds into a subtree of its own.
#[derive(Debug, Clone)]
pub struct Subtree<'a> {
    pub group: &'a TileGroup,
    /// The share the row commits the group to.
    pub share: (u8, u8),
    /// What the group's plans are priced against, if anything;
    /// see [`Row::subtrees`].
    pub price: Option<PriceCtx>,
    /// The rest of the hand, which the group's plans are scored as
    /// completing beside (see [`scored_plans`]).
    pub outside: Outside,
}

/// The rest of the hand a group's plans complete beside: the
/// blocks the reading holds back and every other cell of the rows
/// above the group, with the wall the held blocks draw from.
#[derive(Debug, Clone, Default)]
pub struct Outside {
    /// The hand's cells beyond the group.
    pub cells: Vec<Cell>,
    /// The whole wall, where blocks are held back: the tree's own
    /// live counts have struck the copies they still want, so they,
    /// and the tree's cells beside them, draw from this instead.
    pub wall: Option<[u8; 34]>,
}

impl Outside {
    /// What a goal's tree is read beside: the blocks it holds back,
    /// drawing from `wall`.
    pub(super) fn held(blocks: &[PlannedBlock], wall: &[u8; 34]) -> Self {
        Self {
            cells: held_cells(blocks),
            wall: (!blocks.is_empty()).then_some(*wall),
        }
    }

    /// What the subtree of `row[at]` is read beside: this, and every
    /// other cell of the row but those it cuts.
    pub(super) fn beside(&self, row: &[FlatCell<'_>], at: usize) -> Self {
        let mut cells = self.cells.clone();
        cells.extend(
            row.iter()
                .enumerate()
                .filter(|&(i, c)| i != at && c.share != (0, 0))
                .map(|(_, c)| c.cell()),
        );
        Self {
            cells,
            wall: self.wall,
        }
    }
}

/// The cells of the blocks a goal holds back from its tree, each
/// committed to the block it is to finish as.
fn held_cells(held: &[PlannedBlock]) -> Vec<Cell> {
    held.iter()
        .map(|block| Cell {
            counts: block.held,
            share: block.share,
            dist: block.need(),
            block: Some(block.want),
        })
        .collect()
}

impl<'a> Row<'a> {
    /// `plan` over `nodes`, a row of a tree read with `tree`.
    pub fn new(nodes: &'a [Node], plan: &Plan, tree: TreeOpts) -> Self {
        let below = tree.below(plan);
        Self {
            cells: row_cells(nodes, plan, below),
            below,
        }
    }

    /// The row's group cells that unfold, in row order: every one
    /// under `all_views`, and otherwise those that hide a choice
    /// (see [`committed_needs_expansion`]).
    ///
    /// `priced` is the row's own context and price, for a row
    /// that is priced. Each subtree is then read against the rest
    /// of the row, its cells joining what the subtree cannot
    /// see, with the row's odds to divide — unless its group already holds
    /// its share complete, whose plans only name the same
    /// finished tiles (see [`holds_complete`]). A slack row is
    /// priced at nothing and passes nothing down: it is not a
    /// reading of the hand yet, so neither is anything below it.
    ///
    /// `outside` is the rest of the hand beyond this row; each
    /// subtree carries it with the row's other cells (see
    /// [`Subtree::outside`]).
    pub fn subtrees(
        &self,
        outside: &Outside,
        priced: Option<(&PriceCtx, &Price)>,
    ) -> Vec<Subtree<'a>> {
        self.cells
            .iter()
            .enumerate()
            .filter_map(|(at, cell)| {
                let Node::Group(group) = cell.node else {
                    return None;
                };
                if !self.below.all_views
                    && !committed_needs_expansion(group, cell.share, self.below)
                {
                    return None;
                }
                let price = priced
                    .filter(|_| !holds_complete(group, cell.share))
                    .map(|(ctx, row)| ctx.nested_at(&self.cells, at, row.odds));
                Some(Subtree {
                    group,
                    share: cell.share,
                    price,
                    outside: outside.beside(&self.cells, at),
                })
            })
            .collect()
    }
}

/// Every row `parts` stand for: one choice from each part, their
/// cells together, standing for every way of relabelling each.
fn rows_of(parts: &[Part]) -> Vec<Choice> {
    let whole = Choice {
        cells: Vec::new(),
        relabels: vec![Vec::new()],
    };
    parts.iter().fold(vec![whole], |rows, part| {
        rows.iter()
            .flat_map(|row| {
                part.iter().map(move |choice| {
                    let mut cells = row.cells.clone();
                    cells.extend_from_slice(&choice.cells);
                    let relabels = row
                        .relabels
                        .iter()
                        .flat_map(|a| {
                            choice.relabels.iter().map(move |b| {
                                let mut both = a.clone();
                                both.extend_from_slice(b);
                                both
                            })
                        })
                        .collect();
                    Choice { cells, relabels }
                })
            })
            .collect()
    })
}

/// Whether a class is among `nodes` or anywhere below them.
fn holds_class(nodes: &[Node]) -> bool {
    nodes.iter().any(|n| match n {
        Node::Class(_) => true,
        Node::Group(tg) => tg.views.iter().any(|v| holds_class(&v.nodes)),
        Node::Block(_) => false,
    })
}

/// `price` with the class members `relabel` renames renamed: the
/// same row, but with other members of its classes taking the
/// shares.
fn relabelled(price: &Price, relabel: &[(u8, u8)]) -> Price {
    let to = |t: u8| relabel.iter().find(|r| r.0 == t).map_or(t, |r| r.1);
    let outcomes = price
        .outcomes
        .iter()
        .map(|o| {
            let mut yaku: Vec<Yaku> = o
                .yaku
                .iter()
                .map(|&y| match y {
                    Yaku::Yakuhai(t) => Yaku::Yakuhai(to(t)),
                    y => y,
                })
                .collect();
            yaku.sort_unstable();
            let mut tiles: Vec<u8> = o.tiles.iter().map(|&t| to(t)).collect();
            tiles.sort_unstable();
            Outcome {
                yaku,
                tiles,
                ..o.clone()
            }
        })
        .collect();
    Price {
        outcomes,
        ..price.clone()
    }
}

/// Scores the plans of one group as the hand they complete: each
/// plan's cells together with the hand's cells outside the group.
///
/// The tree's cells draw on the tree's live counts. A goal that
/// holds blocks back from its tree has struck what the blocks
/// still want from those counts, so where blocks are among the
/// cells outside, every cell draws from the whole wall instead:
/// the tree's cells as [`PlainWithin`] the tree's counts and each
/// block as itself. A goal's own odds are this question of its
/// whole rest of the hand as one cell (see `held_odds`).
///
/// Each tree cell is held within the tree's counts on its own, not
/// with the others, so together they may draw a copy a block wants
/// that the tree's counts struck; the one wall they all draw from
/// still lets each copy be drawn once, by whichever cell is better
/// for it. That reads at most a little high, and only where a tree
/// cell and a held block want the same tile.
pub(super) struct InHand<'a> {
    outside: &'a [Cell],
    scorer: PlanScorer,
    /// The tree's live counts, when the scorer draws from the
    /// whole wall because blocks are held outside the tree.
    within: Option<[u8; 34]>,
}

impl<'a> InHand<'a> {
    /// The hand beside `outside` of a tree drawing on `draws`.
    pub(super) fn new(outside: &'a Outside, draws: &Draws) -> Self {
        let blocks = outside.cells.iter().any(|c| c.block.is_some());
        debug_assert!(
            !blocks || outside.wall.is_some(),
            "held blocks without their wall"
        );
        let (scorer, within) = match outside.wall.filter(|_| blocks) {
            Some(wall) => (PlanScorer::new(&draws.with_live(wall)), Some(draws.live)),
            None => (PlanScorer::new(draws), None),
        };
        Self {
            outside: &outside.cells,
            scorer,
            within,
        }
    }

    /// Odds that `plan`'s cells over `nodes` and the cells outside
    /// complete together.
    fn odds(&mut self, nodes: &[Node], plan: &Plan) -> f64 {
        let cells: Vec<([u8; 34], (u8, u8))> = nodes
            .iter()
            .zip(&plan.shares)
            .map(|(node, &share)| (node.counts(), share))
            .collect();
        self.joint(&cells)
    }

    /// Odds that `cells` and the cells outside complete together.
    pub(super) fn joint(&mut self, cells: &[([u8; 34], (u8, u8))]) -> f64 {
        let live = *self.scorer.live();
        let tree = cells.iter().copied().chain(
            self.outside
                .iter()
                .filter(|c| c.block.is_none())
                .map(|c| (c.counts, c.share)),
        );
        let mut asked: Vec<Asked> = tree
            .map(|(counts, share)| match self.within {
                Some(cap) => Asked {
                    shape: Box::new(PlainWithin { held: counts, cap }),
                    id: ShapeId::Within(cap),
                    counts,
                    share,
                },
                None => Asked {
                    shape: Box::new(PlainShape),
                    id: ShapeId::Plain,
                    counts,
                    share,
                },
            })
            .collect();
        for cell in self.outside {
            let Some(want) = cell.block else {
                continue;
            };
            let Some(shape) = ConstrainedShape::of_block(&want, &live) else {
                return 0.;
            };
            asked.push(Asked {
                shape: Box::new(shape),
                id: ShapeId::Block(want),
                counts: cell.counts,
                share: cell.share,
            });
        }
        let mut cells: Vec<ShapedCell<'_>> = asked
            .iter_mut()
            .map(|a| ShapedCell {
                id: a.id.clone(),
                shape: a.shape.as_mut(),
                counts: a.counts,
                share: a.share,
            })
            .collect();
        self.scorer.joint(&mut cells)
    }
}

/// One cell of an [`InHand`] question, with the measure it owns.
struct Asked {
    shape: Box<dyn GoalShape>,
    id: ShapeId,
    counts: [u8; 34],
    share: (u8, u8),
}

/// Draws a plan still owes across all of its cells. It counts
/// nothing outside the tree — a goal holding blocks back owes
/// those on top; see [`PriceCtx::extra_draws`].
pub(super) fn plan_distance(plan: &Plan) -> u8 {
    plan.dists.iter().sum()
}

/// Every plan of `views` against `goals`, per view, with the
/// exact ones scored, priced if `price` is given, and ordered
/// best first across all the views — by expected value when they
/// are priced, and by completion odds when they are not.
///
/// A plan is scored as the hand it completes: its cells together
/// with `outside`, the hand's cells beyond the group (see
/// [`InHand`]), so that a nested group's plans compare chances of
/// the whole hand and share its room with the rows above.
///
/// Pricing changes the order deliberately. Unpriced, a group's
/// plans rank on speed alone, which is the right answer only
/// while every reading is worth the same; the moment one plan
/// lands a yaku another misses, the fastest plan and the best
/// plan stop being the same plan.
pub fn scored_plans(
    views: &[&View],
    goals: &[(u8, u8)],
    t: TreeOpts,
    outside: &Outside,
    price: Option<&PriceCtx>,
) -> (Vec<Vec<Plan>>, Vec<ScoredPlan>) {
    let mut hand = InHand::new(outside, &t.draws);
    let per_view: Vec<Vec<Plan>> = t
        .plans(views, goals)
        .into_iter()
        .map(|plans| {
            plans
                .into_iter()
                .filter(|p| p.goal != (0, 0))
                .collect::<Vec<Plan>>()
        })
        .collect();

    let mut exact: Vec<ScoredPlan> = Vec::new();
    for (vi, plans) in per_view.iter().enumerate() {
        for (pi, plan) in plans.iter().enumerate() {
            if plan.slack == 0 {
                exact.push(ScoredPlan {
                    view: vi,
                    plan: pi,
                    odds: hand.odds(&views[vi].nodes, plan),
                    price: None,
                });
            }
        }
    }
    // Where the hand reads 0 whatever the group does — a cell
    // outside it further than the exact limit from its share, say —
    // its plans could not be told apart, so they are scored on their
    // own cells instead, as a fragment of the hand.
    if !outside.cells.is_empty() && exact.iter().all(|e| e.odds == 0.) {
        let mut own = PlanScorer::new(&t.draws);
        for e in &mut exact {
            e.odds = own.completion(&views[e.view].nodes, &per_view[e.view][e.plan]);
        }
    }
    let Some(price) = price else {
        // Unpriced, the plans rank on speed alone: likeliest to
        // complete in the draws left first, across every view
        // rather than view by view. The sort is stable, so ties
        // keep the enumeration's own order. Odds are compared
        // rounded, so float noise between plans that are really
        // tied cannot reorder them.
        let key = |e: &ScoredPlan| (e.odds * 1e9).round();
        exact.sort_by(|a, b| key(b).total_cmp(&key(a)));
        return (per_view, exact);
    };
    let pricing = price.pricing;

    // A plan owing more than the draws left is scored over the
    // draws it owes, to order it; it cannot complete, and takes no
    // share.
    let reachable = |e: &ScoredPlan| {
        plan_distance(&per_view[e.view][e.plan]).saturating_add(price.extra_draws())
            <= t.draws.horizon
    };
    let total: f64 = exact.iter().filter(|e| reachable(e)).map(|e| e.odds).sum();
    let mut valuers = price.valuers.borrow_mut();
    let valuer = valuers.get(pricing, &t.draws.live);
    let folded: Vec<bool> = views.iter().map(|v| holds_class(&v.nodes)).collect();
    for entry in &mut exact {
        let plan = &per_view[entry.view][entry.plan];
        let nodes = &views[entry.view].nodes;
        // A row holding a class is priced as the rows it folds,
        // on the cells it shows, since a class can sit inside a
        // committed group spliced into the row.
        let flat = folded[entry.view].then(|| flatten_plan_cells(nodes, plan, t));
        let mut parts: Vec<Part> = if let Some(flat) =
            flat.filter(|flat| flat.iter().any(|c| matches!(c.node, Node::Class(_))))
        {
            flat.iter().map(FlatCell::alternatives).collect()
        } else {
            plan_cells(nodes, plan)
                .iter()
                .map(|c| {
                    vec![Choice {
                        cells: vec![c.cell()],
                        relabels: vec![Vec::new()],
                    }]
                })
                .collect()
        };
        // The cells the rows above this one have already
        // fixed. Without them a nested plan is not a hand and
        // the pricer has nothing to say about it.
        parts.extend_from_slice(&price.outside);
        let share = if total > 0. { entry.odds / total } else { 0. };
        let distance = plan_distance(plan).saturating_add(price.extra_draws());
        // A reading owing more tiles than there are draws left
        // cannot finish, whatever share of its goal it would take.
        let odds = if distance > t.draws.horizon {
            0.
        } else {
            pricing.odds_to_divide * share
        };
        let mut priced: Vec<Price> = rows_of(&parts)
            .iter()
            .flat_map(|row| {
                let cells = &row.cells;
                let yaku = valuer.pricer.yaku_of(cells);
                // Dora in a cell the plan cuts are dora you
                // discard.
                let mut kept = [0_u8; 34];
                for cell in cells.iter().filter(|c| c.share != (0, 0)) {
                    for (k, c) in kept.iter_mut().zip(cell.counts.iter()) {
                        *k += c;
                    }
                }
                let (outcomes, split) =
                    outcomes_of(cells, &yaku, pricing, t.draws, &kept, odds, valuer);
                let price = Price {
                    outcomes,
                    odds: 1.,
                    ev: 0.,
                    floored: false,
                    split,
                };
                row.relabels
                    .iter()
                    .map(|relabel| relabelled(&price, relabel))
                    .collect::<Vec<_>>()
            })
            .collect();
        // The rows a class folds are equally likely: its members
        // are alike in everything the fold looks at.
        let Price {
            outcomes, split, ..
        } = if priced.len() == 1 {
            priced.remove(0)
        } else {
            combined_price(priced.iter())
        };
        entry.price = Some(Price {
            ev: odds
                * outcomes
                    .iter()
                    .map(|o| o.share * f64::from(o.points))
                    .sum::<f64>(),
            outcomes,
            odds,
            floored: unscored(odds, distance, t.draws.horizon),
            split,
        });
    }
    exact.sort_by(|a, b| {
        let ev = |e: &ScoredPlan| e.price.as_ref().map_or(0., |p| p.ev);
        ev(b).total_cmp(&ev(a))
    });
    (per_view, exact)
}
