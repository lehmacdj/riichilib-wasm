use super::*;
use crate::hand::hand_with_aka;

fn request(hand: &str, pool: &str, horizon: u8) -> Request {
    Request {
        hand: hand.into(),
        pool: Some(pool.into()),
        horizon: Some(horizon),
        max_nodes: 4096,
        ..Request::default()
    }
}

fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-8, "{a} != {b}");
}

fn candidate<'a>(report: &'a Report, discard: &str) -> &'a Candidate {
    report
        .candidates
        .iter()
        .find(|c| c.discard == discard)
        .unwrap()
}

#[test]
fn exact_one_draw_and_zero_payoff_floor() {
    let r = analyze(&request("123m123p123s11z45s9m", "36s2z", 1)).unwrap();
    let c = candidate(&r, "9m");
    close(c.win_probability, 2. / 3.);
    assert_eq!(c.shanten, 0);
    assert_eq!(c.ukeire, 2);
    close(c.cumulative_win_probability[0], c.win_probability);
    close(c.ev, c.win_probability * c.mean_win_points);
    assert!(c.nodes.iter().any(|b| b.status == Status::NoWin));
}

fn conservation(report: &Report) {
    for c in &report.candidates {
        close(c.win_probability + c.no_win_probability, 1.);
        close(
            *c.cumulative_win_probability.last().unwrap(),
            c.win_probability,
        );
        for node in &c.nodes {
            close(
                node.winning_mass * node.mean_win_points,
                node.ev_contribution,
            );
            assert!(node.winning_mass <= node.path_probability + 1e-9);
            if node.children.is_empty() {
                continue;
            }
            let children: Vec<_> = node.children.iter().map(|&i| &c.nodes[i]).collect();
            close(
                children.iter().map(|b| b.path_probability).sum(),
                node.path_probability,
            );
            close(
                children.iter().map(|b| b.winning_mass).sum(),
                node.winning_mass,
            );
            close(
                children.iter().map(|b| b.ev_contribution).sum(),
                node.ev_contribution,
            );
            let mut x = node.x;
            for child in children {
                close(child.x, x);
                x += child.winning_mass;
            }
        }
    }
}

#[test]
fn tree_conserves_probability_ev_and_display_caps_do_not_change_results() {
    let mut req = request("123m123p123s11z45s9m", "336s22z", 3);
    let full = analyze(&req).unwrap();
    conservation(&full);
    req.max_nodes = 1;
    let grouped = analyze(&req).unwrap();
    conservation(&grouped);
    for (a, b) in full.candidates.iter().zip(&grouped.candidates) {
        assert_eq!(a.discard, b.discard);
        close(a.ev, b.ev);
        close(a.win_probability, b.win_probability);
        assert_eq!(b.nodes.len(), 1);
        if b.win_probability > 0. {
            assert!(b.nodes[0].grouped);
        }
    }
}

// Independent un-memoized history enumeration. It considers each physical
// copy separately, has no shanten pruning, and independently selects actions.
fn oracle(engine: &Engine, hand: Counts, pool: Counts, remaining: u8) -> f64 {
    if remaining == 0 {
        return 0.;
    }
    let mut sum = 0.;
    for draw in 0..37 {
        for _copy in 0..pool[draw] {
            let mut next_pool = pool;
            let mut next_hand = hand;
            next_pool[draw] -= 1;
            next_hand[draw] += 1;
            let mut best = engine.score(&next_hand, draw).unwrap_or(0.);
            if remaining > 1 {
                for discard in 0..37 {
                    if next_hand[discard] == 0 {
                        continue;
                    }
                    next_hand[discard] -= 1;
                    best = best.max(oracle(engine, next_hand, next_pool, remaining - 1));
                    next_hand[discard] += 1;
                }
            }
            sum += best;
        }
    }
    sum / f64::from(count(&pool))
}

#[test]
fn adaptive_bellman_values_match_independent_history_enumeration() {
    let req = request("123m123p123s11z45s9m", "36s22z", 2);
    let (hand, pool, _, engine) = prepare(&req).unwrap();
    let report = analyze(&req).unwrap();
    for c in &report.candidates {
        let mut kept = hand;
        kept[c.discard_id as usize] -= 1;
        close(c.ev, oracle(&engine, kept, pool, report.horizon));
    }
}

#[test]
fn misses_deplete_the_pool_and_discard_does_not_return_to_it() {
    let req = request("123m123p123s11z45s9m", "366s2z", 2);
    let report = analyze(&req).unwrap();
    let c = candidate(&report, "9m");
    // There is only one nonwinning copy. Two draws guarantee a win.
    close(c.win_probability, 1.);
    close(c.cumulative_win_probability[0], 0.75);
    assert_eq!(report.unseen_tiles, 4);
    conservation(&report);
}

#[test]
fn winning_tile_dora_red_fives_and_dealer_scoring() {
    let mut req = request("123m123p123s11z46s9m", "50s", 1);
    let (_, _, _, engine) = prepare(&req).unwrap();
    let mut hand = hand_with_aka("123m123p123s11z456s").unwrap();
    let ordinary = engine.score(&hand, 22).unwrap();
    hand[22] -= 1;
    hand[36] += 1;
    assert!(engine.score(&hand, 36).unwrap() > ordinary);
    req.dora_indicators = "4s".into();
    let (_, _, _, with_dora) = prepare(&req).unwrap();
    assert!(with_dora.score(&hand, 36).unwrap() > engine.score(&hand, 36).unwrap());
    req.seat = Some("E".into());
    let (_, _, _, dealer) = prepare(&req).unwrap();
    assert!(dealer.score(&hand, 36).unwrap() > with_dora.score(&hand, 36).unwrap());
}

#[test]
fn special_hands_are_scored() {
    let pairs = analyze(&request("11m22m33p44p55s66s7z9m", "7z1p", 1)).unwrap();
    close(candidate(&pairs, "9m").win_probability, 0.5);
    let orphans = analyze(&request("19m19p19s1234567z5m", "1m2p", 1)).unwrap();
    let c = candidate(&orphans, "5m");
    close(c.win_probability, 0.5);
    close(c.mean_win_points, 32000.);
}

#[test]
fn red_and_ordinary_fives_are_separate_discard_choices() {
    let r = analyze(&request("123m123p123s11z50s9m", "46s", 1)).unwrap();
    assert!(r.candidates.iter().any(|c| c.discard == "0s"));
    assert!(r.candidates.iter().any(|c| c.discard == "5s"));
}

#[test]
fn invalid_requests_are_errors_not_panics_or_clamps() {
    for hand in [
        "11111m123p123s11z9m",
        "8z",
        "0z",
        "123m123",
        "m",
        "123m123p123s111z99m9m",
        "55550m",
        "💥",
    ] {
        assert!(analyze(&request(hand, "123m", 1)).is_err(), "{hand}");
    }
    let mut r = request("123m123p123s11z45s9m", "3s", 1);
    r.visible = "111z".into();
    analyze(&r).unwrap_err();
    r.visible.clear();
    r.dora_indicators = "1z1z1z".into();
    analyze(&r).unwrap_err();
    r.dora_indicators.clear();
    r.seat = Some("5z".into());
    analyze(&r).unwrap_err();
    r.seat = None;
    r.horizon = Some(7);
    analyze(&r).unwrap_err();
    analyze_json(r#"{"unexpected":true}"#).unwrap_err();
}

#[test]
fn a_complete_hand_reports_its_tsumo_and_ties_fall_to_the_shape() {
    let mut r = request("234m456p678s22p345s", "", 1);
    r.pool = None;
    assert!(analyze(&r).unwrap().tsumo_points.is_some_and(|p| p > 0.));
    r.hand = "1357m2468p1357s11z".into();
    let report = analyze(&r).unwrap();
    assert!(report.tsumo_points.is_none());
    close(report.best_win_probability, 0.);
    let keys: Vec<_> = report
        .candidates
        .iter()
        .map(|c| (c.shanten, std::cmp::Reverse(c.ukeire)))
        .collect();
    assert!(keys.is_sorted(), "{keys:?}");
}

#[test]
fn an_overfull_tile_names_where_its_copies_are() {
    let mut r = request("234m456p678s22p45s1z", "", 1);
    r.pool = None;
    r.dora_indicators = "2222p".into();
    let e = analyze(&r).unwrap_err().to_string();
    assert!(e.contains("2p: hand 2 + dora_indicators 4 = 6"), "{e}");
    assert!(!e.contains("red"), "{e}");
    r.dora_indicators.clear();
    r.hand = "234m400p678s22p45s1z".into();
    let e = analyze(&r).unwrap_err().to_string();
    assert!(e.contains("0p (red 5p): hand 2,"), "{e}");
    r.hand = "123m456p78s1199s5z".into();
    let e = analyze(&r).unwrap_err().to_string();
    assert!(e.contains("got 13 tiles"), "{e}");
}

#[test]
fn a_budget_below_its_cap_is_offered_as_the_way_out() {
    // The at-cap half (a budget at MAX_WORK is not offered to be
    // raised) needs a 10M-step search, too slow for the suite.
    let mut r = request("123m123p123s11z45s9m", "36s22z", 2);
    r.max_work = 1;
    assert!(
        analyze(&r)
            .unwrap_err()
            .to_string()
            .contains("raise max_work")
    );
}

#[test]
fn exhausted_budget_is_explicit_and_zero_win_is_valid() {
    let mut r = request("123m123p123s11z45s9m", "36s22z", 2);
    r.max_work = 1;
    assert!(analyze(&r).unwrap_err().to_string().contains("exceeded"));
    let report = analyze(&request("147m147p147s1234z5m", "2z", 1)).unwrap();
    close(report.best_win_probability, 0.);
    assert!(report.candidates.iter().all(|c| c.mean_win_draw.is_none()));
    conservation(&report);
}

#[test]
fn indicators_and_visible_tiles_are_removed_from_default_pool() {
    let mut r = Request {
        hand: "123m123p123s11z45s9m".into(),
        horizon: Some(1),
        ..Request::default()
    };
    let a = analyze(&r).unwrap();
    r.visible = "6s".into();
    r.dora_indicators = "3s".into();
    let b = analyze(&r).unwrap();
    assert_eq!(a.unseen_tiles - b.unseen_tiles, 2);
    assert_eq!(candidate(&a, "9m").ukeire - candidate(&b, "9m").ukeire, 2);
}

#[test]
fn a_non_shanten_reducing_red_draw_changes_the_next_discard() {
    let r = analyze(&request("123m123p123s11z45s9m", "03s6s2z", 2)).unwrap();
    let c = candidate(&r, "9m");
    let red_draw = c
        .nodes
        .iter()
        .find(|n| n.depth == 1 && n.draw.as_deref() == Some("0s"))
        .unwrap();
    assert_eq!(red_draw.discard.as_deref(), Some("5s"));
    assert!(red_draw.mean_win_points > 4000.);
}

#[test]
fn branches_say_where_the_cut_leaves_the_hand() {
    let r = analyze(&request("123m123p123s11z45s9m", "03s6s2z", 2)).unwrap();
    let c = candidate(&r, "9m");
    assert_eq!(c.nodes[0].shanten, Some(0));
    assert_eq!(c.nodes[0].ukeire, c.ukeire);
    for node in &c.nodes[1..] {
        assert_eq!(node.shanten.is_none(), node.status == Status::Win);
        assert_eq!(node.ukeire, ukeire(&node.improving_tiles));
    }
    // 0s for 5s keeps the 45s wait on the one 3s and 6s left.
    let red = c
        .nodes
        .iter()
        .find(|n| n.draw.as_deref() == Some("0s"))
        .unwrap();
    assert_eq!(red.shanten, Some(0));
    assert_eq!(red.ukeire, 2);
}

fn auto(hand: &str, pool: &str) -> Request {
    Request {
        horizon: None,
        ..request(hand, pool, 1)
    }
}

#[test]
fn a_missing_horizon_is_the_fewest_draws_that_win_plus_one() {
    let r = analyze(&auto("123m123p123s11z45s9m", "36s22z")).unwrap();
    assert_eq!(r.horizon, 2);
    let choice = r.horizon_choice.unwrap();
    assert_eq!((choice.nearest_shanten, choice.exceeded), (0, vec![]));
    assert!(r.request.horizon.is_none());
    assert!(r.best_win_probability > 0.);
    // A 3-shanten hand wins on its fourth draw at the soonest; a
    // pool of four holds no draw to spare.
    let r = analyze(&auto("1357m2468p1357s11z", "2468m")).unwrap();
    assert_eq!(r.horizon, 4);
    assert_eq!(r.horizon_choice.unwrap().nearest_shanten, 3);
}

#[test]
fn a_missing_horizon_drops_the_spare_draw_when_it_does_not_fit() {
    let explicit = analyze(&request("123m123p123s11z45s9m", "36s22z", 1)).unwrap();
    let mut r = auto("123m123p123s11z45s9m", "36s22z");
    r.max_work = explicit.work;
    let report = analyze(&r).unwrap();
    assert_eq!(report.horizon, 1);
    assert_eq!(report.horizon_choice.unwrap().exceeded, vec![2]);
    close(report.best_win_probability, explicit.best_win_probability);
    r.max_work = explicit.work - 1;
    let e = analyze(&r).unwrap_err();
    assert!(e.downcast_ref::<OutOfReach>().is_some(), "{e}");
    let e = e.to_string();
    assert!(e.contains("at least 1 own draw to win"), "{e}");
    assert!(e.contains(&format!("max_work={}", r.max_work)), "{e}");
    assert!(e.contains("raise max_work"), "{e}");
}

#[test]
fn a_hand_too_far_to_win_is_refused_before_searching() {
    // Six-shanten after any discard: seven draws, past MAX_HORIZON.
    let mut r = auto("1457m258p369s1357z", "");
    r.pool = None;
    let e = analyze(&r).unwrap_err();
    assert!(e.downcast_ref::<OutOfReach>().is_some(), "{e}");
    assert!(e.to_string().contains("at least 7 own draws"), "{e}");
}

#[test]
fn no_search_goes_past_the_draws_available() {
    let left = |hand: &str, draws_left: u8| {
        let mut r = auto(hand, "");
        r.pool = None;
        r.draws_left = Some(draws_left);
        analyze(&r).unwrap()
    };
    // Tenpai: one draw to win and one to spare, if they are left.
    assert_eq!(left("234m456p678s22p45s1z", 6).horizon, 2);
    assert_eq!(left("234m456p678s22p45s1z", 1).horizon, 1);
    // Three-shanten with three draws left: no discard can win, and
    // the report says so rather than searching draws there are not.
    let r = left("1357m2468p1357s11z", 3);
    assert_eq!(r.horizon, 3);
    assert!(r.best_win_probability <= 0.);
    assert_eq!(r.horizon_choice.unwrap().nearest_shanten, 3);
    // With none left a complete hand is still complete.
    let r = left("234456m123p789s11z", 0);
    assert_eq!(r.horizon, 0);
    assert!(r.tsumo_points.is_some());
    assert!(r.candidates.iter().all(|c| c.win_probability <= 0.));
    // A pool too small is the same limit.
    let r = analyze(&auto("1357m2468p1357s11z", "246m")).unwrap();
    assert_eq!(r.horizon, 3);
    assert!(r.best_win_probability <= 0.);
    // An explicit horizon past the draws left asks for draws the
    // hand does not have.
    let mut r = request("234m456p678s22p45s1z", "", 2);
    r.pool = None;
    r.draws_left = Some(1);
    let e = analyze(&r).unwrap_err().to_string();
    assert_eq!(e, "horizon asks for 2 own draws but only 1 is left");
}

#[test]
fn draws_left_are_echoed_only_when_asked() {
    let mut r = request("234m456p678s22p45s1z", "", 1);
    r.pool = None;
    let json = serde_json::to_string(&analyze(&r).unwrap()).unwrap();
    assert!(!json.contains("draws_left"), "{json}");
    r.draws_left = Some(12);
    let json = serde_json::to_string(&analyze(&r).unwrap()).unwrap();
    assert!(json.contains(r#""draws_left":12"#), "{json}");
    let back: Request = serde_json::from_str(&serde_json::to_string(&r).unwrap()).unwrap();
    assert_eq!(back.draws_left, Some(12));
    // A hand has at most turn 1's seventeen.
    r.draws_left = Some(18);
    let e = analyze(&r).unwrap_err().to_string();
    assert_eq!(e, "draws_left must be at most 17, turn 1's");
}

#[test]
fn an_unknown_wind_is_nobodys() {
    let score = |hand: &str, winning, seat: Option<&str>, round: Option<&str>| {
        let mut req = request(hand, "", 1);
        req.pool = None;
        req.seat = seat.map(Into::into);
        req.round = round.map(Into::into);
        let (_, _, _, engine) = prepare(&req).unwrap();
        engine
            .score(&hand_with_aka(hand).unwrap(), winning)
            .unwrap()
    };
    // East triplet, won on 3s: a yakuhai only once a wind is east.
    let triplet = "111z234m567p88s345s";
    let blind = score(triplet, 20, None, None);
    close(blind, score(triplet, 20, Some("W"), Some("W")));
    assert!(score(triplet, 20, None, Some("E")) > blind);
    // South pair, won on 4s: pair fu only once a wind is south.
    let pair = "111m456p789s234s22z";
    let blind = score(pair, 21, None, None);
    close(blind, score(pair, 21, Some("W"), Some("W")));
    assert!(score(pair, 21, Some("S"), None) > blind);
}
