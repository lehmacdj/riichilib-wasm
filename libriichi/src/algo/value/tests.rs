//! The reading list's rules, asserted on data. The CLI's tests
//! assert the same rules on rendered text.

use super::price::combined_price;
use super::readings::family_order;
use super::*;
use crate::algo::plan_view::{FlatCell, TreeOpts, flatten_plan_cells, member_choices};
use crate::algo::situation::{Known, Situation, dora_in};
use crate::algo::structure::{
    DEFAULT_PLAN_HORIZON, Draws, Node, ViewStyle, analyze_hand_slack, tiles_of,
};
use crate::algo::yaku::{Context, Yaku};
use crate::hand::hand;

/// Every goal of a closed, dora-blind hand at the default
/// horizon, as the CLI builds them.
fn goals(hand_str: &str, yaku: &[&str]) -> Goals {
    goals_with_dora(hand_str, yaku, "")
}

/// As [`goals`], with dora indicators.
fn goals_with_dora(hand_str: &str, yaku: &[&str], dora: &str) -> Goals {
    goals_in(hand_str, yaku, dora, true, DEFAULT_PLAN_HORIZON)
}

/// As [`goals`], with dora indicators, open or closed, with
/// `horizon` draws left.
fn goals_in(hand_str: &str, yaku: &[&str], dora: &str, closed: bool, horizon: u8) -> Goals {
    goals_over(
        hand_str,
        yaku,
        dora,
        closed_in(None, None, closed),
        horizon,
        false,
    )
}

/// A context with these winds, closed or open.
const fn closed_in(seat: Option<u8>, round: Option<u8>, closed: bool) -> Context {
    Context {
        closed,
        seat,
        round,
    }
}

/// As [`goals_in`], in `ctx`, every goal's tree folded as
/// [`Goals::new`] folds them when `fold`.
fn goals_over(
    hand_str: &str,
    yaku: &[&str],
    dora: &str,
    ctx: Context,
    horizon: u8,
    fold: bool,
) -> Goals {
    let options = Options {
        closed: ctx.closed,
        yaku: yaku.iter().map(|&y| y.to_owned()).collect(),
        yaku_slack: 4,
        view_style: ViewStyle::Refined,
    };
    let situation = situation_in(hand_str, dora, ctx, horizon);
    Goals::folded(&situation, 4, 1, &options, false, 0, fold).unwrap()
}

/// The situation of `hand_str` with dora indicators `dora`, the
/// winds of `ctx` and `horizon` draws left, red fives in play.
fn situation_in(hand_str: &str, dora: &str, ctx: Context, horizon: u8) -> Situation {
    let counts = |s: &str| crate::hand::hand_with_aka(s).unwrap();
    Situation::new(&Known {
        hand: counts(hand_str),
        visible: [0; 37],
        indicators: counts(dora),
        pool: None,
        red_fives: [1; 3],
        seat: ctx.seat,
        round: ctx.round,
        draws_left: horizon,
    })
    .unwrap()
}

fn tiles(s: &str) -> Vec<u8> {
    crate::algo::structure::tiles_of(&hand(s).unwrap())
}

/// Every reading of the list, best first, whatever goal it is
/// under.
fn list<'r, 'a>(ranked: &'r Ranked<'a>) -> Vec<&'r Reading<'a>> {
    let mut all: Vec<&Reading<'a>> = ranked.readings().collect();
    all.sort_by(|a, b| {
        a.floored()
            .cmp(&b.floored())
            .then_with(|| b.ev().total_cmp(&a.ev()))
    });
    all
}

/// Whether any outcome of the reading lands `yaku`.
fn lands(reading: &Reading<'_>, yaku: Yaku) -> bool {
    reading
        .price()
        .outcomes
        .iter()
        .any(|o| o.yaku.contains(&yaku))
}

#[test]
fn a_reachable_yaku_is_not_a_certain_one_and_a_narrower_wait_is_not_a_reading() {
    // One draw from home: the 1m makes junchan, the 4m a
    // riichi-only hand. The reading names both, split by tile,
    // and the "take only the 1m" line is not offered at all,
    // since passing the 4m would be furiten.
    let goals = goals("123m23m789p111s99s", &[]);
    let valued = goals.value();
    let ranked = valued.ranked(&Policy::default());
    assert_eq!(list(&ranked).len(), 1);
    let best = list(&ranked)[0];
    assert_eq!(best.acceptance(), (tiles("14m"), 7));
    let price = best.price();
    assert_eq!(price.split, Split::Tiles);
    let junchan = price
        .outcomes
        .iter()
        .find(|o| o.yaku.contains(&Yaku::Junchan))
        .unwrap();
    assert_eq!(junchan.tiles, tiles("1m"));
    assert!((junchan.share - 3. / 7.).abs() < 1e-9);
    let plain = price.outcomes.iter().find(|o| o.yaku.is_empty()).unwrap();
    assert_eq!(plain.tiles, tiles("4m"));
    assert!(price.ev < price.odds * f64::from(junchan.points));
    assert!(price.ev > price.odds * f64::from(plain.points));
    // Without the furiten rule the narrower line comes back.
    let lax = valued.ranked(&Policy {
        furiten: false,
        ..Policy::default()
    });
    assert!(list(&lax).len() > 1);
}

#[test]
fn one_reading_is_not_listed_twice_at_two_prices() {
    // The sanshoku goal's tree and the junchan goal's
    // arrangement both read the same five blocks.
    let goals = goals("123m789m123p99p35s", &[]);
    let valued = goals.value();
    let ranked = valued.ranked(&Policy::default());
    let same = ranked
        .readings()
        .filter(|r| r.acceptance().0 == tiles("12s") && lands(r, Yaku::Junchan))
        .count();
    assert_eq!(same, 1);
}

#[test]
fn the_readings_of_the_hand_sum_to_its_ev() {
    // As the dealer too: the readings are priced at the dealer's
    // ron, and still divide the hand's ev.
    for seat in [None, Some(27)] {
        let mut goals = goals_over(
            "1113m789p123s99s2m",
            &[],
            "",
            closed_in(seat, None, true),
            DEFAULT_PLAN_HORIZON,
            false,
        );
        goals.goals.retain(|g| g.yaku.is_none());
        let valued = goals.value();
        let ranked = valued.ranked(&Policy::default());
        let total: f64 = ranked.readings().map(Reading::ev).sum();
        assert!(list(&ranked).len() > 1);
        assert!((total - ranked.hand_ev).abs() < 1e-9, "{seat:?}");
    }
}

#[test]
fn a_dealer_is_paid_as_the_dealer() {
    let price = |seat| {
        let mut goals = goals_over(
            "234m456p678s22p45s",
            &[],
            "",
            closed_in(seat, None, true),
            DEFAULT_PLAN_HORIZON,
            false,
        );
        goals.goals.retain(|g| g.yaku.is_none());
        let valued = goals.value();
        let ranked = valued.ranked(&Policy::default());
        let best = ranked.readings().next().unwrap().price().best().clone();
        (best.han, best.points, ranked.hand_ev)
    };
    let (han, points, ev) = price(Some(28));
    let (dealer_han, dealer_points, dealer_ev) = price(Some(27));
    // riichi+tanyao+pinfu: 3 han, 3900 for the south seat and
    // 5800 for the dealer; the odds do not move.
    assert_eq!((han, dealer_han), (3, 3));
    assert_eq!((points, dealer_points), (3900, 5800));
    assert!(
        dealer_ev / ev > 1.4 && dealer_ev / ev < 1.6,
        "{ev} {dealer_ev}"
    );
}

#[test]
fn a_goal_that_holds_blocks_back_still_says_what_it_wants() {
    // The ittsu goal's tree has nothing left to do; the 9m of
    // the 789m it holds out is the hand's only draw, weighed
    // against the whole wall.
    let goals = goals("123m456m78m234p55s", &["ittsu(m)"]);
    let valued = goals.value();
    let ranked = valued.ranked(&Policy::default());
    let ittsu = ranked
        .readings()
        .find(|r| r.goal().yaku == Some(Yaku::Ittsu(0)))
        .unwrap();
    assert_eq!(ittsu.acceptance(), (tiles("9m"), 4));
}

#[test]
fn held_blocks_and_the_rest_of_the_hand_share_the_draws() {
    // Aiming at hatsu holds 66z out, a draw from its triplet; the
    // rest, 3345569m33368s, is a draw from three mentsu and a
    // pair, and only 7s finishes it (333s 678s 456m 33m). With
    // two draws left the goal needs one of each: a hatsu and a
    // 7s, in either order, from the 122 tiles unseen. Scored
    // apart, each part could use both draws, and their product
    // read nearly twice that.
    let goals = goals_in("3345569m33368s66z", &["yakuhai(F)"], "", true, 2);
    let hatsu = goals
        .goals
        .iter()
        .find(|g| g.yaku == Some(Yaku::Yakuhai(32)))
        .unwrap();
    let expected = 2. * (2. * 4.) / (122. * 121.);
    assert!((hatsu.odds.unwrap() - expected).abs() < 1e-15);
}

#[test]
fn only_the_closest_member_of_a_family_is_a_goal() {
    let goals = goals("345m345p34s678p99s", &[]);
    let sanshoku: Vec<Yaku> = goals
        .goals
        .iter()
        .filter_map(|g| g.yaku)
        .filter(|y| matches!(y, Yaku::Sanshoku(_)))
        .collect();
    assert_eq!(sanshoku, [Yaku::Sanshoku(2)]);
}

#[test]
fn pinfu_will_not_pair_a_dragon() {
    let goals = goals("123m456m789m123p77z", &["pinfu"]);
    let valued = goals.value();
    let ranked = valued.ranked(&Policy::default());
    let done = *list(&ranked).iter().find(|r| r.distance() == 0).unwrap();
    assert!(!lands(done, Yaku::Pinfu));
    let pinfu: Vec<&Reading<'_>> = ranked
        .readings()
        .filter(|r| lands(r, Yaku::Pinfu))
        .collect();
    assert!(!pinfu.is_empty());
    assert!(pinfu.iter().all(|r| r.distance() > 0));
}

#[test]
fn a_hand_that_doubles_a_run_is_credited_with_the_iipeiko() {
    let goals = goals("223344m456p789p99s", &[]);
    let valued = goals.value();
    let ranked = valued.ranked(&Policy::default());
    let best = list(&ranked)[0].price().best();
    assert!(best.yaku.contains(&Yaku::Iipeiko(1)));
    assert!(best.yaku.contains(&Yaku::Pinfu));
    assert_eq!(best.han, 3);
}

#[test]
fn a_goal_is_one_reading_over_a_group_of_its_own() {
    // Chinitsu resolves many ways; the list offers it once, as
    // its cut plus the rest of the hand, admitted on what its
    // readings are worth together.
    let goals = goals("12345678m99m11p5s", &[]);
    let valued = goals.value();
    let ranked = valued.ranked(&Policy::default());
    let chinitsu: Vec<&RankedGoal<'_>> = ranked
        .goals
        .iter()
        .filter(|g| g.goal.yaku == Some(Yaku::Chinitsu(0)))
        .collect();
    assert_eq!(chinitsu.len(), 1);
    let RankedGoal {
        goal,
        plans: Some(entry),
        readings,
        price,
        ..
    } = chinitsu[0]
    else {
        panic!("{:?}", chinitsu[0]);
    };
    assert_eq!(goal.cut, tiles("11p5s"));
    // Its several plans hold the same tiles, and the narrower
    // fold into the wider.
    assert!(entry.exact.len() > readings.len());
    assert!(!readings.is_empty());
    assert!((price.ev - entry.ev()).abs() < 1e-9);
    let total: f64 = readings.iter().map(Reading::ev).sum();
    assert!((price.ev - total).abs() < 1e-9);
    assert!(price.ev > 700.);
}

#[test]
fn interchangeable_completions_and_a_distant_goal_against_the_weakest_reading() {
    let goals = goals("2345678p11z227s3m", &[]);
    let valued = goals.value();
    let ranked = valued.ranked(&Policy::default());

    // Pinfu names a lone 7s's run three ways; they are one
    // reading, whose wait is all of theirs.
    let seven = tiles("7s");
    let pinfu = ranked
        .readings()
        .find_map(|r| match r {
            Reading::Blocks { goal, reading, .. }
                if goal.yaku == Some(Yaku::Pinfu)
                    && reading.merged[0]
                        .blocks
                        .iter()
                        .any(|b| b.held_tiles() == seven && b.need() > 0) =>
            {
                Some(reading)
            }
            _ => None,
        })
        .unwrap();
    assert!(pinfu.merged.len() > 1);
    let wait = pinfu.acceptance(&goals.tree.draws.live).0;
    for t in tiles("568s") {
        assert!(wait.contains(&t));
    }

    // Tanyao costs a draw more than the hand as it stands, and
    // is admitted because it beats the weakest plain reading
    // at the hand's own distance, not the best.
    let plain = valued.plain().unwrap();
    let tanyao = ranked
        .goals
        .iter()
        .find(|g| g.goal.yaku == Some(Yaku::Tanyao))
        .unwrap();
    assert_eq!(tanyao.goal.distance, plain.goal.distance + 1);
    let at_distance: Vec<f64> = ranked
        .readings()
        .filter(|r| r.goal().yaku.is_none() && r.distance() == u16::from(plain.goal.distance))
        .map(Reading::ev)
        .collect();
    let weakest = at_distance.iter().copied().fold(f64::INFINITY, f64::min);
    let best = at_distance.iter().copied().fold(0., f64::max);
    assert!(tanyao.ev() >= weakest);
    assert!(weakest < best);

    // A cap keeps the best of each goal, and says it cut.
    let capped = valued.ranked(&Policy {
        per_goal_cap: Some(1),
        ..Policy::default()
    });
    assert!(capped.truncated);
    assert!(ranked.plain().unwrap().truncated.is_none());
    assert!(capped.plain().unwrap().truncated.is_some());
    let plain_kept = capped
        .readings()
        .filter(|r| r.goal().yaku.is_none())
        .count();
    assert_eq!(plain_kept, 1);
}

/// The best outcome of the hand's best reading.
fn best_outcome(hand_str: &str) -> Outcome {
    let goals = goals(hand_str, &[]);
    let valued = goals.value();
    let ranked = valued.ranked(&Policy::default());
    list(&ranked)[0].price().best().clone()
}

#[test]
fn concealed_triplets_are_credited_and_four_are_a_yakuman() {
    // Won on the pair, four triplets nobody called are suuankou,
    // and a yakuman is the whole price.
    let tanki = best_outcome("111m222p333s444s6m");
    assert_eq!(tanki.yaku, [Yaku::Suuankou]);
    assert_eq!(tanki.points, 32000);
    assert_eq!(tanki.dora, 0);
    // On a shanpon the triplet the ron tile completes is open,
    // so three are concealed.
    let shanpon = best_outcome("111m222p333s4466m");
    assert_eq!(shanpon.yaku, [Yaku::Toitoi, Yaku::Sanankou]);
    assert_eq!((shanpon.han, shanpon.points), (5, 8000));
    let three = best_outcome("111m222p333s456s7m");
    assert_eq!(three.yaku, [Yaku::Sanankou]);
    assert_eq!((three.han, three.points), (3, 3900));
}

#[test]
fn two_iipeiko_are_a_ryanpeiko_and_a_tanki_is_not_pinfu() {
    let both = best_outcome("112233m445566p7s");
    assert_eq!(both.yaku, [Yaku::Ryanpeiko]);
    assert_eq!((both.han, both.points), (4, 7700));
}

#[test]
fn pinfu_needs_a_two_sided_wait_one_tile_from_home() {
    // Whether the hand's tenpai readings land pinfu: a hand with
    // a bad wait may rank a rebuild first.
    let lands_pinfu = |hand_str: &str| {
        let goals = goals(hand_str, &[]);
        let valued = goals.value();
        let ranked = valued.ranked(&Policy::default());
        let tenpai: Vec<&Reading<'_>> = ranked
            .readings()
            .filter(|r| r.goal().yaku.is_none() && r.distance() == 1)
            .collect();
        assert!(!tenpai.is_empty());
        tenpai.iter().any(|r| lands(r, Yaku::Pinfu))
    };
    assert!(lands_pinfu("678m567p234s23m55s"));
    // Penchan and kanchan.
    assert!(!lands_pinfu("234m567p234s89m55s"));
    assert!(!lands_pinfu("234m567p234s12m55s"));
    // 12334m waits on 2m and 5m, and either can be read as
    // finishing a run from both sides (234m from 34m, 345m from
    // 34m): the winner chooses the reading that pays.
    assert!(lands_pinfu("234m567p234s13m55s"));
}

#[test]
fn a_triplet_still_forming_is_not_counted_concealed() {
    // Two complete triplets and a pair that may become the third
    // on the ron tile: sanankou is never certain, so it is never
    // credited.
    let goals = goals("111m222p33s456s1p9p", &[]);
    let valued = goals.value();
    let ranked = valued.ranked(&Policy::default());
    assert!(
        ranked
            .readings()
            .all(|r| !lands(r, Yaku::Sanankou) && !lands(r, Yaku::Suuankou))
    );
}

#[test]
fn a_narrower_wait_folds_into_the_wider_one_within_its_goal() {
    // With a 4p indicator the pinfu reading waiting on 3m pays
    // tanyao when the 3m becomes 234m or 345m. The narrow line
    // taking only those tiles is furiten, so its share passes to
    // the wide line, whose outcomes now name tanyao, and nothing
    // of the goal's odds is lost on the way.
    let goals = goals_with_dora("2345678p11z227s3m", &[], "4p");
    let valued = goals.value();
    let ranked = valued.ranked(&Policy::default());
    let pinfu = ranked
        .goals
        .iter()
        .find(|g| g.goal.yaku == Some(Yaku::Pinfu))
        .unwrap();
    let three = tiles("1245m5689s");
    let wide: Vec<&Reading<'_>> = pinfu
        .readings
        .iter()
        .filter(|r| r.acceptance().0 == three)
        .collect();
    assert!(!wide.is_empty());
    assert!(wide.iter().all(|r| lands(r, Yaku::Tanyao)));
    assert!(wide.iter().all(|r| r.price().outcomes.len() > 1));
    // Each now carries the narrow line's share on top of its own.
    for r in &wide {
        let Reading::Blocks { reading, price, .. } = r else {
            panic!("{r:?}");
        };
        assert!(price.odds > reading.price.odds);
        assert!(price.ev > reading.price.ev);
    }
    let narrow = tiles("245m568s");
    assert!(pinfu.readings.iter().all(|r| r.acceptance().0 != narrow));
    // The hand as it stands keeps all of its own worth.
    let entry = valued.plain().unwrap();
    assert!((ranked.hand_ev - entry.ev()).abs() < 1e-9);
}

#[test]
fn a_folded_class_is_compared_as_the_rows_it_folds() {
    // The hand as it stands folds its three dragons into one
    // cell keeping one of them, and so stands for three rows.
    // Read as holding all three, it held no yaku reading's
    // tiles, and yakuhai(F) and yakuhai(C), whose readings are
    // each one of those rows waiting on less, came back as goals.
    // The goals are an unfolded build's; their readings are
    // fewer, their own trees being folded too.
    let listed = |fold: bool| -> Vec<Option<Yaku>> {
        let goals = goals_over(
            "13m24p579s1234567z",
            &[],
            "",
            closed_in(None, None, true),
            DEFAULT_PLAN_HORIZON,
            fold,
        );
        let valued = goals.value();
        let ranked = valued.ranked(&Policy::default());
        ranked
            .goals
            .iter()
            .filter(|g| g.goal.yaku.is_some())
            .map(|g| g.goal.yaku)
            .collect()
    };
    let folded = listed(true);
    assert!(!folded.iter().any(|y| matches!(y, Some(Yaku::Yakuhai(_)))));
    assert_eq!(folded, listed(false));
}

#[test]
fn a_family_is_represented_by_its_best_member_after_selection() {
    // Six iipeiko tie at the family's distance. Choosing before
    // pricing picked iipeiko(234p), which the furiten rule then
    // dropped, and the family vanished; the best survivor is
    // iipeiko(345p). (Not iipeiko(123s): its two runs each owe a
    // 1s and a 3s, from the same four copies of each.)
    let goals = goals("2345678p11z227s3m", &[]);
    let tied = goals
        .goals
        .iter()
        .filter(|g| matches!(g.yaku, Some(Yaku::Iipeiko(_))))
        .count();
    assert!(tied > 1);
    let valued = goals.value();
    let ranked = valued.ranked(&Policy::default());
    let iipeiko: Vec<Yaku> = ranked
        .goals
        .iter()
        .filter_map(|g| g.goal.yaku)
        .filter(|y| matches!(y, Yaku::Iipeiko(_)))
        .collect();
    assert_eq!(iipeiko, [Yaku::Iipeiko(11)]);
}

#[test]
fn a_family_tie_goes_to_the_wider_then_the_first_member() {
    use std::cmp::Ordering;
    let (a, b) = (Some(Yaku::Iipeiko(18)), Some(Yaku::Iipeiko(19)));
    assert_eq!(family_order((20., 8, a), (19., 30, b)), Ordering::Less);
    assert_eq!(family_order((20., 8, a), (20., 30, b)), Ordering::Greater);
    assert_eq!(
        family_order((20., 8, a), (20. + 1e-12, 8, b)),
        Ordering::Less
    );
    assert_eq!(family_order((20., 8, b), (20., 8, a)), Ordering::Greater);
}

#[test]
fn one_line_is_listed_once_even_when_asked_for() {
    // Both chanta readings hold the same tiles and wait for the
    // same draws as readings of the hand as it stands, which
    // already land chanta: they are listed there, at one price,
    // and the chanta goal says so.
    let goals = goals("1235789m1p49s555z", &["chanta"]);
    let valued = goals.value();
    let ranked = valued.ranked(&Policy::default());
    let chanta = ranked
        .goals
        .iter()
        .find(|g| g.goal.yaku == Some(Yaku::Chanta))
        .unwrap();
    assert!(chanta.readings.is_empty());
    assert!(chanta.restated);
    let plain = ranked.plain().unwrap();
    assert_eq!(
        plain
            .readings
            .iter()
            .filter(|r| lands(r, Yaku::Chanta))
            .count(),
        2
    );
}

#[test]
fn both_views_of_the_list_offer_the_goals_one_selection_admits() {
    // Plan mode once tested a tree goal on its best reading and
    // shape mode on any of them, so iipeiko(123m) was offered by
    // one and not the other. There is one selection now, and the
    // goal stands on the readings that survive it.
    let goals = goals("1235789m1p49s555z", &[]);
    let valued = goals.value();
    let ranked = valued.ranked(&Policy::default());
    let iipeiko = ranked
        .goals
        .iter()
        .find(|g| g.goal.yaku == Some(Yaku::Iipeiko(0)))
        .unwrap();
    assert!(!iipeiko.readings.is_empty());
    let total: f64 = iipeiko.readings.iter().map(Reading::ev).sum();
    assert!((iipeiko.ev() - total).abs() < 1e-9);
}

#[test]
fn goals_are_ranked_on_their_totals_and_a_total_is_its_readings() {
    // The hand is one discard from a shanpon worth 659 in all; a
    // 3-shanten tanyao rebuild is worth 416. Ranked on single
    // readings the rebuild led, since each shanpon reading is
    // half the hand's worth.
    let goals = goals("345m3456p678s5577z", &[]);
    let valued = goals.value();
    let ranked = valued.ranked(&Policy::default());
    assert_eq!(ranked.goals[0].goal.yaku, None);
    assert_eq!(ranked.goals[1].goal.yaku, Some(Yaku::Tanyao));
    let best_single = ranked.plain().unwrap().readings[0].ev();
    assert!(ranked.goals[1].ev() > best_single);
    for pair in ranked.goals.windows(2) {
        assert!(pair[0].price.floored || pair[0].ev() >= pair[1].ev());
    }
    for g in &ranked.goals {
        let total: f64 = g.readings.iter().map(Reading::ev).sum();
        assert!((g.ev() - total).abs() < 1e-9, "{:?}", g.goal.yaku);
    }
    // And the other way: pinfu split fifteen ways is worth more
    // than tanyao in one piece.
    let goals = self::goals("2345678p11z227s3m", &[]);
    let valued = goals.value();
    let ranked = valued.ranked(&Policy::default());
    let at = |yaku| {
        ranked
            .goals
            .iter()
            .position(|g| g.goal.yaku == Some(yaku))
            .unwrap()
    };
    assert!(at(Yaku::Pinfu) < at(Yaku::Tanyao));
}

#[test]
fn a_cap_decides_what_is_listed_not_what_a_reading_is_worth() {
    // Pinfu has more readings than it lists. What it does not
    // list is summed rather than lost, so its heading is still
    // the sum of what is on screen.
    let goals = goals("2345678p11z227s3m", &[]);
    let valued = goals.value();
    let ranked = valued.ranked(&Policy::default());
    let pinfu = ranked
        .goals
        .iter()
        .find(|g| g.goal.yaku == Some(Yaku::Pinfu))
        .unwrap();
    let cut = pinfu.truncated.as_ref().unwrap();
    assert!(!cut.hidden.is_empty());
    let listed: f64 = pinfu.readings.iter().map(Reading::ev).sum();
    assert!((listed + cut.price.ev - pinfu.ev()).abs() < 1e-9);
    // Its shares divide everything found, and found is short of
    // everything there is: a group had more tied block sets than
    // the search keeps.
    assert!(pinfu.incomplete);
    let found = &pinfu.goal.arrangements;
    assert!(found.arrangements.len() > found.shown);
    // Capping the list harder moves no listed reading's price.
    let capped = valued.ranked(&Policy {
        per_goal_cap: Some(2),
        ..Policy::default()
    });
    let fewer = capped
        .goals
        .iter()
        .find(|g| g.goal.yaku == Some(Yaku::Pinfu))
        .unwrap();
    assert_eq!(fewer.readings.len(), 2);
    for (a, b) in fewer.readings.iter().zip(&pinfu.readings) {
        assert!((a.ev() - b.ev()).abs() < 1e-9);
    }
    assert!((fewer.ev() - pinfu.ev()).abs() < 1e-9);
}

#[test]
fn the_shares_of_the_hand_are_priced_on_the_scale_of_the_header() {
    // Which commitment of 2345678p carries the value: the ittsu
    // share 3m:2 against 2m and 2m+1p:1. Every reading commits
    // that group to one of them, so its shares add up to the
    // root's, which is the header's figure.
    let goals = goals("2345678p11z227s3m", &[]);
    let valued = goals.value();
    let ranked = valued.ranked(&Policy::default());
    let plain = ranked.plain().unwrap();
    let prices = share_prices(plain);
    let root = plain.goal.root.as_ref().unwrap();
    let whole = prices.get(root, (4, 1)).unwrap();
    assert!((whole.ev - ranked.hand_ev).abs() < 1e-9);
    let group = root
        .views
        .iter()
        .flat_map(|v| &v.nodes)
        .find_map(|n| match n {
            crate::algo::structure::Node::Group(g) if g.tiles == tiles("2345678p") => Some(g),
            _ => None,
        })
        .unwrap();
    let shares: Vec<f64> = group
        .goals
        .iter()
        .map(|&share| prices.get(group, share).map_or(0., |p| p.ev))
        .collect();
    assert_eq!(shares.len(), 3);
    assert!((shares.iter().sum::<f64>() - whole.ev).abs() < 1e-9);
    let ittsu = prices.get(group, (3, 0)).unwrap().ev;
    assert!(shares.iter().all(|&ev| ev <= ittsu));
}

#[test]
fn the_bar_is_the_weakest_plain_reading_that_pays() {
    // Open, the hand's readings land no yaku but the two ittsu
    // ones, so the bar is theirs rather than zero, and goals
    // that pay less, or nothing measurable, are not offered.
    let goals = goals_in("2345678p11z227s3m", &[], "", false, DEFAULT_PLAN_HORIZON);
    let valued = goals.value();
    let ranked = valued.ranked(&Policy::default());
    let plain = ranked.plain().unwrap();
    let bar = plain
        .readings
        .iter()
        .filter(|r| r.distance() == u16::from(plain.goal.distance) && r.ev() > 0.)
        .map(Reading::ev)
        .fold(f64::INFINITY, f64::min);
    assert!(bar > 1.);
    let offered: Vec<Yaku> = ranked.goals.iter().filter_map(|g| g.goal.yaku).collect();
    assert!(offered.contains(&Yaku::Tanyao));
    assert!(!offered.iter().any(|y| matches!(y, Yaku::Yakuhai(_))));
    assert!(ranked.goals.iter().all(|g| !g.price.floored));
    assert!(
        ranked
            .goals
            .iter()
            .all(|g| g.goal.yaku.is_none() || g.ev() >= bar)
    );
}

#[test]
fn a_reading_that_cannot_finish_in_the_draws_left_is_not_offered() {
    // Three draws left. Sanshoku is four tiles away counting the
    // blocks it holds back; scored part by part its odds came out
    // above zero.
    let goals = goals_in("2345678p11z227s3m", &[], "", true, 3);
    let valued = goals.value();
    let ranked = valued.ranked(&Policy::default());
    assert!(ranked.goals.iter().all(|g| g.goal.finishes(3)));
    assert!(ranked.readings().all(|r| r.distance() <= 3));
    // Asked for, it is shown, at nothing, and not as a floor.
    let goals = goals_in("2345678p11z227s3m", &["sanshoku(234)"], "", true, 3);
    let valued = goals.value();
    let ranked = valued.ranked(&Policy::default());
    let sanshoku = ranked
        .goals
        .iter()
        .find(|g| g.goal.yaku == Some(Yaku::Sanshoku(1)))
        .unwrap();
    assert!(!sanshoku.goal.finishes(3));
    assert!(sanshoku.price.odds <= 0.);
    assert!(!sanshoku.price.floored);
    // With one draw left the hand itself cannot finish: its zero
    // is a verdict, not a floor, and its readings stay listed.
    let goals = goals_in("2345678p11z227s3m", &[], "", true, 1);
    let valued = goals.value();
    let ranked = valued.ranked(&Policy::default());
    let plain = ranked.plain().unwrap();
    assert!(!plain.goal.finishes(1));
    assert!(!plain.readings.is_empty());
    assert!(ranked.readings().all(|r| r.ev() == 0. && !r.floored()));
}

#[test]
fn a_held_red_five_is_a_han_on_every_reading_that_keeps_it() {
    // One red five among the pinzu. Every reading keeps it, so
    // every outcome gains a han: 234m 406p 678s 22p with 45s
    // pays 7700 for riichi+tanyao+pinfu+aka where 456p pays 3900.
    let red = goals("234m406p678s22p45s1z", &[]);
    let plain = goals("234m456p678s22p45s1z", &[]);
    let best = |g: &Goals| {
        let valued = g.value();
        let ranked = valued.ranked(&Policy::default());
        ranked.plain().unwrap().readings[0].price().clone()
    };
    let (with, without) = (best(&red), best(&plain));
    assert!((with.odds - without.odds).abs() < 1e-12);
    for (a, b) in with.outcomes.iter().zip(&without.outcomes) {
        assert_eq!(a.yaku, b.yaku);
        assert_eq!((a.aka, b.aka), (1, 0));
        assert_eq!(a.han, b.han + 1);
    }
    assert!(with.ev > without.ev * 1.5);
}

#[test]
fn a_reading_that_cuts_a_five_cuts_the_plain_one_first() {
    // Two pinzu fives, one red. A reading that keeps one of them
    // keeps the red; one that keeps none keeps no aka.
    let kept = |fives: u8| {
        let mut counts = [0_u8; 34];
        counts[13] = fives;
        count_aka(&counts, [0, 1, 0])
    };
    assert_eq!((kept(0), kept(1), kept(2)), (0, 1, 1));
    let mut both = [0_u8; 34];
    both[4] = 2;
    both[22] = 1;
    assert_eq!(count_aka(&both, [2, 0, 1]), 3);
}

#[test]
fn goals_refuse_a_hand_they_cannot_price() {
    use crate::algo::structure::HandError;
    let build = |hand_str: &str, mg: u8, pg: u8| {
        let situation = situation_in(hand_str, "", Context::default(), DEFAULT_PLAN_HORIZON);
        Goals::new(&situation, mg, pg, &Options::default(), false, 0).map(|_| ())
    };
    assert_eq!(build("123m456p789s1122z", 4, 1), Ok(()));
    assert_eq!(
        build("123m456p789s112z", 3, 1),
        Err(GoalsError::Partial(12))
    );
    assert_eq!(
        build("1m", 4, 1),
        Err(GoalsError::Hand(HandError::GoalTooBig {
            mg: 4,
            pg: 1,
            count: 1
        }))
    );
}

/// The goal the list offers for `yaku`, if it offers one.
fn offered<'r, 'a>(ranked: &'r Ranked<'a>, yaku: Yaku) -> Option<&'r RankedGoal<'a>> {
    ranked.goals.iter().find(|g| g.goal.yaku == Some(yaku))
}

#[test]
#[ignore = "slow"]
fn a_kokushi_tenpai_is_a_goal_and_leads() {
    let goals = goals("19m19p19s1234567z", &[]);
    let valued = goals.value();
    let ranked = valued.ranked(&Policy::default());
    let kokushi = &ranked.goals[0];
    assert_eq!(kokushi.goal.yaku, Some(Yaku::Kokushi));
    assert_eq!(kokushi.readings.len(), 1);
    // One yakuman, the thirteen-sided wait included, as agari
    // scores it: no riichi, no double.
    let best = kokushi.price.best();
    assert_eq!(
        (best.yaku.as_slice(), best.points),
        (&[Yaku::Kokushi][..], 32000)
    );
    let expected = 1.
        - (0..12)
            .map(|j| f64::from(84 - j) / f64::from(123 - j))
            .product::<f64>();
    assert!((kokushi.price.odds - expected).abs() < 1e-9);
    // Chiitoitsu keeps the same thirteen tiles, waits on nothing
    // kokushi does not, and is six tiles further: dominated.
    assert!(offered(&ranked, Yaku::Chiitoitsu).is_none());
    // The hand as it stands is still the header's figure.
    let plain = ranked.plain().unwrap();
    let total: f64 = plain.readings.iter().map(Reading::ev).sum();
    assert!((ranked.hand_ev - total).abs() < 1e-9);
}

#[test]
fn chiitoitsu_is_credited_only_the_yaku_it_reaches_with_no_extra_draw() {
    // Tanyao would cost the 11z pair and honitsu(p) the 22s
    // pair, each a draw, so neither is credited.
    let hand = goals("2345678p11z227s3m", &[]);
    let valued = hand.value();
    let ranked = valued.ranked(&Policy::default());
    let chiitoitsu = offered(&ranked, Yaku::Chiitoitsu).unwrap();
    assert_eq!(chiitoitsu.goal.distance, 5);
    let outcomes = &chiitoitsu.price.outcomes;
    assert_eq!(outcomes.len(), 1);
    assert_eq!(outcomes[0].yaku, vec![Yaku::Chiitoitsu]);
    assert_eq!((outcomes[0].han, outcomes[0].points), (3, 3200));
    // Every honitsu(m) tile the hand drops is a single, so the
    // flush costs nothing and takes its share.
    let hand = goals("2566m159p17s2346z", &[]);
    let valued = hand.value();
    let ranked = valued.ranked(&Policy::default());
    let chiitoitsu = offered(&ranked, Yaku::Chiitoitsu).unwrap();
    let honitsu = chiitoitsu
        .price
        .outcomes
        .iter()
        .find(|o| o.yaku.contains(&Yaku::Honitsu(0)))
        .unwrap();
    assert_eq!((honitsu.han, honitsu.points), (6, 12000));
    assert!((0.05..0.15).contains(&honitsu.share), "{}", honitsu.share);
    // Terminal and honor pairs land honroutou, at 25 fu.
    let hand = goals("11m99p11s22z33z44z5z", &[]);
    let valued = hand.value();
    let ranked = valued.ranked(&Policy::default());
    let chiitoitsu = offered(&ranked, Yaku::Chiitoitsu).unwrap();
    let best = chiitoitsu.price.best();
    assert!(best.yaku.contains(&Yaku::Honroutou), "{:?}", best.yaku);
    assert_eq!((best.han, best.points), (5, 8000));
}

#[test]
fn honors_alone_are_tsuuiisou_a_single_yakuman() {
    // A shanpon on two honor pairs: whichever comes, it is
    // tsuuiisou, and the yakuman is the whole credit — no riichi,
    // no toitoi, no sanankou beside it, as agari reports it.
    let best = best_outcome("111z222z333z44z55z");
    assert_eq!(best.yaku, [Yaku::Tsuuiisou]);
    assert_eq!((best.points, best.dora), (32000, 0));
    // Won on the pair, four concealed honor triplets are
    // suuankou too. Agari scores two yakuman; the price is one,
    // as every yakuman here is.
    let tanki = best_outcome("111222333444z5z");
    assert_eq!(tanki.yaku, [Yaku::Tsuuiisou, Yaku::Suuankou]);
    assert_eq!(tanki.points, 32000);
    // Seven honor pairs are tsuuiisou as well, through the
    // chiitoitsu chain as honroutou is.
    let goals = goals("112233445566z7z", &[]);
    let valued = goals.value();
    let ranked = valued.ranked(&Policy::default());
    let chiitoitsu = &ranked.goals[0];
    assert_eq!(chiitoitsu.goal.yaku, Some(Yaku::Chiitoitsu));
    assert_eq!(chiitoitsu.goal.distance, 1);
    let outcomes = &chiitoitsu.price.outcomes;
    assert_eq!(outcomes.len(), 1);
    assert_eq!(
        (outcomes[0].yaku.as_slice(), outcomes[0].points),
        (&[Yaku::Tsuuiisou][..], 32000)
    );
}

#[test]
fn terminals_alone_are_chinroutou() {
    let best = best_outcome("111999m111p99s11s");
    assert_eq!(best.yaku, [Yaku::Chinroutou]);
    assert_eq!(best.points, 32000);
    // Six terminal kinds are too few for seven pairs.
    let tehai = hand("11m99m11p99p11s99s1z").unwrap();
    let live = Draws::for_hand(&tehai, DEFAULT_PLAN_HORIZON).live;
    let ctx = closed_in(None, None, true);
    assert_eq!(Yaku::Chinroutou.distance(ctx, &tehai, &live, 4, 1), Some(4));
    let goals = goals("11m99m11p99p11s99s1z", &[]);
    let valued = goals.value();
    let ranked = valued.ranked(&Policy::default());
    let chiitoitsu = offered(&ranked, Yaku::Chiitoitsu).unwrap();
    assert!(
        chiitoitsu
            .price
            .outcomes
            .iter()
            .all(|o| !o.yaku.contains(&Yaku::Chinroutou)),
        "{:?}",
        chiitoitsu.price.outcomes
    );
}

#[test]
fn honroutou_one_draw_from_chinroutou_is_priced_both_ways() {
    // Four terminal triplets and an honor pair: the hand as it
    // stands is honroutou, and swapping the 1z for a terminal
    // pair is chinroutou, a line of its own a draw further out.
    let goals = goals("111999m111p99s11z9p", &[]);
    let valued = goals.value();
    let ranked = valued.ranked(&Policy::default());
    let plain = ranked.plain().unwrap();
    let best = plain.price.best();
    assert!(best.yaku.contains(&Yaku::Honroutou), "{:?}", best.yaku);
    assert!(!best.yaku.contains(&Yaku::Chinroutou), "{:?}", best.yaku);
    assert_eq!((best.han, best.points), (7, 12000));
    let chinroutou = offered(&ranked, Yaku::Chinroutou).unwrap();
    assert_eq!(chinroutou.goal.distance, 2);
    assert_eq!(chinroutou.goal.cut, tiles("11z"));
    let outcomes = &chinroutou.price.outcomes;
    assert_eq!(outcomes.len(), 1);
    assert_eq!(
        (outcomes[0].yaku.as_slice(), outcomes[0].points),
        (&[Yaku::Chinroutou][..], 32000)
    );
    // Slower, so less likely, and worth enough to be shown.
    assert!(chinroutou.price.odds < plain.price.odds);
    assert!(chinroutou.ev() > 1000., "{}", chinroutou.ev());
}

#[test]
fn an_all_honor_hand_far_from_tenpai_is_measured_where_it_can_be() {
    // Four honor pairs and three singles: tsuuiisou is five
    // tiles out, too far to measure, while seven pairs is
    // measured and finishes as tsuuiisou about half the time.
    let goals = goals("1234567z1234z59m", &[]);
    let tsuuiisou = goals
        .goals
        .iter()
        .find(|g| g.yaku == Some(Yaku::Tsuuiisou))
        .unwrap();
    assert_eq!(tsuuiisou.distance, 5);
    assert_eq!(tsuuiisou.cut, tiles("59m"));
    let valued = goals.value();
    let ranked = valued.ranked(&Policy::default());
    // The hand as it stands has unmeasured readings that keep
    // the honors alone. Unmeasured, they land nothing for
    // certain, so they do not answer the goal: it is named as
    // not measured rather than vanishing. Honitsu(m) was hidden
    // the same way.
    assert!(offered(&ranked, Yaku::Tsuuiisou).is_none());
    for yaku in [Yaku::Tsuuiisou, Yaku::Honitsu(0)] {
        assert!(
            ranked
                .dropped
                .iter()
                .any(|&(g, v)| g.yaku == Some(yaku) && v == Verdict::NotMeasured),
            "{yaku:?}"
        );
    }
    let chiitoitsu = offered(&ranked, Yaku::Chiitoitsu).unwrap();
    let share: f64 = chiitoitsu
        .price
        .outcomes
        .iter()
        .filter(|o| o.yaku == [Yaku::Tsuuiisou])
        .map(|o| o.share)
        .sum();
    assert!((0.3..0.7).contains(&share), "{share}");
}

#[test]
fn a_chiitoitsu_tenpai_is_not_dominated_by_a_slower_reading_of_its_tiles() {
    // Standard readings of these thirteen tiles can take the 7z
    // too, three tiles further off; that does not make waiting
    // on it now a narrower line.
    let hand = goals("1122m3344p5566s7z", &[]);
    let valued = hand.value();
    let ranked = valued.ranked(&Policy::default());
    let chiitoitsu = &ranked.goals[0];
    assert_eq!(chiitoitsu.goal.yaku, Some(Yaku::Chiitoitsu));
    assert_eq!(chiitoitsu.goal.distance, 1);
    // The same tiles finishing both ways, at the same distance and
    // on the same tile, is one line, and the hand as it stands
    // keeps it: ryanpeiko pays more than seven pairs anyway.
    let hand = goals("112233m556677p9s", &[]);
    let valued = hand.value();
    let ranked = valued.ranked(&Policy::default());
    assert!(offered(&ranked, Yaku::Chiitoitsu).is_none());
}

#[test]
fn the_forms_are_goals_only_of_a_closed_hand() {
    let goals = goals_in("19m19p19s1234567z", &[], "", false, DEFAULT_PLAN_HORIZON);
    assert!(goals.goals.iter().all(|g| g.form.is_none()));
}

#[test]
fn a_goal_worth_under_the_least_is_not_offered_whatever_the_bar() {
    // No reading of the hand as it stands pays anything measured,
    // so the bar is the policy's least: chiitoitsu, measured at
    // 1.66 (its seven honours are tsuuiisou, a twentieth of the
    // time), clears half a point and not 1.7.
    let hand = goals("13m24p579s1234567z", &[]);
    let valued = hand.value();
    let ranked = valued.ranked(&Policy::default());
    let chiitoitsu = offered(&ranked, Yaku::Chiitoitsu).unwrap();
    assert!((1.6..1.7).contains(&chiitoitsu.ev()), "{}", chiitoitsu.ev());
    let strict = valued.ranked(&Policy {
        least_ev: 1.7,
        ..Policy::default()
    });
    assert!(offered(&strict, Yaku::Chiitoitsu).is_none());
    assert!(
        strict
            .dropped
            .iter()
            .any(|&(g, v)| g.yaku == Some(Yaku::Chiitoitsu) && v == Verdict::UnderAPoint)
    );
    // Every goal shown is worth a point; the unmeasured ones are
    // named as dropped, not listed.
    assert!(
        ranked
            .goals
            .iter()
            .all(|g| g.goal.yaku.is_none() || g.ev() >= 0.5)
    );
    assert!(
        ranked
            .dropped
            .iter()
            .any(|&(g, v)| g.yaku == Some(Yaku::Tanyao) && v == Verdict::NotMeasured)
    );
    // The hand as it stands is still listed, readings and all,
    // with why it is worth nothing.
    let plain = ranked.plain().unwrap();
    assert_eq!(plain.verdict, Some(Verdict::NotMeasured));
    assert!(!plain.readings.is_empty());
    // Asked for, a goal is shown with its readings however little
    // it is worth.
    let hand = goals("13m24p579s1234567z", &["chanta"]);
    let valued = hand.value();
    let ranked = valued.ranked(&Policy::default());
    let chanta = offered(&ranked, Yaku::Chanta).unwrap();
    assert!(chanta.ev() < 0.5);
    assert!(chanta.verdict.is_none() && !chanta.readings.is_empty());
}

#[test]
fn a_hand_worth_nothing_says_why() {
    // Open with no yaku: measured, and it cannot win.
    let hand = goals_in("234m456p789s1199m", &[], "", false, DEFAULT_PLAN_HORIZON);
    let valued = hand.value();
    let ranked = valued.ranked(&Policy::default());
    assert_eq!(ranked.plain().unwrap().verdict, Some(Verdict::NoYaku));
    // With one draw left a two-shanten hand cannot finish.
    let hand = goals_in("2345678p11z227s3m", &[], "", true, 1);
    let valued = hand.value();
    let ranked = valued.ranked(&Policy::default());
    assert_eq!(
        ranked.plain().unwrap().verdict,
        Some(Verdict::CannotComplete)
    );
    // A hand worth something has no verdict.
    let hand = goals("2345678p11z227s3m", &[]);
    let valued = hand.value();
    let ranked = valued.ranked(&Policy::default());
    assert_eq!(ranked.plain().unwrap().verdict, None);
}

/// Each exact row of a goal's tree at its root: its cells as the
/// row shows them, and its price.
fn priced_rows<'a>(entry: &'a GoalPlans<'a>) -> Vec<(Vec<FlatCell<'a>>, &'a Price)> {
    entry
        .exact
        .iter()
        .map(|e| {
            let plan = &entry.per_view[e.view][e.plan];
            let cells = flatten_plan_cells(&entry.views[e.view].nodes, plan, entry.tree);
            (cells, e.price.as_ref().unwrap())
        })
        .collect()
}

/// One row as what each of its cells holds and the share it
/// takes, sorted.
type RowKey = Vec<(Vec<u8>, (u8, u8))>;

/// The rows a row of cells stands for: one for a row without a
/// class, and one per member choice for a row with one.
fn row_keys(cells: &[FlatCell<'_>]) -> Vec<RowKey> {
    let mut rows = vec![Vec::new()];
    for cell in cells {
        let parts: Vec<RowKey> = match cell.node {
            Node::Class(members) => member_choices(members, cell.share, cell.dist)
                .into_iter()
                .map(|choice| members.iter().map(|&m| vec![m]).zip(choice).collect())
                .collect(),
            node => vec![vec![(tiles_of(&node.counts()), cell.share)]],
        };
        rows = rows
            .iter()
            .flat_map(|row| {
                parts.iter().map(move |part| {
                    let mut row = row.clone();
                    row.extend(part.iter().cloned());
                    row
                })
            })
            .collect();
    }
    for row in &mut rows {
        row.sort();
    }
    rows
}

fn has_class(cells: &[FlatCell<'_>]) -> bool {
    cells.iter().any(|c| matches!(c.node, Node::Class(_)))
}

/// Outcomes in a fixed order, so two lists can be compared.
fn sorted_outcomes(price: &Price) -> Vec<&Outcome> {
    let mut res: Vec<&Outcome> = price.outcomes.iter().collect();
    res.sort_by(|a, b| (a.points, &a.yaku, a.dora).cmp(&(b.points, &b.yaku, b.dora)));
    res
}

#[test]
#[ignore = "slow"]
fn a_class_row_is_priced_as_the_rows_it_folds() {
    // A class keeps as many of its members as its share has
    // blocks, and stands for every choice of which. Read as
    // keeping them all it was credited every member's dora, and
    // the first member's yakuhai alone: one reading lands one of
    // three dragon triplets, not all three. Priced as the rows
    // it folds, its outcomes are their odds-weighted mix.
    // The third is a class of two dora winds. Their indicators lie
    // outside it: an indicator is out of the wall, so a member it
    // struck would hold one copy fewer and fold with nothing.
    let cases = [
        ("123m456p78s11s567z", "", None, None),
        ("123m123456p2356z", "", Some(28), Some(27)),
        ("123m456p78s11s124z", "13z", None, None),
        ("13555m789p2s2457z", "", Some(28), Some(27)),
    ];
    for (hand_str, dora, seat, round) in cases {
        let ctx = closed_in(seat, round, true);
        let folded = goals_over(hand_str, &[], dora, ctx, DEFAULT_PLAN_HORIZON, true);
        let unfolded = goals_over(hand_str, &[], dora, ctx, DEFAULT_PLAN_HORIZON, false);
        let (folded, unfolded) = (folded.value(), unfolded.value());
        let classes = priced_as_folded_rows(folded.plain().unwrap(), unfolded.plain().unwrap());
        assert!(classes > 0, "{hand_str} has no class row");
    }
}

/// Asserts that each class row of `folded` is priced as the
/// odds-weighted mix of the rows of `unfolded`, the same goal's
/// tree unfolded, that it folds; returns how many there were.
fn priced_as_folded_rows(folded: &GoalPlans<'_>, unfolded: &GoalPlans<'_>) -> usize {
    let unfolded_rows = priced_rows(unfolded);
    let mut classes = 0;
    for (cells, price) in priced_rows(folded) {
        if !has_class(&cells) {
            continue;
        }
        classes += 1;
        let keys = row_keys(&cells);
        let members: Vec<&Price> = unfolded_rows
            .iter()
            .filter(|(c, _)| keys.contains(&row_keys(c)[0]))
            .map(|(_, p)| *p)
            .collect();
        assert_eq!(members.len(), keys.len(), "{cells:?}");
        let mix = combined_price(members.into_iter());
        // Rows that cannot finish take no share, and weigh
        // nothing in a mix.
        if mix.odds == 0. {
            assert!(price.odds <= 0.);
            continue;
        }
        let (got, want) = (sorted_outcomes(price), sorted_outcomes(&mix));
        assert_eq!(got.len(), want.len(), "{got:?} vs {want:?}");
        for (g, w) in got.iter().zip(&want) {
            assert_eq!(
                (&g.yaku, g.dora, g.aka, g.points),
                (&w.yaku, w.dora, w.aka, w.points)
            );
            assert!((g.share - w.share).abs() < 1e-9, "{g:?} vs {w:?}");
        }
        let total: f64 = price.outcomes.iter().map(|o| o.share).sum();
        assert!((total - 1.).abs() < 1e-9);
    }
    classes
}

/// The plain goal's ev, its tree folded or not.
fn plain_ev(hand_str: &str, dora: &str, ctx: Context, fold: bool) -> f64 {
    let goals = goals_over(hand_str, &[], dora, ctx, DEFAULT_PLAN_HORIZON, fold);
    goals.value().plain().unwrap().ev()
}

#[test]
#[ignore = "slow"]
fn a_folded_class_reads_at_least_its_best_member() {
    // Folded, these were 97, 144, 65 and 244: the first member's
    // yakuhai alone, or every member's dora. With room for every
    // tile they were 115, 163, 89 and 142; held to thirteen, each
    // class's other members are spares the hand pays for. The last
    // read 107 while its indicators were still in the wall; struck,
    // 3z holds a copy fewer than 4z, and 102.
    let seated = closed_in(Some(28), Some(27), true);
    let closed = closed_in(None, None, true);
    let cases = [
        ("123m456p78s11s567z", "", closed, 94.),
        ("123m456p789s11s56z", "", closed, 146.),
        ("123m123456p2356z", "", seated, 56.),
        ("123m456p78s11s134z", "23z", closed, 102.),
    ];
    for (hand_str, dora, ctx, near) in cases {
        // A class keeps all its members until the hand needs the
        // room, and can always give up the ones a member's row cuts,
        // so its row is at least as likely as the likeliest row that
        // commits to one member; the rows that keep none are the
        // same folded or not. The two trees' values are no longer
        // equal, since the class's spares cost what cut tiles do not.
        let best = |fold: bool| {
            let goals = goals_over(hand_str, &[], dora, ctx, DEFAULT_PLAN_HORIZON, fold);
            let valued = goals.value();
            let plain = valued.plain().unwrap();
            plain.exact.iter().map(|e| e.odds).fold(0_f64, f64::max)
        };
        let (folded, unfolded) = (best(true), best(false));
        assert!(
            folded >= unfolded * (1. - 1e-12),
            "{hand_str}: {folded} vs {unfolded}"
        );
        let ev = plain_ev(hand_str, dora, ctx, true);
        assert!((ev / near - 1.).abs() < 0.03, "{hand_str}: {ev}");
    }

    let goals = goals_over(
        "123m456p789s11s56z",
        &[],
        "",
        closed,
        DEFAULT_PLAN_HORIZON,
        true,
    );
    let valued = goals.value();
    let rows = priced_rows(valued.plain().unwrap());
    for (cells, price) in &rows {
        assert!(has_class(cells));
        let share = |t: u8| {
            price
                .outcomes
                .iter()
                .find(|o| o.yaku.contains(&Yaku::Yakuhai(t)))
                .map_or(0., |o| o.share)
        };
        assert!((share(31) - share(32)).abs() < 1e-9);
    }

    // Every completion of 256z→1m+1p:3 is a triplet of one of
    // its members, each a yaku, so a third each.
    let goals = goals_over(
        "123m123456p2356z",
        &[],
        "",
        seated,
        DEFAULT_PLAN_HORIZON,
        true,
    );
    let valued = goals.value();
    let rows = priced_rows(valued.plain().unwrap());
    let (_, price) = rows
        .iter()
        .find(|(cells, _)| {
            cells
                .iter()
                .any(|c| matches!(c.node, Node::Class(_)) && c.share == (1, 1))
        })
        .unwrap();
    assert_eq!(price.outcomes.len(), 3);
    for o in &price.outcomes {
        assert_eq!(o.yaku.len(), 1);
        assert!(matches!(o.yaku[0], Yaku::Yakuhai(_)));
        assert!((o.share - 1. / 3.).abs() < 1e-9);
    }

    // Two dora winds folded keep one of them: one dora, and the
    // hand ranks below pinfu, as it does unfolded.
    let goals = goals_over(
        "123m456p78s11s134z",
        &[],
        "23z",
        closed,
        DEFAULT_PLAN_HORIZON,
        true,
    );
    let valued = goals.value();
    for (cells, price) in priced_rows(valued.plain().unwrap()) {
        let keeps_class = cells
            .iter()
            .any(|c| matches!(c.node, Node::Class(_)) && c.share != (0, 0));
        if keeps_class {
            assert!(price.outcomes.iter().all(|o| o.dora == 1), "{price:?}");
        }
    }
    let ranked = valued.ranked(&Policy::default());
    assert_eq!(ranked.goals[0].goal.yaku, Some(Yaku::Pinfu));
}

/// `counts` as a hand string, `123m11z`.
fn notation(counts: &[u8; 34]) -> String {
    let mut res = String::new();
    for (suit, letter) in ["m", "p", "s", "z"].iter().enumerate() {
        let digits: String = tiles_of(counts)
            .iter()
            .filter(|&&t| usize::from(t / 9) == suit)
            .map(|&t| char::from(b'1' + t % 9))
            .collect();
        if !digits.is_empty() {
            res.push_str(&digits);
            res.push_str(letter);
        }
    }
    res
}

#[test]
#[ignore = "slow"]
fn a_class_row_credits_what_one_member_choice_keeps() {
    // On hands with lone honours, dora among them and winds
    // worth a yakuhai: every outcome of a class row holds the
    // dora of one choice of members and at most as many of
    // their yakuhai as its share has mentsu.
    let mut seed = 0x2545_f491_u32;
    let mut next = |n: u32| {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed % n
    };
    let mut classes = 0;
    for _ in 0..12 {
        let mut counts = [0_u8; 34];
        let honours = 2 + next(3) as usize;
        let mut lone = Vec::new();
        while lone.len() < honours {
            let t = 27 + next(7) as u8;
            if !lone.contains(&t) {
                lone.push(t);
                counts[t as usize] = 1;
            }
        }
        let mut held = honours;
        while held < 13 {
            let t = next(27) as usize;
            if counts[t] < 3 {
                counts[t] += 1;
                held += 1;
            }
        }
        // The tile before a lone honour indicates it.
        let dora_of = lone[0];
        let indicator = match dora_of {
            27 => 30,
            31 => 33,
            t => t - 1,
        };
        let hand_str = notation(&counts);
        let mut indicated = [0_u8; 34];
        indicated[indicator as usize] = 1;
        let dora = notation(&indicated);
        let ctx = closed_in(Some(27), Some(28), true);
        let goals = goals_over(&hand_str, &[], &dora, ctx, DEFAULT_PLAN_HORIZON, true);
        let valued = goals.value();
        for entry in valued.plans() {
            for (cells, price) in priced_rows(entry) {
                if !has_class(&cells) {
                    continue;
                }
                classes += 1;
                let mut kept = [0_u8; 34];
                let mut mentsu = 0;
                let mut members: Vec<u8> = Vec::new();
                for cell in cells.iter().filter(|c| c.share != (0, 0)) {
                    match cell.node {
                        Node::Class(m) => {
                            let choices = member_choices(m, cell.share, cell.dist);
                            let Some(choice) = choices.first() else {
                                panic!("{hand_str}: {cell:?} {cells:?}");
                            };
                            for (&t, s) in m.iter().zip(choice) {
                                kept[t as usize] += u8::from(*s != (0, 0));
                            }
                            mentsu += cell.share.0;
                            members.extend(m);
                        }
                        node => {
                            for (k, c) in kept.iter_mut().zip(node.counts()) {
                                *k += c;
                            }
                        }
                    }
                }
                for block in &entry.goal.committed {
                    for (k, h) in kept.iter_mut().zip(block.held) {
                        *k += h;
                    }
                }
                let dora = dora_in(&kept, &crate::algo::situation::dora_of(&[indicator]));
                for o in &price.outcomes {
                    if o.yaku.iter().any(|y| y.yakuman()) {
                        continue;
                    }
                    assert_eq!(o.dora, dora, "{hand_str} {o:?}");
                    let theirs = o
                        .yaku
                        .iter()
                        .filter(|y| matches!(y, Yaku::Yakuhai(t) if members.contains(t)))
                        .count();
                    assert!(theirs <= usize::from(mentsu), "{hand_str} {o:?}");
                }
            }
        }
    }
    assert!(classes > 0);
}

#[test]
#[ignore = "slow"]
fn a_yaku_goal_tree_folds_as_the_plain_one_does() {
    // Lone honours beside a yaku's tiles were one row per choice
    // of which pairs. Folded, the yaku tree's rows are fewer and
    // the goal is worth what it was: its odds are the whole
    // hand's, and its class rows are priced as the rows they
    // fold.
    let closed = closed_in(None, None, true);
    let mut classes = 0;
    for hand_str in ["234m56p25s123457z", "249m117p4s123456z"] {
        let folded = goals_over(hand_str, &[], "", closed, DEFAULT_PLAN_HORIZON, true);
        let unfolded = goals_over(hand_str, &[], "", closed, DEFAULT_PLAN_HORIZON, false);
        let (folded, unfolded) = (folded.value(), unfolded.value());
        for entry in folded.plans().iter().filter(|e| e.goal.yaku.is_some()) {
            let rows = priced_rows(entry);
            if !rows.iter().any(|(cells, _)| has_class(cells)) {
                continue;
            }
            classes += 1;
            let other = unfolded
                .plans()
                .iter()
                .find(|e| e.goal.yaku == entry.goal.yaku)
                .unwrap();
            assert_eq!(entry.goal.odds, other.goal.odds);
            assert!(rows.len() < priced_rows(other).len(), "{hand_str}");
            priced_as_folded_rows(entry, other);
            let (f, u) = (entry.ev(), other.ev());
            assert!(
                (f - u).abs() < 1e-9 || (f / u - 1.).abs() < 0.05,
                "{hand_str} {:?}: {f} vs {u}",
                entry.goal.yaku
            );
        }
        // The dragons of ittsu(m)'s tree are one class, and land
        // each its own yakuhai, alike.
        if hand_str == "249m117p4s123456z" {
            let ranked = folded.ranked(&Policy::default());
            let ittsu = offered(&ranked, Yaku::Ittsu(0)).unwrap();
            let share = |t: u8| -> f64 {
                ittsu
                    .price
                    .outcomes
                    .iter()
                    .filter(|o| o.yaku.contains(&Yaku::Yakuhai(t)))
                    .map(|o| o.share)
                    .sum()
            };
            assert!(share(31) > 0.);
            assert!((share(31) - share(32)).abs() < 1e-9);
        }
    }
    assert!(classes >= 2);
}

/// The plain tree of `hand_str` on `turn`, folded as the CLI folds
/// it, and the options it is read with.
fn plain_tree(hand_str: &str, turn: u8) -> (crate::algo::structure::TileGroup, TreeOpts) {
    let tehai = hand(hand_str).unwrap();
    let draws = Draws::for_hand(&tehai, crate::algo::structure::draws_left(turn));
    let root = analyze_hand_slack(&tehai, 4, 1, ViewStyle::Refined, 0);
    let root = crate::algo::plan_view::fold_interchangeable(
        &root,
        draws,
        &crate::algo::plan_view::plain_role,
    );
    (root, TreeOpts::new(draws, false, 0))
}

/// Each subtree under the root plans of `root`, with the root
/// plan's odds, as the tree lists them unpriced.
fn root_subtrees(
    root: &crate::algo::structure::TileGroup,
    tree: TreeOpts,
) -> Vec<(f64, Subtree<'_>, TreeOpts)> {
    let views = tree.plan_views(root, None);
    let (per_view, exact) = scored_plans(&views, &root.goals, tree, &Outside::default(), None);
    let mut subs = Vec::new();
    for e in &exact {
        let row = Row::new(&views[e.view].nodes, &per_view[e.view][e.plan], tree);
        for sub in row.subtrees(&Outside::default(), None) {
            subs.push((e.odds, sub, row.below));
        }
    }
    subs
}

#[test]
fn a_nested_plan_is_scored_as_the_hand_it_completes() {
    // 234m567p11s45s668p: under [234m] 566678p→2m:1 <11s> (45s),
    // [567p] 668p→1m:1 keeps a spare 6p beside the hand's other
    // cells, which hold no tile to cut: read as the hand it
    // completes it is 57% of the group's best, and 65% on its own
    // cells, where the rest of the hand's room is out of sight.
    let (root, tree) = plain_tree("234m567p11s45s668p", 6);
    let (_, sub, below) = root_subtrees(&root, tree)
        .into_iter()
        .find(|(_, sub, _)| sub.share == (2, 0))
        .unwrap();
    let views = below.plan_views(sub.group, Some(sub.share));
    let ratio = |outside: &Outside| {
        let (per_view, exact) = scored_plans(&views, &[sub.share], below, outside, None);
        let best = exact[0].odds;
        let held = hand("668p").unwrap();
        let e = exact
            .iter()
            .find(|e| {
                views[e.view]
                    .nodes
                    .iter()
                    .zip(&per_view[e.view][e.plan].shares)
                    .any(|(n, &s)| n.counts() == held && s == (1, 0))
            })
            .unwrap();
        (100. * e.odds / best).round()
    };
    assert!((ratio(&sub.outside) - 57.).abs() < 0.5);
    assert!((ratio(&Outside::default()) - 65.).abs() < 0.5);
}

#[test]
fn held_blocks_join_a_nested_plans_hand() {
    // Read for yakuhai(C), 234m566678p45s77z holds 777z back: its
    // tree is the rest, drawing only what the triplet leaves it. The
    // nested plans of 5678p→1m are scored with the triplet beside
    // them and the row's other cells, all from the whole wall, which
    // comes with the cells outside whether the row is priced or not.
    let closed = closed_in(None, None, true);
    let goals = goals_over(
        "234m566678p45s77z",
        &["yakuhai(C)"],
        "",
        closed,
        DEFAULT_PLAN_HORIZON,
        true,
    );
    let valued = goals.value();
    let entry = valued
        .plans()
        .iter()
        .find(|e| e.goal.yaku == Some(Yaku::Yakuhai(33)))
        .unwrap();
    assert_eq!(entry.outside.cells.len(), 1);
    assert!(entry.outside.wall.is_some());
    let mut pinned = Vec::new();
    for e in &entry.exact {
        let row = Row::new(
            &entry.views[e.view].nodes,
            &entry.per_view[e.view][e.plan],
            entry.tree,
        );
        for sub in row.subtrees(&entry.outside, None) {
            assert!(sub.outside.cells.iter().any(|c| c.block.is_some()));
            let views = row.below.plan_views(sub.group, Some(sub.share));
            let odds = |outside: &Outside, price: Option<&PriceCtx>| {
                let (_, exact) = scored_plans(&views, &[sub.share], row.below, outside, price);
                let mut odds: Vec<((usize, usize), f64)> =
                    exact.iter().map(|e| ((e.view, e.plan), e.odds)).collect();
                odds.sort_by_key(|o| o.0);
                odds
            };
            let held = odds(&sub.outside, None);
            assert_eq!(held, odds(&sub.outside, Some(&entry.price)));
            // Without the triplet beside them the plans read
            // otherwise: it takes a slot of the hand's room.
            let bare = Outside {
                cells: sub
                    .outside
                    .cells
                    .iter()
                    .filter(|c| c.block.is_none())
                    .copied()
                    .collect(),
                wall: None,
            };
            assert_ne!(held, odds(&bare, None));
            if sub.group.tiles == tiles_of(&hand("5678p").unwrap()) {
                pinned.extend(held.iter().map(|o| o.1));
            }
        }
    }
    // Its two readings, as measured when pinned.
    assert_eq!(pinned.len(), 2, "{pinned:?}");
    for odds in pinned {
        assert!((odds - 0.101_170_086).abs() < 1e-8, "{odds}");
    }
}

#[test]
fn under_a_row_that_cannot_complete_a_subtree_reads_its_own_cells() {
    // 3789m223p9s12567z, six tiles out: some rows hold 12567z→2m+1p:5,
    // past the exact limit, and read 0%. The hand they belong to
    // cannot complete in the model, so their subtrees are scored on
    // their own cells and keep an order: the (23p) ryanmen above the
    // (22p) pair, both with odds.
    let (root, tree) = plain_tree("3789m223p9s12567z", 6);
    let mut checked = 0;
    for (odds, sub, below) in root_subtrees(&root, tree) {
        if odds > 0. || sub.share != (1, 0) || sub.group.tiles != tiles_of(&hand("223p").unwrap()) {
            continue;
        }
        let views = below.plan_views(sub.group, Some(sub.share));
        let (per_view, exact) = scored_plans(&views, &[sub.share], below, &sub.outside, None);
        assert!(exact.iter().all(|e| e.odds > 0.));
        let first = &views[exact[0].view].nodes[per_view[exact[0].view][exact[0].plan]
            .shares
            .iter()
            .position(|&s| s == (1, 0))
            .unwrap()];
        assert_eq!(first.counts(), hand("23p").unwrap());
        checked += 1;
    }
    assert!(checked > 0);
}

/// The situation `fields` describe.
fn situation_of(fields: crate::algo::situation::Fields<'_>) -> Situation {
    fields.parse().unwrap()
}

#[test]
fn one_draw_from_one_wall_reads_the_same_odds_as_the_exact_search() {
    // Tenpai after the cut, with one draw left: the chance is the
    // live waits over the unseen tiles, which both analyses must
    // read off the same wall — dora indicator and visible tiles
    // struck. 369s: 3s less its indicator, 6s less one held and
    // one shown, 9s less one shown: 8 of 119.
    use crate::algo::discard_ev::{Request, analyze};
    let fields = crate::algo::situation::Fields {
        hand: "234m456p678s22p45s1z",
        visible: "6s9s",
        dora_indicators: "3s",
        red_fives: [1; 3],
        draws_left: Some(1),
        ..Default::default()
    };
    let situation = situation_of(fields);
    let options = Options {
        closed: true,
        ..Options::default()
    };
    let goals = Goals::new(&situation, 4, 1, &options, false, 0).unwrap();
    let value = goals.plain().odds.unwrap();
    let report = analyze(&Request {
        horizon: Some(1),
        ..Request::of(&fields)
    })
    .unwrap();
    assert!((value - 8. / 119.).abs() < 1e-12, "{value}");
    assert!(
        (report.best_win_probability - value).abs() < 1e-12,
        "{} vs {value}",
        report.best_win_probability
    );
}

#[test]
fn a_yaku_whose_tiles_are_all_seen_cannot_be_asked_for() {
    let situation = |visible| {
        situation_of(crate::algo::situation::Fields {
            hand: "123m456p78s11s567z",
            visible,
            red_fives: [1; 3],
            draws_left: Some(12),
            ..Default::default()
        })
    };
    let options = Options {
        closed: true,
        yaku: vec!["yakuhai(C)".to_owned()],
        yaku_slack: 4,
        ..Options::default()
    };
    Goals::new(&situation(""), 4, 1, &options, false, 0).unwrap();
    assert_eq!(
        Goals::new(&situation("777z"), 4, 1, &options, false, 0).unwrap_err(),
        GoalsError::Yaku(YakuArgError::Unreachable("yakuhai(C)".to_owned()))
    );
}

#[test]
fn a_pool_smaller_than_the_draws_left_is_drawn_whole() {
    let situation = situation_of(crate::algo::situation::Fields {
        hand: "234m567p11s45s668p",
        pool: Some("36s9p1z"),
        red_fives: [1; 3],
        draws_left: Some(12),
        ..Default::default()
    });
    assert_eq!(situation.draws().horizon, 4);
    let goals = Goals::new(&situation, 4, 1, &Options::default(), false, 0).unwrap();
    let odds = goals.plain().odds.unwrap();
    // All four drawn: 9p finishes 78p, and 3s or 6s the 45s.
    assert!((odds - 1.).abs() < 1e-12, "{odds}");
}
