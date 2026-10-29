//! What a hand's readings are worth.
//!
//! [`structure`](super::structure) reads a hand as plans and
//! [`yaku`](super::yaku) says which yaku a finished reading
//! lands; this module turns those into prices. A reading's price
//! is its odds of arriving within the draws left, split between
//! the outcomes it can land (the yaku sets and what each pays),
//! and its expected value.

mod arrangements;
mod forms;
mod goals;
mod plans;
mod price;
mod readings;
mod shares;

pub use arrangements::BlockReading;
pub use goals::{Goal, Goals, GoalsError, Situation, YakuArgError};
pub use plans::{Outside, PriceCtx, Row, ScoredPlan, Subtree, scored_plans};
pub use price::{Outcome, Price, Split, count_aka};
pub use readings::{GoalPlans, Policy, Ranked, RankedGoal, Reading, Truncated, Valued, Verdict};
pub use shares::{SharePrice, SharePrices, share_prices};

#[cfg(test)]
mod tests;
