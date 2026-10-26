//! The reading list's rules, asserted on data. The CLI's tests
//! assert the same rules on rendered text.

use super::*;
use crate::algo::plan_view::TreeOpts;
use crate::algo::structure::{DEFAULT_PLAN_HORIZON, Draws, ViewStyle, analyze_hand_slack};
use crate::algo::yaku::{Context, Yaku};
use crate::hand::hand;

/// Every goal of a closed, dora-blind hand at the default
/// horizon, as the CLI builds them.
fn goals(hand_str: &str, yaku: &[&str]) -> Goals {
    let tehai = hand(hand_str).unwrap();
    let tree = TreeOpts {
        draws: Draws::for_hand(&tehai, DEFAULT_PLAN_HORIZON),
        all_views: false,
        slack: 0,
        budget: 0,
    };
    let situation = Situation {
        ctx: Context {
            closed: true,
            seat: None,
            round: None,
        },
        dora_indicators: Vec::new(),
        yaku: yaku.iter().map(|&y| y.to_owned()).collect(),
        yaku_slack: 4,
        view_style: ViewStyle::Refined,
    };
    let root = analyze_hand_slack(&tehai, 4, 1, ViewStyle::Refined, 0);
    Goals::new(&tehai, root, 4, 1, &situation, tree).unwrap()
}

fn tiles(s: &str) -> Vec<u8> {
    crate::algo::structure::tiles_of(&hand(s).unwrap())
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
    assert_eq!(ranked.readings.len(), 1);
    let best = &ranked.readings[0];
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
    assert!(lax.readings.len() > 1);
}

#[test]
fn one_reading_is_not_listed_twice_at_two_prices() {
    // The sanshoku goal's tree and the junchan goal's
    // arrangement both read the same five blocks.
    let goals = goals("123m789m123p99p35s", &[]);
    let valued = goals.value();
    let ranked = valued.ranked(&Policy::default());
    let same = ranked
        .readings
        .iter()
        .filter(|r| r.acceptance().0 == tiles("12s") && lands(r, Yaku::Junchan))
        .count();
    assert_eq!(same, 1);
}

#[test]
fn the_readings_of_the_hand_sum_to_its_ev() {
    let mut goals = goals("1113m789p123s99s2m", &[]);
    goals.goals.retain(|g| g.yaku.is_none());
    let valued = goals.value();
    let ranked = valued.ranked(&Policy::default());
    let total: f64 = ranked.readings.iter().map(Reading::ev).sum();
    assert!(ranked.readings.len() > 1);
    assert!((total - ranked.hand_ev).abs() < 1e-9);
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
        .readings
        .iter()
        .find(|r| r.goal().yaku == Some(Yaku::Ittsu(0)))
        .unwrap();
    assert_eq!(ittsu.acceptance(), (tiles("9m"), 4));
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
    let done = ranked.readings.iter().find(|r| r.distance() == 0).unwrap();
    assert!(!lands(done, Yaku::Pinfu));
    let pinfu: Vec<&Reading<'_>> = ranked
        .readings
        .iter()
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
    let best = ranked.readings[0].price().best();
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
    let chinitsu: Vec<&Reading<'_>> = ranked
        .readings
        .iter()
        .filter(|r| r.goal().yaku == Some(Yaku::Chinitsu(0)))
        .collect();
    assert_eq!(chinitsu.len(), 1);
    let Reading::Reduced { goal, entry, price } = chinitsu[0] else {
        panic!("{:?}", chinitsu[0]);
    };
    assert_eq!(goal.cut, tiles("11p5s"));
    assert!(entry.exact.len() > 1);
    assert!((price.ev - entry.ev()).abs() < 1e-9);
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
        .readings
        .iter()
        .find_map(|r| match r {
            Reading::Blocks { goal, reading }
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
        .readings
        .iter()
        .find(|r| r.goal().yaku == Some(Yaku::Tanyao))
        .unwrap();
    assert_eq!(tanyao.distance(), u16::from(plain.goal.distance) + 1);
    let at_distance: Vec<f64> = ranked
        .readings
        .iter()
        .filter(|r| r.goal().yaku.is_none() && r.distance() == u16::from(plain.goal.distance))
        .map(Reading::ev)
        .collect();
    let weakest = at_distance.iter().copied().fold(f64::INFINITY, f64::min);
    let best = at_distance.iter().copied().fold(0., f64::max);
    assert!(tanyao.ev() >= weakest);
    assert!(weakest < best);

    // The goal view offers the same goals the list does.
    let shown = valued.ranked_goals(&Policy::default());
    for g in &shown.goals {
        assert!(
            ranked
                .readings
                .iter()
                .any(|r| std::ptr::eq(r.goal(), g.goal))
        );
    }
    assert!((shown.hand_ev - ranked.hand_ev).abs() < 1e-9);

    // A cap keeps the best of each goal, and says it cut.
    let capped = valued.ranked(&Policy {
        per_goal_cap: Some(1),
        ..Policy::default()
    });
    assert!(capped.truncated);
    assert!(!ranked.truncated);
    let plain_kept = capped
        .readings
        .iter()
        .filter(|r| r.goal().yaku.is_none())
        .count();
    assert_eq!(plain_kept, 1);
}

/// The best outcome of the hand's best reading.
fn best_outcome(hand_str: &str) -> Outcome {
    let goals = goals(hand_str, &[]);
    let valued = goals.value();
    let ranked = valued.ranked(&Policy::default());
    ranked.readings[0].price().best().clone()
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
            .readings
            .iter()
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
            .readings
            .iter()
            .all(|r| !lands(r, Yaku::Sanankou) && !lands(r, Yaku::Suuankou))
    );
}
