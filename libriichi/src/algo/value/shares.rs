//! What each share of each group of the hand's own tree is
//! worth: the shape tree's counterpart to the reading list.

use super::plans::{Outside, PriceCtx, Row, scored_plans};
use super::price::Price;
use super::readings::{RankedGoal, Reading};
use crate::algo::plan_view::{TreeOpts, holds_complete};
use crate::algo::structure::{Node, Plan, TileGroup};
use std::collections::HashMap;

/// What committing a group to a share is worth, for every group
/// of a goal's tree and every share some reading commits it to;
/// see [`share_prices`].
#[derive(Debug, Clone, Default)]
pub struct SharePrices {
    /// Keyed by the group's address in the tree, since two groups
    /// in different views can read the same tiles and the shape
    /// tree shows them apart.
    by_group: HashMap<(*const TileGroup, (u8, u8)), SharePrice>,
}

/// What committing one group to one share is worth.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SharePrice {
    pub ev: f64,
    /// Whether every reading it sums is a floor rather than a
    /// measurement; see [`Price::floored`].
    pub floored: bool,
}

impl SharePrices {
    /// What committing `group` — a group of the tree these prices
    /// were taken over, by reference — to `share` is worth, or
    /// `None` when no reading commits it so.
    pub fn get(&self, group: &TileGroup, share: (u8, u8)) -> Option<SharePrice> {
        self.by_group
            .get(&(std::ptr::from_ref(group), share))
            .copied()
    }

    fn add(&mut self, group: &TileGroup, share: (u8, u8), price: &Price) {
        let entry = self
            .by_group
            .entry((std::ptr::from_ref(group), share))
            .or_insert(SharePrice {
                ev: 0.,
                floored: true,
            });
        entry.ev += price.ev;
        entry.floored &= price.floored;
    }
}

/// What each share of `goal`'s tree is worth: the sum of the
/// readings that commit a group to a share, each priced where the
/// plan list prices it.
///
/// Precisely: a group committed to a share in a reading's row
/// (its cells as the list shows them, sole plans spliced in) is
/// credited with that reading's ev. Below it, the group's own
/// plans for that share are priced against the rest of the row
/// (as [`Row::subtrees`] prices them) and credit the groups in their rows
/// the same way, all the way down. The tree's root is credited
/// with every reading of the goal, so its share is the goal's ev.
///
/// Only the root is a sum of its children in general. A nested
/// group sits under one view of its parent, and that view can
/// serve several of the parent's shares, so its shares sum to
/// the readings through that view, whichever parent share they
/// commit; and a nested row's outcomes are its own, so even one
/// parent share's subtree sums to it in odds but only roughly in
/// ev. A group that already holds its share complete has nothing
/// left to price below it.
pub fn share_prices(goal: &RankedGoal<'_>) -> SharePrices {
    let mut prices = SharePrices::default();
    let Some(root) = goal.goal.root.as_ref() else {
        return prices;
    };
    let hidden = goal.truncated.iter().flat_map(|t| &t.hidden);
    for reading in goal.readings.iter().chain(hidden) {
        let Reading::Plan {
            entry,
            nodes,
            plan,
            price,
            ..
        } = reading
        else {
            continue;
        };
        prices.add(root, plan.goal, price);
        walk(
            &mut prices,
            nodes,
            plan,
            entry.tree,
            &entry.outside,
            &entry.price,
            price,
        );
    }
    prices
}

/// Credits the groups of one row, and descends into each.
/// `outside` is the hand's cells beyond the row's.
fn walk(
    prices: &mut SharePrices,
    nodes: &[Node],
    plan: &Plan,
    t: TreeOpts,
    outside: &Outside,
    ctx: &PriceCtx,
    price: &Price,
) {
    let Row { cells, below } = Row::new(nodes, plan, t);
    for (at, cell) in cells.iter().enumerate() {
        let Node::Group(group) = cell.node else {
            continue;
        };
        if cell.share == (0, 0) {
            continue;
        }
        prices.add(group, cell.share, price);
        if holds_complete(group, cell.share) {
            continue;
        }
        let nested = ctx.nested_at(&cells, at, price.odds);
        let views = below.plan_views(group, Some(cell.share));
        let beside = outside.beside(&cells, at);
        let (per_view, exact) = scored_plans(&views, &[cell.share], below, &beside, Some(&nested));
        for e in &exact {
            let Some(sub) = e.price.as_ref() else {
                continue;
            };
            walk(
                prices,
                &views[e.view].nodes,
                &per_view[e.view][e.plan],
                below,
                &beside,
                &nested,
                sub,
            );
        }
    }
}
