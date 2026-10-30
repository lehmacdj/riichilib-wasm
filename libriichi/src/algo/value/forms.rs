//! Kokushi and chiitoitsu as goals: one reading each, priced.
//!
//! A form has no blocks to plan, so its goal is a single reading
//! — what the hand keeps toward it ([`FormReading`]) — and that
//! reading is the whole goal: it takes all of the goal's odds.

use super::goals::Goal;
use super::price::{Price, Pricing, Split, chain_split, count_aka, outcome};
use crate::algo::forms::{Form, FormReading, FormShape};
use crate::algo::situation::{Situation, dora_in};
use crate::algo::structure::{Draws, shape_completion};
use crate::algo::yaku::{Context, Yaku, credit_outcome, points, points_at};

/// The goal of reading `tehai` as `yaku`'s form, or `None` when it
/// is out of reach.
pub(super) fn form_goal(
    yaku: Yaku,
    form: Form,
    tehai: &[u8; 34],
    situation: &Situation,
    ctx: Context,
    forced: bool,
    draws: Draws,
) -> Option<Goal> {
    let reading = FormReading::new(form, tehai, &draws.live)?;
    let odds = form_odds(form, tehai, &draws.live, draws);
    let kept = reading.kept();
    let points = match form {
        Form::Kokushi => points(ctx, 13),
        Form::Chiitoitsu => points_at(
            ctx,
            25,
            3 + dora_in(&kept, &situation.dora()) + count_aka(&kept, situation.red_held()),
        ),
    };
    Some(Goal {
        yaku: Some(yaku),
        root: None,
        live: draws.live,
        committed: Vec::new(),
        arrangements: crate::algo::yaku::Found::default(),
        cut: reading.cut.clone(),
        distance: reading.distance,
        points,
        odds: Some(odds),
        forced,
        form: Some(reading),
    })
}

/// The odds `counts` reaches `form` in the draws left, drawing
/// only `live`.
fn form_odds(form: Form, counts: &[u8; 34], live: &[u8; 34], draws: Draws) -> f64 {
    shape_completion(
        &mut FormShape::new(form, counts, live),
        counts,
        (4, 1),
        &draws.with_live(*live),
    )
}

/// What a form's one reading is worth: all of its goal's odds, and
/// the outcomes they divide between.
///
/// Kokushi is a yakuman and nothing else. Chiitoitsu carries the
/// yaku that restrict tiles alone — tanyao, the flushes,
/// honroutou, tsuuiisou, which as a yakuman is then the whole
/// credit — and, as a standard reading does, only those it
/// reaches without an extra draw: the hand restricted to their
/// tiles is no further from seven pairs. Its completions then
/// divide between them as a standard reading's do
/// ([`chain_split`]), each step the same recursion over the
/// tiles that step allows.
pub(super) fn form_price(
    goal: &Goal,
    reading: &FormReading,
    pricing: Pricing,
    draws: Draws,
) -> Price {
    let ctx = pricing.ctx;
    let kept = reading.kept();
    let dora = dora_in(&kept, &pricing.dora);
    let aka = count_aka(&kept, pricing.red_held);
    let odds = pricing.odds_to_divide;
    let outcomes: Vec<_> = match reading.form {
        Form::Kokushi => vec![outcome(vec![Yaku::Kokushi], 1., ctx, 0, 0)],
        Form::Chiitoitsu => {
            let mut tehai = kept;
            for &t in &reading.cut {
                tehai[t as usize] += 1;
            }
            let credited = chiitoitsu_credits(reading.distance, ctx, &tehai, &goal.live);
            let split = if odds > 0. {
                chain_split(&credited, |set| {
                    let (counts, live) = restricted(set, &tehai, &goal.live);
                    form_odds(Form::Chiitoitsu, &counts, &live, draws)
                })
            } else {
                vec![(credited, 1.)]
            };
            let mut outcomes: Vec<_> = split
                .into_iter()
                .map(|(mut set, share)| {
                    set.push(Yaku::Chiitoitsu);
                    outcome(credit_outcome(&set, 0), share, ctx, dora, aka)
                })
                .collect();
            outcomes.sort_by(|a, b| b.points.cmp(&a.points));
            outcomes
        }
    };
    Price {
        ev: odds
            * outcomes
                .iter()
                .map(|o| o.share * f64::from(o.points))
                .sum::<f64>(),
        outcomes,
        odds,
        floored: false,
        split: Split::Odds,
    }
}

/// The tile-restricting yaku a chiitoitsu `distance` tiles away
/// reaches with no extra draw, jointly: the richest first, each
/// joining while the hand restricted to every one of them is
/// still that far away, and none whose constraint also admits a
/// hand it is not ([`Yaku::degenerate`]).
fn chiitoitsu_credits(
    distance: u8,
    ctx: crate::algo::yaku::Context,
    tehai: &[u8; 34],
    live: &[u8; 34],
) -> Vec<Yaku> {
    let reaches = |set: &[Yaku]| {
        let (counts, live) = restricted(set, tehai, live);
        FormShape::new(Form::Chiitoitsu, &counts, &live).reach(&counts) == Some(distance)
    };
    let free = |set: &[Yaku]| {
        reaches(set)
            && set.iter().flat_map(|y| y.degenerate()).all(|other| {
                let with: Vec<Yaku> = set.iter().copied().chain(other).collect();
                !reaches(&with)
            })
    };
    let mut candidates: Vec<Yaku> = Yaku::all()
        .filter(|y| y.tile_mask() && y.han(ctx) > 0 && free(&[*y]))
        .collect();
    candidates.sort_by_key(|y| std::cmp::Reverse(y.han(ctx)));
    let mut kept: Vec<Yaku> = Vec::new();
    for yaku in candidates {
        kept.push(yaku);
        if !free(&kept) {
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

/// The hand and its live copies cut down to the tiles every yaku
/// in `set` allows.
fn restricted(set: &[Yaku], tehai: &[u8; 34], live: &[u8; 34]) -> ([u8; 34], [u8; 34]) {
    let allowed = |t: usize| set.iter().all(|y| y.allows(t as u8));
    (
        std::array::from_fn(|t| if allowed(t) { tehai[t] } else { 0 }),
        std::array::from_fn(|t| if allowed(t) { live[t] } else { 0 }),
    )
}
