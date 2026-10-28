//! Scoring and pricing the plans of one group of a plan tree.

use super::price::{Outcome, Price, Pricing, Valuers, combined_price, outcomes_of, unscored};
use crate::algo::plan_view::{
    Choice, FlatCell, TreeOpts, committed_needs_expansion, flatten_plan_cells, holds_complete,
    plan_cells, row_cells,
};
use crate::algo::structure::{Node, Plan, PlanScorer, TileGroup, View};
use crate::algo::yaku::{Cell, Context, PlannedBlock, Yaku};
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
        let outside = held
            .iter()
            .map(|block| {
                vec![Choice {
                    cells: vec![Cell {
                        counts: block.held,
                        share: block.share,
                        dist: block.need(),
                        block: Some(block.want),
                    }],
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
    /// The chance its own cells all complete in the draws left,
    /// if every tile that helps them is kept at once (see
    /// [`PlanScorer`]). A nested plan's cells are not the whole
    /// hand, so it is read against the other plans of its group.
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
    pub fn subtrees(&self, priced: Option<(&PriceCtx, &Price)>) -> Vec<Subtree<'a>> {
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
/// Pricing changes the order deliberately. Unpriced, a group's
/// plans rank on speed alone, which is the right answer only
/// while every reading is worth the same; the moment one plan
/// lands a yaku another misses, the fastest plan and the best
/// plan stop being the same plan.
pub fn scored_plans(
    views: &[&View],
    goals: &[(u8, u8)],
    t: TreeOpts,
    price: Option<&PriceCtx>,
) -> (Vec<Vec<Plan>>, Vec<ScoredPlan>) {
    let mut scorer = PlanScorer::new(&t.draws.live, t.draws.unseen, t.draws.horizon);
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
                    odds: scorer.completion(&views[vi].nodes, plan),
                    price: None,
                });
            }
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
