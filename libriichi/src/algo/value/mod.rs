//! What a hand's readings are worth.
//!
//! [`structure`](super::structure) reads a hand as plans and
//! [`yaku`](super::yaku) says which yaku a finished reading
//! lands; this module turns those into prices. A reading's price
//! is its odds of arriving within the draws left, split between
//! the outcomes it can land (the yaku sets and what each pays),
//! and its expected value.

mod arrangements;
mod goals;
mod plans;
mod price;

pub use arrangements::{BlockReading, priced_arrangements};
pub use goals::{Goal, Goals, Situation, YakuArgError};
pub use plans::{PriceCtx, ScoredPlan, plan_distance, scored_plans};
pub use price::{Outcome, Price, Pricing, combined_price, unscored};
