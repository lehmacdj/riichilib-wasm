use clap::{Parser, ValueEnum};
use riichi::algo::structure::{
    Block, GoalShape, MAX_EXACT_DISTANCE, Node, PlainShape, Plan, PlanScorer, TileGroup, View,
    ViewStyle, analyze_hand_slack, analyze_hand_with_live, cell_wait_equivalent,
    enumerate_plans_multi, node_wait_equivalent, shape_completion, shape_distance,
    shape_stats_with_live, unseen_of,
};
use riichi::algo::yaku::{ConstrainedShape, Context, Yaku, count_dora, points};
use riichi::hand::hand;
use std::cmp::Ordering;
use std::fmt::Write as _;
use std::io::{self, IsTerminal};

const DETAIL_LINE_INDENT: &str = "  ";

const LEGEND: &str = "\
LEGEND:
  Brackets name a block's target — [ ] ( ) work toward a mentsu,
  < > { } toward a pair — and straight brackets are complete
  while curved ones are still forming, so a block's share and
  distance are implied by its token alone:
    [234m] [555m]  complete mentsu
    <55m>          complete pair
    (46m) (55m)    one tile from a mentsu (taatsu / pair as
                   kotsu seed)
    (5m)           lone tile committed to a mentsu, two away
    {5m} {46m}     one tile from a pair (lone tile pairing up /
                   taatsu pairing one tile, sparing the other)
    5m             lone tile claiming no target (uncommitted
                   contexts only)
    ~46m ~5m       cut: tiles contributing nothing
  Group          tiles whose shanten-optimal interpretations overlap;
                 each View is one interpretation (or, by default, a
                 cluster of interpretations with their shared blocks
                 factored out and disagreements nested as sub-groups;
                 pass --flat for one view per interpretation). The
                 group keeps every view's potential at once, so its
                 acceptance is at least as wide as any single view's.
                 Views that only arise because cutting the tiles is
                 optimal are hidden; pass --all-views to show them.
                 A group whose only visible reading is one block
                 renders as that block's token with the group's
                 goals and stats.
  goals cut|2m|2m+1p:1
                 valid (mentsu, pair) shares this group may contribute
                 to its parent; several can be optimal simultaneously.
                 ':N' marks a share N tiles away (omitted when 0);
                 the group's own distance is the smallest of them.
                 'cut' means the group contributes nothing
  Plan           one jointly feasible split of a goal across the
                 sibling shapes of a view; each cell assigns one
                 share to one sibling: block cells carry it in
                 their brackets, group cells annotate it
                 (2355779s→2m:2). The shares
                 sum to the goal — so a share on one sibling is only
                 ever reachable in the combinations shown — and the
                 line ends with the plan's committed acceptance
                 (widest first). Plans belong to a view (one block
                 reading of the tiles); when several views survive,
                 their plans are listed together in view order —
                 rows name their shapes, so each stands alone.
                 By default (--mode=plan) each plan is its own
                 subtree: every group below is committed to its
                 share (Group: 55779s →1m+1p:1), with views,
                 sub-plans
                 and stats filtered to that choice; a committed
                 group left with one single-block reading renders
                 as that block's token. Shapes resolving
                 into more than one block, or two or more tiles from
                 their share, expand into subtrees; complete, cut
                 and one-away single-block shapes are summarized by
                 the plan line alone, and a shape whose subtree
                 would hold a single plan is pre-expanded: that
                 plan's cells replace the shape's cell in the
                 parent row (pass --all-views to expand
                 everything). --mode=shape omits plans and follows
                 the shapes instead: each group renders once with
                 all of its views uncommitted — the structural
                 complement to the plan tree
  Value          the goals the hand can aim at, best expected
                 value first: the plain shape goal, plus each
                 yaku whose restricted hand is within
                 --yaku-slack tiles of it. A yaku goal is the
                 ordinary analysis of the hand with the tiles it
                 forbids struck out, so 'away' is the price of
                 aiming at it. 'odds' is that goal's best plan
                 completing within the draws left, 'ev' is odds
                 times points. Goals beating the plain goal get
                 their own tree below. Value is blind to what it
                 has not been told: no --dora means no dora, and
                 toitoi, pinfu, ittsu and the sanshoku family
                 are not modelled at all, so every figure
                 is a floor. --no-value ranks on speed alone.
                 A yakuhai goal holds its triplet out of the tree
                 and asks the rest of the hand for one mentsu
                 fewer, so its 'away' counts both parts. Chanta
                 and junchan constrain which blocks may be built
                 rather than which tiles may be held: their
                 distance is exact, but the ordinary
                 decomposition would plan blocks they forbid, so
                 they are priced without odds and left unranked
                 rather than estimated. Only a full hand — 13
                 tiles, or 14 before the discard — is valued: a
                 shorter hand is a fragment with no yaku to reach
                 and no points to name, so it is ranked on speed
                 alone
  acc=tiles×N    tiles that bring the shape closer to a goal share;
                 N counts live copies (4 minus copies already in
                 the hand)
  ≈N (--score)   how likely a cell is to reach its share in the
                 draws left, as the width of a one-draw-away wait
                 with the same odds: a cell needing one of four
                 live copies reads ≈4.0, so the scale is the
                 familiar four-tile kanchan and eight-tile
                 ryanmen. Cells one draw from their share are
                 skipped, since their number only restates their
                 live-copy count — 'all' shows them anyway
  % (--score)    the trailing % on a plan row is that plan's odds
                 against the best plan in the same group — a
                 ratio, not a probability: cells are scored as if
                 each had the draws to itself, so only the
                 comparison is sound. 'split' divides by the
                 group's total instead, so the column shares 100%
                 out across its exact plans; that reads the
                 concentration of the field, but is no more a
                 probability than the default, since the plans
                 overlap (several complete on the same draws) and
                 the set is only the plans on show, so the
                 numbers move as view and slack options change
                 what is listed. 'cumulative' multiplies each row
                 through the plans it is nested under, so a
                 nested row is quoted against the hand rather
                 than against its siblings
  --score list   the score entries are comma-separated and
                 independent: --score=split,all is the split
                 percentage with every cell annotated, and bare
                 --score means 'plans,cells'. --no-score (or
                 --score=none) shows neither column
  imp=tiles×N    tiles that don't shorten the path but strictly
                 widen the weighted acceptance (second-order
                 improvement)
  Plan+          an upside plan: a goal split one tile over the
                 optimal distance, shown because it explains part
                 of the imp bag. promo=tiles×N lists the
                 improvement draws that advance it while no exact
                 plan accepts them — the draws that make the plan
                 co-optimal. Each surviving Plan+ row covers at
                 least one promotion tile no earlier plan does,
                 and everything nested below it is exact: the one
                 tile of slack is a per-path budget (off by
                 default; --slack 1 turns it on)
  «1m:1»         an upgrade goal share: reachable only at the
                 parent's distance + 1, so pursuing it spends the
                 slack budget";

#[derive(Parser, Debug)]
#[command(author, version, about, after_help = LEGEND)]
struct Args {
    /// Hand string (e.g. 234456m123p789s11z)
    hand: String,

    /// Mentsu goal (default: derived from hand size, capped at 4)
    #[arg(long)]
    mg: Option<u8>,

    /// Pair goal (default: derived from hand size)
    #[arg(long)]
    pg: Option<u8>,

    /// One view per interpretation instead of factoring shared
    /// blocks out into nested groups
    #[arg(long)]
    flat: bool,

    /// Also show views that only exist because cutting the
    /// group's tiles is optimal (hidden by default)
    #[arg(long)]
    all_views: bool,

    /// Output organization: 'plan' branches by plan, each plan
    /// becoming a subtree whose groups are committed to their
    /// shares; 'shape' omits plans and renders each group once
    /// with all of its views
    #[arg(long, value_enum, default_value = "plan")]
    mode: Mode,

    /// Current turn, 1-18. Plans are ordered by how likely they
    /// are to complete in the draws you have left (18 - turn),
    /// so the turn decides whether a slow but wide shape has
    /// time to pay off: early, a lone tile two draws from a
    /// mentsu can outrank a narrow taatsu one draw away; late,
    /// it cannot
    #[arg(long, default_value_t = 6)]
    turn: u8,

    /// Which completion odds to show, as a comma-separated list
    /// attached with '=' (bare --score means 'plans,cells';
    /// 'none' or --no-score shows nothing). 'plans' is the trailing per-plan
    /// percentage, quoted against the best plan in the group;
    /// 'split' normalizes those percentages to sum to 100%
    /// within the group instead; 'cumulative' multiplies each
    /// plan's percentage through the plans it is nested under.
    /// 'cells' writes each cell more than one draw from its
    /// share as the width of a one-draw-away wait with the same
    /// odds, so the scale is the familiar four-tile kanchan and
    /// eight-tile ryanmen; 'all' annotates one-draw cells too,
    /// whose number is just their live-copy count
    #[arg(
        long,
        value_enum,
        value_delimiter = ',',
        num_args = 0..=1,
        // Without this a bare --score before the positional
        // hand would swallow it as the score list.
        require_equals = true,
        default_missing_values = ["plans", "cells"],
        conflicts_with = "no_score"
    )]
    score: Vec<ScoreKind>,

    /// Show no completion odds at all. The same as --score=none
    #[arg(long)]
    no_score: bool,

    /// Dora indicators, as tiles (e.g. --dora 3m5p). Without
    /// them the analysis is simply dora-blind: every plan is
    /// valued as if it held none
    #[arg(long)]
    dora: Option<String>,

    /// Value the hand as one you intend to open. Costs the
    /// riichi han the closed assumption grants, and scores the
    /// flushes one lower. Does not yet change completion odds —
    /// calls are not modelled
    #[arg(long)]
    open: bool,

    /// Seat wind (E/S/W/N). Without it the wind yaku are simply
    /// not candidates: the analysis is blind to them rather than
    /// guessing which wind scores
    #[arg(long)]
    seat: Option<String>,

    /// Round wind (E/S/W/N), as --seat
    #[arg(long)]
    round: Option<String>,

    /// Ignore value entirely and rank on speed alone, as when
    /// all that matters is reaching tenpai. Implied for a hand
    /// shorter than 13 tiles, which has no value to speak of
    #[arg(long)]
    no_value: bool,

    /// Analyse this yaku whatever it costs, bypassing the slack
    /// and value filters (e.g. --yaku chinitsu(s)). Repeatable;
    /// a bare 'honitsu' or 'chinitsu' means every suit
    #[arg(long)]
    yaku: Vec<String>,

    /// How many tiles over the plain goal's distance a yaku goal
    /// may cost before it is dropped unanalysed. Generous by
    /// design: cheap goals are filtered afterwards on value, so
    /// this only bounds the work
    #[arg(long, default_value_t = 4)]
    yaku_slack: u8,

    /// Slack budget for upside: interpretations and plans up to
    /// this many tiles over the optimal distance surface as
    /// upgrade goal shares («…») and Plan+ rows explaining
    /// improvement tiles. The budget is per root-to-leaf path.
    /// 0 (the default) restores exact-only output; capped at 1
    #[arg(long, default_value_t = 0)]
    slack: u8,
}

/// One entry of the `--score` list. The entries are
/// independent: 'plans' and 'cells' turn on separate columns,
/// and 'split' and 'cumulative' modify the plan percentage
/// (turning it on if it wasn't).
#[derive(ValueEnum, Debug, Clone, Copy, PartialEq, Eq)]
enum ScoreKind {
    /// Nothing. Wins over every other entry in the list
    None,
    /// The trailing per-plan percentage, each plan quoted
    /// against the best plan in the same group
    Plans,
    /// Normalize a group's plan percentages to sum to 100%
    /// instead of quoting them against its best plan
    Split,
    /// Multiply each plan's percentage through the plans it is
    /// nested under, so a nested row reads against the whole
    /// hand rather than against its siblings
    Cumulative,
    /// The odds of every cell more than one draw from its share
    Cells,
    /// As 'cells', and also the one-draw cells whose odds are
    /// just their live-copy count restated
    All,
}

/// The `--score` list resolved into what to render. The default
/// is silence: no plan percentages, no cell odds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct Score {
    /// Whether plan rows carry a trailing percentage.
    plans: bool,
    /// Normalize a group's percentages to sum to 100% rather
    /// than quoting them against its best plan.
    split: bool,
    /// Carry each plan's percentage into the plans nested below
    /// it as a multiplier.
    cumulative: bool,
    /// The smallest distance-from-share a cell must be at to be
    /// annotated, or `None` to annotate no cells. One-draw cells
    /// are derivable — the number is the count of live copies —
    /// so they are noise unless asked for.
    cells: Option<u8>,
}

impl Score {
    fn from_kinds(kinds: &[ScoreKind]) -> Self {
        if kinds.contains(&ScoreKind::None) {
            return Self::default();
        }
        let mut score = Self::default();
        for kind in kinds {
            match kind {
                ScoreKind::None => unreachable!("handled above"),
                ScoreKind::Plans => score.plans = true,
                ScoreKind::Split => (score.plans, score.split) = (true, true),
                ScoreKind::Cumulative => (score.plans, score.cumulative) = (true, true),
                ScoreKind::Cells => score.cells = Some(score.cells.map_or(2, |d| d.min(2))),
                ScoreKind::All => score.cells = Some(1),
            }
        }
        score
    }

    /// Whether a cell that many draws from its share is worth
    /// annotating.
    fn annotates(self, dist: u8) -> bool {
        self.cells.is_some_and(|min| dist >= min)
    }
}

#[derive(ValueEnum, Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// Each plan becomes its own subtree; groups below are
    /// committed to their shares, filtering views, sub-plans
    /// and stats to the committed choice
    Plan,
    /// The tree follows the shapes: each group renders once
    /// with all of its views uncommitted and no plan lines
    Shape,
}

#[derive(Debug, Clone, Copy)]
struct ColorStyle {
    enabled: bool,
}

impl ColorStyle {
    fn detect() -> Self {
        Self {
            enabled: io::stdout().is_terminal(),
        }
    }

    #[cfg(test)]
    fn disabled() -> Self {
        Self { enabled: false }
    }

    fn emphasis(&self, text: impl AsRef<str>) -> String {
        self.paint("1", text)
    }

    fn positive(&self, text: impl AsRef<str>) -> String {
        self.paint("32", text)
    }

    fn neutral(&self, text: impl AsRef<str>) -> String {
        self.paint("2;36", text)
    }

    fn paint(&self, code: &str, text: impl AsRef<str>) -> String {
        let text = text.as_ref();
        if self.enabled {
            format!("\x1b[{code}m{text}\x1b[0m")
        } else {
            text.to_owned()
        }
    }
}

/// Default (mentsu, pair) goal for a shape of `count` tiles:
/// as many mentsu as fit, plus a pair when the remainder allows
/// working toward one.
/// Tiles in a hand between draws. Below this the hand is a
/// fragment: it cannot hold a yaku, so it has no value to rank.
const FULL_HAND: u8 = 13;

fn default_goal(count: u8) -> (u8, u8) {
    let mg = (count / 3).min(4);
    let pg = if count.is_multiple_of(3) { 0 } else { 1 };
    (mg, pg)
}

/// One goal the hand can aim at: the plain shape goal, or a
/// yaku goal, whose tiles are the hand restricted to what that
/// yaku can use. A restricted hand is a smaller hand, so its
/// distance is the price of aiming at the yaku and every other
/// number falls out of the ordinary analysis of it.
struct ValueGoal {
    yaku: Option<Yaku>,
    /// The tree that plans this goal, when one can be built.
    /// Absent for the yaku whose constraint is on block shape:
    /// their distance is exact, but the ordinary decomposition
    /// would plan blocks they forbid, so there is nothing
    /// honest to show below the table.
    root: Option<TileGroup>,
    /// Copies of each tile still out *and usable by this goal*.
    /// A yaku restricts the draws that help as much as the tiles
    /// already held, so its unusable tiles are dead: zero here.
    live: [u8; 34],
    /// A block held out of the analysis — the yakuhai triplet —
    /// and how many copies it still needs.
    committed: Option<(u8, u8)>,
    distance: u8,
    han: u8,
    points: i32,
    /// Completion odds of this goal's best exact plan, when
    /// there are plans to score.
    odds: Option<f64>,
    /// Named on the command line, so shown whatever it costs.
    forced: bool,
}

impl ValueGoal {
    fn name(&self) -> String {
        self.yaku.map_or_else(|| "plain".to_owned(), Yaku::name)
    }

    fn ev(&self) -> Option<f64> {
        Some(self.odds? * f64::from(self.points))
    }
}

/// The odds that a goal is reached within the horizon, as one
/// whole-hand recursion rather than a product over cells.
///
/// The plan trees score their cells independently, which is
/// right for ranking plans over the same cells — the error is
/// common to both sides — and wrong for ranking one goal
/// against another, because a distant goal has more unfinished
/// cells for the error to accumulate over. The value table
/// compares goals, so it asks the whole hand at once, and asks
/// every goal the same way: the only difference between a plain
/// goal and a chanta one is which [`GoalShape`] measures the
/// distance.
fn goal_odds(
    shape: &mut dyn GoalShape,
    counts: &[u8; 34],
    share: (u8, u8),
    opts: RenderOpts,
) -> f64 {
    shape_completion(shape, counts, share, &opts.live, opts.unseen, opts.horizon)
}

/// Every goal worth pricing: the plain one, plus each yaku whose
/// restricted hand is within `yaku_slack` tiles of the plain
/// distance, plus any named on the command line however far off
/// they are.
fn value_goals(
    tehai: &[u8; 34],
    plain: TileGroup,
    mg: u8,
    pg: u8,
    style: ViewStyle,
    args: &Args,
    opts: RenderOpts,
) -> Vec<ValueGoal> {
    let wind = |name: &Option<String>| -> Option<u8> {
        let counts = hand(name.as_deref()?).ok()?;
        (27..31).find(|&t| counts[t as usize] > 0)
    };
    let ctx = Context {
        closed: !args.open,
        seat: wind(&args.seat),
        round: wind(&args.round),
    };
    let closed = ctx.closed;
    let dora_indicators: Vec<u8> = args
        .dora
        .as_deref()
        .and_then(|s| hand(s).ok())
        .map(|counts| {
            (0..34_u8)
                .flat_map(|t| std::iter::repeat_n(t, counts[t as usize] as usize))
                .collect()
        })
        .unwrap_or_default();
    let forced: Vec<Yaku> = args
        .yaku
        .iter()
        .filter_map(|name| Yaku::parse(name))
        .flatten()
        .collect();

    let plain_distance = plain.stats.distance;
    // A closed hand can always riichi, so the plain goal is
    // never worth nothing. An open one cannot: with no yaku
    // there is no legal win, however fast the shape. Dora do
    // not rescue it — they are not a yaku.
    let base_han = u8::from(closed) + count_dora(tehai, &dora_indicators);
    let mut goals = vec![ValueGoal {
        odds: Some(goal_odds(&mut PlainShape, tehai, (mg, pg), opts)),
        yaku: None,
        live: opts.live,
        committed: None,
        distance: plain_distance,
        han: base_han,
        points: if closed { points(base_han) } else { 0 },
        root: Some(plain),
        forced: false,
    }];

    // Anything named on the command line joins the candidates
    // even when the context says it scores nothing: being told
    // it is worthless is more use than silence.
    let mut candidates = Yaku::candidates(ctx);
    for yaku in &forced {
        if !candidates.contains(yaku) {
            candidates.push(*yaku);
        }
    }
    for yaku in candidates {
        let forced = forced.contains(&yaku);
        // A yaku worth no han is one this seat and round do not
        // score — a wind that is neither of ours. Asked for by
        // name it is still shown, priced at nothing, rather than
        // vanishing as though it had not been asked for.
        if yaku.han(ctx) == 0 && !forced {
            continue;
        }
        let Some(distance) = yaku.distance(ctx, tehai, &opts.live, mg, pg) else {
            continue;
        };
        if !forced && distance > plain_distance.saturating_add(args.yaku_slack) {
            continue;
        }
        // A shape-constrained yaku has an exact distance and
        // odds, but no tree: the ordinary decomposition would
        // plan blocks it forbids, so it is priced and ranked
        // with nothing shown below the table.
        let Some(red) = yaku.reduce(ctx, tehai, &opts.live, mg, pg) else {
            let han = yaku.han(ctx) + u8::from(closed) + count_dora(tehai, &dora_indicators);
            let odds = ConstrainedShape::new(yaku, ctx, &opts.live)
                .map(|mut shape| goal_odds(&mut shape, tehai, (mg, pg), opts));
            goals.push(ValueGoal {
                yaku: Some(yaku),
                root: None,
                live: opts.live,
                committed: None,
                odds,
                distance,
                han,
                points: points(han),
                forced,
            });
            continue;
        };
        let goal_opts = RenderOpts {
            live: red.live,
            ..opts
        };
        let root = analyze_hand_with_live(
            &red.tiles,
            red.mg,
            red.pg,
            style,
            args.slack.min(1),
            &red.live,
        );
        // Dora among the tiles this goal can actually use, plus
        // any sitting in the block it holds back.
        let held = red.committed.map_or(0, |(tile, needed)| {
            let mut counts = [0_u8; 34];
            counts[tile as usize] = 3 - needed;
            count_dora(&counts, &dora_indicators)
        });
        let han =
            yaku.han(ctx) + u8::from(closed) + count_dora(&red.tiles, &dora_indicators) + held;
        // The triplet held back still has to arrive, and it
        // draws from the unrestricted wall, so its odds
        // multiply the odds of the tree that answers for the
        // rest of the hand.
        let triplet_odds = red.committed.map_or(1., |(tile, needed)| {
            let mut counts = [0_u8; 34];
            counts[tile as usize] = 3 - needed;
            PlanScorer::new(&opts.live, opts.unseen, opts.horizon).odds(&counts, (1, 0))
        });
        goals.push(ValueGoal {
            odds: Some(
                goal_odds(&mut PlainShape, &red.tiles, (red.mg, red.pg), goal_opts) * triplet_odds,
            ),
            yaku: Some(yaku),
            live: red.live,
            committed: red.committed,
            distance,
            han,
            points: points(han),
            root: Some(root),
            forced,
        });
    }
    goals.sort_by(|a, b| match (a.ev(), b.ev()) {
        (Some(x), Some(y)) => y.total_cmp(&x),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => a.distance.cmp(&b.distance),
    });
    goals
}

/// The value table: one row per goal considered, best expected
/// value first.
fn render_value_table(out: &mut String, goals: &[ValueGoal], args: &Args, opts: RenderOpts) {
    let style = opts.color;
    let context = [
        Some(if args.open { "open" } else { "closed, riichi" }.to_owned()),
        args.dora.as_ref().map(|d| format!("dora {d}")),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(", ");
    let _ = writeln!(
        out,
        "Value ({context}){}",
        if args.dora.is_none() {
            style.neutral("  [no dora given: every goal priced without dora]")
        } else {
            String::new()
        }
    );
    let _ = writeln!(
        out,
        "  {:<14}{:>5}{:>8}{:>6}{:>8}{:>9}",
        "goal", "away", "odds", "han", "points", "ev"
    );
    for goal in goals {
        let reason = match (goal.yaku, goal.points, goal.odds) {
            (None, 0, _) => "  no yaku: an open hand cannot win on dora alone",
            (Some(Yaku::Pinfu), 0, _) => "  worth nothing here: pinfu needs a closed hand",
            (Some(_), 0, _) => "  worth nothing here: not this seat's or round's wind",
            (_, _, None) => "  exact distance; no odds for this yaku yet",
            // Past the cutoff every goal reads 0.0%, which is a
            // lower bound rather than a measurement; saying so
            // stops a reader treating a tie there as a verdict.
            (_, _, Some(odds)) if odds == 0. && goal.distance > MAX_EXACT_DISTANCE => {
                "  further out than the odds are scored: 0.0% is a floor, not a measurement"
            }
            (Some(Yaku::Pinfu), ..) => "  blocks only: the two-sided wait is not modelled",
            _ => "",
        };
        let note = format!("{reason}{}", if goal.forced { "  (asked for)" } else { "" });
        // A goal with no tree has no odds and so no expected
        // value; it still knows its distance and its price.
        let (odds, ev) = match (goal.odds, goal.ev()) {
            (Some(odds), Some(ev)) => (format!("{:.1}%", odds * 100.), format!("{ev:.0}")),
            _ => ("-".to_owned(), "-".to_owned()),
        };
        let _ = writeln!(
            out,
            "  {:<14}{:>5}{:>8}{:>6}{:>8}{:>9}{}",
            goal.name(),
            goal.distance,
            odds,
            goal.han,
            goal.points,
            ev,
            style.neutral(note),
        );
    }
}

fn main() {
    let args = Args::parse();

    let tehai = match hand(&args.hand) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("Error parsing hand: {e}");
            std::process::exit(1);
        }
    };

    let count: u8 = tehai.iter().sum();
    let (default_mg, default_pg) = default_goal(count);
    let mg = args.mg.unwrap_or(default_mg).min(4);
    let pg = args.pg.unwrap_or(default_pg).min(1);

    let style = if args.flat {
        ViewStyle::Flat
    } else {
        ViewStyle::Refined
    };
    let slack = args.slack.min(1);
    // A hand runs 18 turns; the player has that many draws left
    // minus the ones already taken, and at least one.
    let horizon = 18_u8.saturating_sub(args.turn).clamp(1, 17);
    let root = analyze_hand_slack(&tehai, mg, pg, style, slack);

    let mut live = [0_u8; 34];
    for (l, &c) in live.iter_mut().zip(tehai.iter()) {
        *l = 4_u8.saturating_sub(c);
    }
    let opts = RenderOpts {
        color: ColorStyle::detect(),
        all_views: args.all_views,
        mode: args.mode,
        live,
        slack,
        budget: slack,
        horizon,
        unseen: unseen_of(&live),
        score: if args.no_score {
            Score::default()
        } else {
            Score::from_kinds(&args.score)
        },
        inherited: 1.,
    };
    let mut out = String::new();
    let _ = writeln!(out, "Analyzing: {}", args.hand);
    let _ = writeln!(
        out,
        "Tiles: {}  Goal: {} mentsu + {} pair{}",
        count,
        mg,
        pg,
        if root.stats.distance == 0 {
            "  (complete)".to_owned()
        } else {
            format!("  ({} tile(s) away)", root.stats.distance)
        }
    );
    // Value only means anything for a hand that could win.
    // A fragment has no yaku to reach and no points to name, so
    // it is ranked on speed alone whatever the value flags say.
    let partial = count < FULL_HAND;
    if partial {
        let ignored: Vec<&str> = [
            ("--dora", args.dora.is_some()),
            ("--open", args.open),
            ("--seat", args.seat.is_some()),
            ("--round", args.round.is_some()),
            ("--yaku", !args.yaku.is_empty()),
        ]
        .into_iter()
        .filter_map(|(flag, given)| given.then_some(flag))
        .collect();
        if !ignored.is_empty() {
            eprintln!(
                "Note: {} ignored: {count} tiles is short of a \
                 full hand, which is valued; ranking on speed alone",
                ignored.join(", "),
            );
        }
    }
    if args.no_value || partial {
        render_group(&mut out, &root, 0, opts, None);
        print!("{out}");
        return;
    }

    let goals = value_goals(&tehai, root, mg, pg, style, &args, opts);
    render_value_table(&mut out, &goals, &args, opts);
    render_goals(&mut out, &goals, &args, opts, mg, pg);
    print!("{out}");
}

/// Every goal that earns a tree, rendered under the value
/// table. The plain goal always does — it is the hand you
/// have — and a yaku goal earns one by beating the plain
/// goal's expected value, or by being asked for.
fn render_goals(
    out: &mut String,
    goals: &[ValueGoal],
    args: &Args,
    opts: RenderOpts,
    mg: u8,
    pg: u8,
) {
    let plain_ev = goals
        .iter()
        .find(|g| g.yaku.is_none())
        .and_then(ValueGoal::ev)
        .unwrap_or(0.);
    for goal in goals {
        let Some(root) = goal.root.as_ref() else {
            continue;
        };
        let beats_plain = goal.ev().is_some_and(|ev| ev > plain_ev);
        if !(goal.yaku.is_none() || goal.forced || beats_plain) {
            continue;
        }
        let _ = writeln!(out);
        if let Some(yaku) = goal.yaku {
            let _ = writeln!(
                out,
                "{}",
                opts.color.emphasis(format!(
                    "Aiming at {}: {} tile(s) away, {} han, {} points{}",
                    yaku.name(),
                    goal.distance,
                    goal.han,
                    goal.points,
                    if args.open {
                        ""
                    } else {
                        " (needs to stay closed for the riichi han)"
                    },
                )),
            );
            // A yakuhai goal holds its triplet out of the tree
            // below, which then answers for one mentsu fewer.
            // Hiding the block entirely made the tree read as a
            // different hand than the one being planned, so it
            // gets a line of its own, with the same numbers a
            // plan cell would carry.
            if let Some((tile, needed)) = goal.committed {
                let _ = writeln!(out, "{}", held_line(tile, needed, (mg - 1, pg), opts));
            }
        }
        let goal_opts = RenderOpts {
            live: goal.live,
            ..opts
        };
        render_group(out, root, 0, goal_opts, None);
    }
}

#[derive(Debug, Clone, Copy)]
struct RenderOpts {
    color: ColorStyle,
    all_views: bool,
    mode: Mode,
    /// Remaining copies of each tile type given the whole hand,
    /// for acceptance weights in recomputed committed stats.
    live: [u8; 34],
    /// The configured slack budget (whether upside analysis is
    /// on at all).
    slack: u8,
    /// Slack still spendable on the current path; starts at
    /// `slack` and drops to 0 below a slack plan, so upside
    /// never compounds.
    budget: u8,
    /// Draws left in the hand, used to order plans by how
    /// likely they are to complete in the time available.
    horizon: u8,
    /// Tiles not yet seen. Held apart from `live` because a
    /// yaku goal zeroes the live count of tiles it cannot use,
    /// and those tiles are still in the wall.
    unseen: u16,
    /// Which completion odds to show, if any.
    score: Score,
    /// Under `score.cumulative`, the product of the percentages
    /// of the plans this subtree is nested under; 1.0 at the
    /// root and whenever the modifier is off.
    inherited: f64,
}

/// The views worth showing: by default, views serving only the
/// 'cut' share are dropped — they carry no block structure a
/// real goal can use, and 'cut' in the goals line already says
/// abandoning the group is optimal. With `upgrades`, views that
/// serve an upgrade share survive that cut. A committed share
/// further restricts to views that can serve it (through their
/// goals or, with upside enabled, their upgrade goals). Falls
/// back to the unrestricted list whenever a filter would leave
/// nothing.
fn visible_views(
    tg: &TileGroup,
    all_views: bool,
    committed: Option<(u8, u8)>,
    upgrades: bool,
) -> Vec<&View> {
    let mut views: Vec<&View> = tg.views.iter().collect();
    if !all_views {
        let kept: Vec<&View> = tg
            .views
            .iter()
            .filter(|v| {
                v.goals.iter().any(|&g| g != (0, 0)) || (upgrades && !v.upgrade_goals.is_empty())
            })
            .collect();
        if !kept.is_empty() {
            views = kept;
        }
    }
    if let Some(share) = committed {
        let kept: Vec<&View> = views
            .iter()
            .filter(|v| v.goals.contains(&share) || (upgrades && v.upgrade_goals.contains(&share)))
            .copied()
            .collect();
        if !kept.is_empty() {
            views = kept;
        }
    }
    views
}

fn render_group(
    out: &mut String,
    tg: &TileGroup,
    indent_level: usize,
    opts: RenderOpts,
    committed: Option<(u8, u8)>,
) {
    let indent = DETAIL_LINE_INDENT.repeat(indent_level);
    // A group committed to cut contributes nothing; its
    // interior is irrelevant to the plan being rendered.
    if committed == Some((0, 0)) {
        let _ = writeln!(
            out,
            "{}{}",
            indent,
            opts.color.neutral(format!("~{}", format_tiles(&tg.tiles)))
        );
        return;
    }
    // Upgrade-only views stay hidden from the displayed view
    // list unless a committed share needs them; the plan pass
    // below widens the set itself when it has budget to spend.
    let display_upgrades = opts.slack > 0 && committed.is_some();
    let views = visible_views(tg, opts.all_views, committed, display_upgrades);

    // A group whose sole visible reading is a single block is
    // that block: its token replaces the Group header and the
    // one-line body restating the same tiles. A committed
    // share lives in the token's brackets, leaving only stats
    // to append.
    if let [view] = views[..]
        && let [Node::Block(b)] = view.nodes.as_slice()
    {
        let token = format_block_token(b, committed);
        let summary = match committed {
            Some(share) => committed_stats(tg, share, opts),
            None => group_summary(tg, opts),
        };
        if summary.is_empty() {
            let _ = writeln!(out, "{indent}{token}");
        } else {
            let _ = writeln!(out, "{indent}{token}  {summary}");
        }
        return;
    }

    let summary = match committed {
        Some(share) => committed_summary(tg, share, opts),
        None => group_summary(tg, opts),
    };
    let _ = writeln!(
        out,
        "{}{}: {}  {}",
        indent,
        opts.color.emphasis("Group"),
        format_tiles(&tg.tiles),
        summary,
    );

    if opts.mode == Mode::Plan {
        let goals = match committed {
            Some(share) => vec![share],
            None => tg.goals.clone(),
        };
        let plan_upgrades = opts.slack > 0 && (committed.is_some() || opts.budget > 0);
        let plan_views = visible_views(tg, opts.all_views, committed, plan_upgrades);
        render_group_plans(out, &plan_views, &goals, indent_level + 1, opts);
        return;
    }

    if let [view] = views[..] {
        render_nodes(out, &view.nodes, indent_level + 1, opts);
        return;
    }

    for (i, view) in views.iter().enumerate() {
        let _ = writeln!(
            out,
            "{}{}{} {}  {}",
            indent,
            DETAIL_LINE_INDENT,
            opts.color.neutral("View"),
            i + 1,
            format_acceptance("acc", &view.acceptance, view.acceptance_count, opts.color),
        );
        render_nodes(out, &view.nodes, indent_level + 2, opts);
    }
}

/// Plan-mode rendering of a group's visible views: plans are
/// enumerated jointly across the views so slack plans can be
/// judged against every exact plan, then rendered in two
/// passes — exact plans first, in view order (no View headers:
/// plan rows name their shapes, so rows from different block
/// readings stay unambiguous listed together), then surviving
/// Plan+ rows ordered by promotion weight. Subtrees appear only
/// for group siblings still two or more tiles from their
/// committed share or resolving into several blocks — complete,
/// one-away and cut single-target shapes are understandable
/// from their plan cell alone — and a sibling whose committed
/// subtree would hold a single exact plan is pre-expanded into
/// the row (see [`sole_committed_plan`]). With --all-views
/// every committed sibling expands instead. Below a Plan+ row
/// the slack budget is spent, so its subtree is exact. If no
/// view yields any plan (shouldn't happen after view filtering)
/// falls back to uncommitted rendering.
fn render_group_plans(
    out: &mut String,
    views: &[&View],
    goals: &[(u8, u8)],
    indent_level: usize,
    opts: RenderOpts,
) {
    let lists: Vec<&[Node]> = views.iter().map(|v| v.nodes.as_slice()).collect();
    let per_view: Vec<Vec<Plan>> = enumerate_plans_multi(
        &lists,
        goals,
        &opts.live,
        opts.unseen,
        opts.budget,
        opts.horizon,
    )
    .into_iter()
    .map(|plans| {
        plans
            .into_iter()
            .filter(|p| p.goal != (0, 0))
            .collect::<Vec<Plan>>()
    })
    .collect();
    if per_view.iter().all(Vec::is_empty) {
        if let Some(v) = views.first() {
            render_nodes(out, &v.nodes, indent_level, opts);
        }
        return;
    }
    // Exact plans are quoted against a denominator taken from
    // the same set: by default the best of them, so the column
    // reads as "how much worse than the leader"; under 'split'
    // their total, so the column divides 100% between the plans
    // on show. A lone plan needs neither — it is its own
    // denominator — unless 'cumulative' has an inherited factor
    // to carry into it.
    let n_exact = per_view
        .iter()
        .flat_map(|plans| plans.iter().filter(|p| p.slack == 0))
        .count();
    let mut scorer = PlanScorer::new(&opts.live, opts.unseen, opts.horizon);
    let worth_quoting = n_exact > 1 || (opts.score.cumulative && opts.inherited < 1.);
    let denom = (opts.score.plans && worth_quoting)
        .then(|| {
            let odds = views
                .iter()
                .zip(&per_view)
                .flat_map(|(v, plans)| plans.iter().filter(|p| p.slack == 0).map(|p| (&v.nodes, p)))
                .map(|(nodes, p)| scorer.completion(nodes, p));
            if opts.score.split {
                odds.sum()
            } else {
                odds.fold(0_f64, f64::max)
            }
        })
        .filter(|&b| b > 0.);
    for (v, plans) in views.iter().zip(&per_view) {
        for plan in plans.iter().filter(|p| p.slack == 0) {
            let ratio = denom.map(|b| scorer.completion(&v.nodes, plan) / b);
            render_plan_row(out, &v.nodes, plan, goals, indent_level, opts, ratio);
        }
    }
    let mut upside: Vec<(usize, &Plan)> = per_view
        .iter()
        .enumerate()
        .flat_map(|(vi, plans)| plans.iter().filter(|p| p.slack > 0).map(move |p| (vi, p)))
        .collect();
    upside.sort_by(|a, b| b.1.promotion_count.cmp(&a.1.promotion_count));
    for (vi, plan) in upside {
        // A slack plan is not competing with the exact ones —
        // it explains a draw they miss — so it gets no ratio.
        render_plan_row(out, &views[vi].nodes, plan, goals, indent_level, opts, None);
    }
}

/// One plan row plus the subtrees of its committed group cells.
/// A slack plan renders as `Plan+` with its promotion tiles (the
/// improvement draws it explains) in place of acceptance, and
/// everything below it runs with the slack budget spent.
fn render_plan_row(
    out: &mut String,
    nodes: &[Node],
    plan: &Plan,
    goals: &[(u8, u8)],
    indent_level: usize,
    opts: RenderOpts,
    // This plan's completion odds over the group's denominator
    // — the best plan shown, or under 'split' the total over the
    // plans shown — if scores are being shown.
    ratio: Option<f64>,
) {
    let indent = DETAIL_LINE_INDENT.repeat(indent_level);
    // Under 'cumulative' a nested plan is quoted against the
    // whole hand, so this row's odds multiply into everything
    // below it. A slack plan carries no ratio of its own and so
    // passes the factor through unchanged.
    let child_opts = RenderOpts {
        budget: opts.budget - plan.slack,
        inherited: if opts.score.cumulative {
            opts.inherited * ratio.unwrap_or(1.)
        } else {
            1.
        },
        ..opts
    };
    let goal_prefix = if goals.len() > 1 {
        let total: u8 = plan.dists.iter().sum();
        format!("{} = ", format_share(plan.goal, total))
    } else {
        String::new()
    };
    let cells = if opts.all_views {
        nodes
            .iter()
            .zip(plan.shares.iter().zip(&plan.dists))
            .map(|(node, (&share, &dist))| FlatCell { node, share, dist })
            .collect()
    } else {
        flatten_plan_cells(nodes, plan, child_opts)
    };
    let (label, stat) = if plan.slack > 0 {
        (
            "Plan+:",
            format_acceptance("promo", &plan.promotions, plan.promotion_count, opts.color),
        )
    } else {
        (
            "Plan:",
            format_acceptance("acc", &plan.acceptance, plan.acceptance_count, opts.color),
        )
    };
    let odds = match ratio {
        Some(r) => opts
            .color
            .neutral(format!("  {:.0}%", r * opts.inherited * 100.)),
        None => String::new(),
    };
    let _ = writeln!(
        out,
        "{}{} {}{}  {}{}",
        indent,
        opts.color.neutral(label),
        opts.color.neutral(goal_prefix),
        cells
            .iter()
            .map(|c| format_plan_cell(c.node, c.share, c.dist, child_opts))
            .collect::<Vec<_>>()
            .join("  "),
        stat,
        odds,
    );
    if opts.all_views {
        render_nodes_committed(out, nodes, plan, indent_level + 1, child_opts);
        return;
    }
    for cell in &cells {
        if let Node::Group(sub) = cell.node
            && committed_needs_expansion(cell.share, cell.dist)
        {
            render_group(out, sub, indent_level + 1, child_opts, Some(cell.share));
        }
    }
}

/// One sibling of a plan row after pre-expansion: the node it
/// shows and the share/distance committed to it.
struct FlatCell<'a> {
    node: &'a Node,
    share: (u8, u8),
    dist: u8,
}

/// A plan's row cells with degenerate subtrees pre-expanded:
/// any committed group cell that resolves to a single exact
/// plan is replaced by that plan's cells, recursively — its
/// subtree (or opaque `tiles→share` cell) would only restate
/// the parent row.
fn flatten_plan_cells<'a>(nodes: &'a [Node], plan: &Plan, opts: RenderOpts) -> Vec<FlatCell<'a>> {
    fn push<'a>(
        nodes: &'a [Node],
        shares: &[(u8, u8)],
        dists: &[u8],
        opts: RenderOpts,
        cells: &mut Vec<FlatCell<'a>>,
    ) {
        for (node, (&share, &dist)) in nodes.iter().zip(shares.iter().zip(dists)) {
            if let Node::Group(sub) = node
                && share != (0, 0)
                && let Some((sub_nodes, sub_plan)) = sole_committed_plan(sub, share, opts)
            {
                push(sub_nodes, &sub_plan.shares, &sub_plan.dists, opts, cells);
                continue;
            }
            cells.push(FlatCell { node, share, dist });
        }
    }
    let mut cells = Vec::new();
    push(nodes, &plan.shares, &plan.dists, opts, &mut cells);
    cells
}

/// The unique plan a committed group resolves to, when exactly
/// one survives across its visible views at the current budget
/// and it is exact. Such a group's subtree would be one plan
/// line restating the parent cell, so the caller splices the
/// plan's cells into the parent row instead. A group that also
/// keeps upside plans is never spliced — its subtree has more
/// to say than the parent cell.
fn sole_committed_plan(
    tg: &TileGroup,
    share: (u8, u8),
    opts: RenderOpts,
) -> Option<(&[Node], Plan)> {
    let views = visible_views(tg, opts.all_views, Some(share), opts.slack > 0);
    let lists: Vec<&[Node]> = views.iter().map(|v| v.nodes.as_slice()).collect();
    let per_view = enumerate_plans_multi(
        &lists,
        &[share],
        &opts.live,
        opts.unseen,
        opts.budget,
        opts.horizon,
    );
    let mut found: Option<(&[Node], Plan)> = None;
    for (view, plans) in views.iter().zip(per_view) {
        for plan in plans {
            if plan.goal == (0, 0) {
                continue;
            }
            if found.is_some() {
                return None;
            }
            found = Some((&view.nodes, plan));
        }
    }
    found.filter(|(_, plan)| plan.slack == 0)
}

/// Whether a shape committed to `share` deserves its own
/// structure (a subtree, or splicing when it resolves to a sole
/// plan). A share resolving into more than one block must show
/// how the tiles split, and anything two or more tiles away has
/// development worth showing. Cut shapes and single-target
/// shapes at most one tile away (34m→1m) are understandable
/// from their plan cell alone — including their upside, which
/// their improvement tiles already summarize.
fn committed_needs_expansion(share: (u8, u8), dist: u8) -> bool {
    let (m, p) = share;
    if (m, p) == (0, 0) {
        return false;
    }
    dist >= 2 || m + p >= 2
}

/// Renders a view's nodes with each sibling committed to its
/// plan share: groups recurse committed; blocks wear the share
/// in their brackets (e.g. a taatsu slated to serve the pair
/// renders {46m}).
fn render_nodes_committed(
    out: &mut String,
    nodes: &[Node],
    plan: &Plan,
    indent_level: usize,
    opts: RenderOpts,
) {
    let indent = DETAIL_LINE_INDENT.repeat(indent_level);
    let mut pending: Vec<String> = Vec::new();
    let flush = |out: &mut String, pending: &mut Vec<String>| {
        if !pending.is_empty() {
            let _ = writeln!(out, "{}{}", indent, pending.join(" "));
            pending.clear();
        }
    };

    for (node, &share) in nodes.iter().zip(plan.shares.iter()) {
        match node {
            Node::Block(b) => pending.push(format_block_token(b, Some(share))),
            Node::Group(sub) => {
                flush(out, &mut pending);
                render_group(out, sub, indent_level, opts, Some(share));
            }
        }
    }
    flush(out, &mut pending);
}

/// The single block a committed group is left with, when its
/// share admits exactly one visible reading of one block
/// (23p→1m is just the taatsu): such a cell renders as the
/// block token instead of a bare group needing an annotation.
/// Only exact servers count — a reading that needs slack to
/// serve the share doesn't change what the cell is.
fn committed_single_block(tg: &TileGroup, share: (u8, u8), opts: RenderOpts) -> Option<&Block> {
    match visible_views(tg, opts.all_views, Some(share), false)[..] {
        [view] => match view.nodes.as_slice() {
            [Node::Block(b)] => Some(b),
            _ => None,
        },
        _ => None,
    }
}

fn format_plan_cell(node: &Node, share: (u8, u8), dist: u8, opts: RenderOpts) -> String {
    let token = match node {
        Node::Block(b) => format_block_token(b, Some(share)),
        Node::Group(tg) => {
            if let Some(b) = committed_single_block(tg, share, opts) {
                format_block_token(b, Some(share))
            } else {
                let tiles = format_tiles(&tg.tiles);
                if share == (0, 0) {
                    format!("~{tiles}")
                } else {
                    format!("{tiles}→{}", format_share(share, dist))
                }
            }
        }
    };
    // A cut cell owes nothing and a finished one is already
    // there; only a cell with work left has odds worth stating.
    if share == (0, 0) || !opts.score.annotates(dist) {
        return token;
    }
    let wait = node_wait_equivalent(node, share, &opts.live, opts.unseen, opts.horizon);
    format!("{token}{}", opts.color.neutral(format!("≈{wait:.1}")))
}

/// Summary for a group committed to a single share: the share
/// with its distance, and stats recomputed against that share
/// alone (the uncommitted group stats span all its goals).
fn committed_summary(tg: &TileGroup, share: (u8, u8), opts: RenderOpts) -> String {
    let mut counts = [0_u8; 34];
    for &t in &tg.tiles {
        counts[t as usize] += 1;
    }
    let stats = shape_stats_with_live(&counts, &[share], &opts.live);
    let mut summary = opts
        .color
        .neutral(format!("→{}", format_share(share, stats.distance)));
    let stats_part = committed_stats(tg, share, opts);
    if !stats_part.is_empty() {
        let _ = write!(summary, "  {stats_part}");
    }
    summary
}

/// The acc/imp stats of [`committed_summary`] alone, for lines
/// whose block token already names the share and its distance.
fn committed_stats(tg: &TileGroup, share: (u8, u8), opts: RenderOpts) -> String {
    let mut counts = [0_u8; 34];
    for &t in &tg.tiles {
        counts[t as usize] += 1;
    }
    let stats = shape_stats_with_live(&counts, &[share], &opts.live);
    let mut parts = Vec::new();
    if !stats.acceptance.is_empty() {
        parts.push(format_acceptance(
            "acc",
            &stats.acceptance,
            stats.acceptance_count,
            opts.color,
        ));
    }
    if !stats.improvements.is_empty() {
        parts.push(format_acceptance(
            "imp",
            &stats.improvements,
            stats.improvement_count,
            opts.color,
        ));
    }
    parts.join("  ")
}

/// Renders a view's nodes: consecutive blocks are coalesced
/// onto shared lines while nested groups recurse.
fn render_nodes(out: &mut String, nodes: &[Node], indent_level: usize, opts: RenderOpts) {
    let indent = DETAIL_LINE_INDENT.repeat(indent_level);
    let mut pending: Vec<String> = Vec::new();
    let flush = |out: &mut String, pending: &mut Vec<String>| {
        if !pending.is_empty() {
            let _ = writeln!(out, "{}{}", indent, pending.join(" "));
            pending.clear();
        }
    };

    for node in nodes {
        match node {
            Node::Block(b) => pending.push(format_block_token(b, None)),
            Node::Group(sub) => {
                flush(out, &mut pending);
                render_group(out, sub, indent_level, opts, None);
            }
        }
    }
    flush(out, &mut pending);
}

fn group_summary(tg: &TileGroup, opts: RenderOpts) -> String {
    let style = opts.color;
    let mut counts = [0u8; 34];
    for &t in &tg.tiles {
        counts[t as usize] += 1;
    }
    // Every share carries its own distance as ':N' (omitted at
    // 0); the group's distance is their minimum, so no separate
    // dist field is needed. Upgrade shares (reachable only by
    // spending the slack budget) follow in «».
    // With --score each real share carries how likely the group
    // is to deliver it, on the same wait-width scale as the plan
    // cells, so shape mode can be read without plans.
    let odds = |m: u8, p: u8| {
        let dist = shape_distance(&counts, m, p);
        if (m, p) == (0, 0) || !opts.score.annotates(dist) {
            return String::new();
        }
        let wait = cell_wait_equivalent(&counts, (m, p), &opts.live, opts.unseen, opts.horizon);
        format!("≈{wait:.1}")
    };
    let goals = tg
        .goals
        .iter()
        .map(|&(m, p)| {
            format!(
                "{}{}",
                format_share((m, p), shape_distance(&counts, m, p)),
                odds(m, p)
            )
        })
        .chain(
            tg.upgrade_goals
                .iter()
                .filter(|_| opts.slack > 0)
                .map(|&(m, p)| {
                    format!(
                        "«{}{}»",
                        format_share((m, p), shape_distance(&counts, m, p)),
                        odds(m, p)
                    )
                }),
        )
        .collect::<Vec<_>>()
        .join("|");
    let mut summary = style.neutral(format!("goals {goals}"));
    if !tg.stats.acceptance.is_empty() {
        let _ = write!(
            summary,
            "  {}",
            format_acceptance(
                "acc",
                &tg.stats.acceptance,
                tg.stats.acceptance_count,
                style
            ),
        );
    }
    if !tg.stats.improvements.is_empty() {
        let _ = write!(
            summary,
            "  {}",
            format_acceptance(
                "imp",
                &tg.stats.improvements,
                tg.stats.improvement_count,
                style
            ),
        );
    }
    summary
}

/// The block a yakuhai goal holds out of its tree, written as
/// the plan cell it would be: its token, the draws it still
/// wants, and the wait-equivalent odds that multiply every plan
/// below it.
///
/// It is a cell in every sense but one — it is not scored
/// against the same draws as the tree, but alongside it, which
/// is the same independence the plan trees assume between their
/// own cells.
fn held_line(tile: u8, needed: u8, rest: (u8, u8), opts: RenderOpts) -> String {
    let mut counts = [0_u8; 34];
    counts[tile as usize] = 3 - needed;
    let token = match 3 - needed {
        3 => format_block_token(&Block::Kotsu(tile), Some((1, 0))),
        2 => format_block_token(&Block::Pair(tile), Some((1, 0))),
        1 => format_block_token(&Block::Isolated(tile), Some((1, 0))),
        _ => format!("({})", format_tiles(&[tile; 3])),
    };
    let odds = cell_wait_equivalent(&counts, (1, 0), &opts.live, opts.unseen, opts.horizon);
    format!(
        "{DETAIL_LINE_INDENT}Held: {}{}  {}{}",
        opts.color.emphasis(token),
        opts.color
            .neutral(format!("→{}", format_share((1, 0), needed))),
        if needed > 0 {
            format!(
                "{}  ≈{odds:.1}  ",
                format_acceptance("acc", &[tile], opts.live[tile as usize], opts.color)
            )
        } else {
            String::new()
        },
        opts.color.neutral(format!(
            "the tree below answers for {} and is scored alongside this, not after it",
            format_share(rest, 0),
        )),
    )
}

fn format_goal(m: u8, p: u8) -> String {
    match (m, p) {
        (0, 0) => "cut".to_owned(),
        (m, 0) => format!("{m}m"),
        (0, p) => format!("{p}p"),
        (m, p) => format!("{m}m+{p}p"),
    }
}

/// A goal share with its distance appended when unmet.
fn format_share(share: (u8, u8), dist: u8) -> String {
    let goal = format_goal(share.0, share.1);
    if dist > 0 {
        format!("{goal}:{dist}")
    } else {
        goal
    }
}

fn format_acceptance(label: &str, tiles: &[u8], count: u8, style: ColorStyle) -> String {
    if tiles.is_empty() {
        return format!("{label}=-");
    }
    format!(
        "{}={}×{}",
        label,
        style.positive(format_tiles(tiles)),
        count
    )
}

fn format_tiles(tiles: &[u8]) -> String {
    if tiles.is_empty() {
        return "-".to_owned();
    }
    let mut out = String::new();
    let mut last_suffix = "";
    for &t in tiles {
        let (num, suffix) = tile_to_info(t);
        if suffix != last_suffix && !out.is_empty() {
            out.push_str(last_suffix);
        }
        out.push_str(&num.to_string());
        last_suffix = suffix;
    }
    out.push_str(last_suffix);
    out
}

fn tile_to_info(tile: u8) -> (u8, &'static str) {
    if tile < 9 {
        (tile + 1, "m")
    } else if tile < 18 {
        (tile - 8, "p")
    } else if tile < 27 {
        (tile - 17, "s")
    } else {
        (tile - 26, "z")
    }
}

/// A block committed to `role` (None = uncommitted). Brackets
/// name the target — square/round work toward a mentsu,
/// angle/curly toward a pair; straight brackets are complete,
/// curved ones still forming — so the share and its distance
/// are implied by the token alone. A cut block is unbracketed
/// behind '~'; an uncommitted lone tile is bare, having no
/// target to claim.
fn format_block_token(block: &Block, role: Option<(u8, u8)>) -> String {
    let tiles = format_tiles(&block.tiles());
    if role == Some((0, 0)) {
        return format!("~{tiles}");
    }
    let pair_target = match role {
        Some(share) => share == (0, 1),
        None => matches!(block, Block::Pair(_)),
    };
    match block {
        Block::Shuntsu(_) | Block::Kotsu(_) => format!("[{tiles}]"),
        Block::Pair(_) if pair_target => format!("<{tiles}>"),
        Block::Pair(_) => format!("({tiles})"),
        Block::Ryanmen(..) | Block::Kanchan(..) | Block::Penchan(..) | Block::Isolated(_) => {
            if pair_target {
                format!("{{{tiles}}}")
            } else if role.is_none() && matches!(block, Block::Isolated(_)) {
                tiles
            } else {
                format!("({tiles})")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use riichi::algo::structure::DEFAULT_PLAN_HORIZON;

    fn value_table(argv: &[&str]) -> String {
        let args = Args::parse_from(std::iter::once("analyze_hand").chain(argv.iter().copied()));
        let tehai = hand(&args.hand).unwrap();
        let mut live = [0_u8; 34];
        for (l, &c) in live.iter_mut().zip(tehai.iter()) {
            *l = 4_u8.saturating_sub(c);
        }
        let opts = RenderOpts {
            color: ColorStyle::disabled(),
            all_views: false,
            mode: Mode::Plan,
            live,
            slack: 0,
            budget: 0,
            horizon: DEFAULT_PLAN_HORIZON,
            unseen: unseen_of(&live),
            score: Score::default(),
            inherited: 1.,
        };
        let root = analyze_hand_slack(&tehai, 4, 1, ViewStyle::Refined, 0);
        let goals = value_goals(&tehai, root, 4, 1, ViewStyle::Refined, &args, opts);
        let mut out = String::new();
        render_value_table(&mut out, &goals, &args, opts);
        out
    }

    /// The value table together with the trees under it.
    fn value_report(argv: &[&str]) -> String {
        let args = Args::parse_from(std::iter::once("analyze_hand").chain(argv.iter().copied()));
        let tehai = hand(&args.hand).unwrap();
        let mut live = [0_u8; 34];
        for (l, &c) in live.iter_mut().zip(tehai.iter()) {
            *l = 4_u8.saturating_sub(c);
        }
        let opts = RenderOpts {
            color: ColorStyle::disabled(),
            all_views: false,
            mode: Mode::Plan,
            live,
            slack: 0,
            budget: 0,
            horizon: DEFAULT_PLAN_HORIZON,
            unseen: unseen_of(&live),
            score: Score::default(),
            inherited: 1.,
        };
        let root = analyze_hand_slack(&tehai, 4, 1, ViewStyle::Refined, 0);
        let goals = value_goals(&tehai, root, 4, 1, ViewStyle::Refined, &args, opts);
        let mut out = String::new();
        render_value_table(&mut out, &goals, &args, opts);
        render_goals(&mut out, &goals, &args, opts, 4, 1);
        out
    }

    #[test]
    fn tanyao_outranks_the_plain_goal_when_it_costs_nothing() {
        // Every tile is already a simple, so aiming at tanyao
        // restricts nothing: same distance, one more han.
        // Slack 0: only goals as close as the plain one,
        // which keeps the test to two analyses.
        let out = value_table(&["23445m234p33667s", "--yaku-slack", "0"]);
        let rows: Vec<&str> = out.lines().skip(2).collect();
        let rank = |name: &str| rows.iter().position(|r| r.contains(name));
        assert!(rank("tanyao") < rank("plain"), "{out}");
    }

    #[test]
    fn an_open_hand_with_no_yaku_is_worth_nothing() {
        let out = value_table(&[
            "23445m234p33667s",
            "--open",
            "--dora",
            "1m",
            "--yaku-slack",
            "0",
        ]);
        let plain = out.lines().find(|l| l.contains("plain")).unwrap();
        assert!(plain.contains("no yaku"), "{out}");
        // Closed, the same hand can always riichi.
        let closed = value_table(&["23445m234p33667s", "--dora", "1m", "--yaku-slack", "0"]);
        let plain = closed.lines().find(|l| l.contains("plain")).unwrap();
        assert!(!plain.contains("no yaku"), "{closed}");
    }

    #[test]
    fn a_dragon_pair_makes_yakuhai_the_better_goal() {
        // The chun pair is one draw from a triplet, so the
        // yakuhai goal costs nothing over the plain one and
        // doubles the han.
        let out = value_table(&["234m567p11s99sCC3z", "--yaku-slack", "0"]);
        let rows: Vec<&str> = out.lines().skip(2).collect();
        assert!(rows[0].contains("yakuhai(C)"), "{out}");
        assert!(rows[1].contains("plain"), "{out}");
    }

    #[test]
    fn the_yakuhai_triplet_is_shown_rather_than_hidden() {
        // The chun pair is held out of the tree, which answers
        // for one mentsu fewer. It still has to be visible: a
        // tree with no 7z in it is not the hand being planned.
        let out = value_report(&["234m567p11s99sCC3z"]);
        let held = out
            .lines()
            .find(|l| l.contains("Held:"))
            .unwrap_or_else(|| panic!("{out}"));
        assert!(held.contains("(77z)"), "{out}");
        assert!(held.contains("1m:1"), "one more copy: {out}");
        assert!(held.contains("acc=7z×2"), "two copies left: {out}");
        assert!(held.contains("3m+1p"), "what the tree answers for: {out}");
    }

    #[test]
    fn a_wind_is_only_a_yaku_once_the_seat_is_known() {
        let hand_str = "234m567p11s99sEE3z";
        let blind = value_table(&[hand_str, "--yaku-slack", "0"]);
        assert!(
            !blind.contains("yakuhai(E)"),
            "with no seat or round, East is nobody's yaku: {blind}"
        );
        let seated = value_table(&[hand_str, "--yaku-slack", "0", "--seat", "E"]);
        assert!(seated.contains("yakuhai(E)"), "{seated}");
        // Seat and round both East is a double East, two han.
        let double = value_table(&[hand_str, "--yaku-slack", "0", "--seat", "E", "--round", "E"]);
        let row = |out: &str| {
            out.lines()
                .find(|l| l.contains("yakuhai(E)"))
                .unwrap()
                .to_owned()
        };
        assert!(
            row(&double).split_whitespace().nth(3).unwrap()
                > row(&seated).split_whitespace().nth(3).unwrap(),
            "double East must score more han\n{double}"
        );
    }

    #[test]
    fn chanta_is_priced_and_ranked_from_its_own_acceptance() {
        // 123m 789p 111s EEE 99s: every block touches an end,
        // so chanta is already there and outscores the plain
        // reading of the same tiles.
        let out = value_table(&["123m789p111s99sEE1z", "--yaku-slack", "0"]);
        let chanta = out.lines().find(|l| l.contains("chanta")).unwrap();
        assert!(chanta.contains("3900"), "{out}");
        assert!(chanta.contains("100.0%"), "{out}");
        // Junchan has no plan tree either, but it does have
        // odds: they come from the constrained distance, which
        // is what its own acceptance is measured against.
        let far = value_table(&["123m789p111s99sEE1z", "--yaku", "junchan"]);
        let junchan = far.lines().find(|l| l.contains("junchan")).unwrap();
        assert!(junchan.contains("7700"), "{far}");
        assert!(junchan.contains("(asked for)"), "{far}");
        assert!(!junchan.contains(" -    "), "junchan is ranked now: {far}");
    }

    #[test]
    fn toitoi_is_offered_only_when_asked_for() {
        let hand_str = "11m22p33s44s55s66s7z";
        assert!(
            !value_table(&[hand_str]).contains("toitoi"),
            "toitoi is suppressed by default: calls are not modelled"
        );
        let asked = value_table(&[hand_str, "--yaku", "toitoi"]);
        let row = asked.lines().find(|l| l.contains("toitoi")).unwrap();
        assert!(row.contains("(asked for)"), "{asked}");
    }

    #[test]
    fn pinfu_will_not_pair_a_dragon() {
        // Four runs are in place; the only pair on offer is a
        // chun pair, which scores a yakuhai and so is not a
        // pinfu pair. Pinfu must therefore build one elsewhere.
        let out = value_table(&["123m456m789m123p CC", "--yaku", "pinfu"]);
        let pinfu = out.lines().find(|l| l.contains("pinfu")).unwrap();
        let plain = out.lines().find(|l| l.contains("plain")).unwrap();
        let away = |row: &str| {
            row.split_whitespace()
                .nth(1)
                .and_then(|d| d.parse::<u8>().ok())
                .unwrap()
        };
        assert_eq!(away(plain), 0, "{out}");
        assert!(away(pinfu) > 0, "a chun pair is not a pinfu pair: {out}");
    }

    #[test]
    fn pinfu_pairs_a_wind_that_scores_nothing_here() {
        // The same shape with a south pair: worthless as a
        // yakuhai in the east round from the east seat, and so
        // a perfectly good pinfu pair — but only once the seat
        // and round are known.
        let hand_str = "123m456m789m123p SS";
        let known = value_table(&[hand_str, "--yaku", "pinfu", "--seat", "E", "--round", "E"]);
        let blind = value_table(&[hand_str, "--yaku", "pinfu"]);
        let away = |out: &str| {
            out.lines()
                .find(|l| l.contains("pinfu"))
                .unwrap()
                .split_whitespace()
                .nth(1)
                .and_then(|d| d.parse::<u8>().ok())
                .unwrap()
        };
        assert_eq!(away(&known), 0, "{known}");
        assert!(
            away(&blind) > 0,
            "an unknown wind is treated as one that might score: {blind}"
        );
    }

    #[test]
    fn a_named_yaku_is_analysed_however_far_off_it_is() {
        let hand_str = "3m123456p2278s11z";
        assert!(
            !value_table(&[hand_str]).contains("chinitsu"),
            "chinitsu is far too distant to volunteer"
        );
        let forced = value_table(&[hand_str, "--yaku", "chinitsu(p)"]);
        assert!(forced.contains("chinitsu(p)"), "{forced}");
        assert!(forced.contains("(asked for)"), "{forced}");
    }

    fn render_slack(
        hand_str: &str,
        mg: u8,
        pg: u8,
        all_views: bool,
        mode: Mode,
        slack: u8,
    ) -> String {
        let tehai = hand(hand_str).unwrap();
        let root = analyze_hand_slack(&tehai, mg, pg, ViewStyle::Refined, slack);
        let mut live = [0_u8; 34];
        for (l, &c) in live.iter_mut().zip(tehai.iter()) {
            *l = 4_u8.saturating_sub(c);
        }
        let mut out = String::new();
        let opts = RenderOpts {
            color: ColorStyle::disabled(),
            all_views,
            mode,
            live,
            slack,
            budget: slack,
            horizon: DEFAULT_PLAN_HORIZON,
            unseen: unseen_of(&live),
            score: Score::default(),
            inherited: 1.,
        };
        render_group(&mut out, &root, 0, opts, None);
        out
    }

    fn render_scored(hand_str: &str, mg: u8, pg: u8, score: Score) -> String {
        let tehai = hand(hand_str).unwrap();
        let root = analyze_hand_slack(&tehai, mg, pg, ViewStyle::Refined, 0);
        let mut live = [0_u8; 34];
        for (l, &c) in live.iter_mut().zip(tehai.iter()) {
            *l = 4_u8.saturating_sub(c);
        }
        let mut out = String::new();
        let opts = RenderOpts {
            color: ColorStyle::disabled(),
            all_views: false,
            mode: Mode::Plan,
            live,
            slack: 0,
            budget: 0,
            horizon: DEFAULT_PLAN_HORIZON,
            unseen: unseen_of(&live),
            score,
            inherited: 1.,
        };
        render_group(&mut out, &root, 0, opts, None);
        out
    }

    /// The trailing percentages of every plan row, in order.
    fn plan_percentages(rendered: &str) -> Vec<u32> {
        rendered
            .lines()
            .filter_map(|l| l.trim_end().strip_suffix('%'))
            .filter_map(|l| l.rsplit(' ').next()?.parse().ok())
            .collect()
    }

    #[test]
    fn split_scoring_divides_a_group_instead_of_quoting_its_leader() {
        // Two uneven exact plans, so summing and maxing differ.
        let kinds = |k: &[ScoreKind]| Score::from_kinds(k);
        let leader = plan_percentages(&render_scored("44578m", 2, 0, kinds(&[ScoreKind::Plans])));
        assert_eq!(leader.len(), 2, "{leader:?}");
        assert_eq!(leader.iter().copied().max(), Some(100), "{leader:?}");
        let split = plan_percentages(&render_scored("44578m", 2, 0, kinds(&[ScoreKind::Split])));
        assert_eq!(split.len(), 2, "{split:?}");
        let total: u32 = split.iter().sum();
        assert!((99..=101).contains(&total), "{split:?} sums to {total}");
        assert!(
            split[0] > split[1],
            "the leader keeps the larger split: {split:?}"
        );
    }

    #[test]
    fn score_kinds_are_independent_switches() {
        assert_eq!(Score::from_kinds(&[]), Score::default());
        let bare = Score::from_kinds(&[ScoreKind::Plans, ScoreKind::Cells]);
        assert!(bare.plans && !bare.split && !bare.cumulative);
        assert!(!bare.annotates(1) && bare.annotates(2));
        let all = Score::from_kinds(&[ScoreKind::All]);
        assert!(!all.plans, "cell odds do not drag in the plan column");
        assert!(all.annotates(1) && all.annotates(2));
        // Both modifiers imply the column they modify.
        let modifiers = Score::from_kinds(&[ScoreKind::Split, ScoreKind::Cumulative]);
        assert!(modifiers.plans && modifiers.split && modifiers.cumulative);
        // 'none' wins wherever it appears in the list.
        assert_eq!(
            Score::from_kinds(&[ScoreKind::All, ScoreKind::None]),
            Score::default()
        );
    }

    #[test]
    fn cumulative_scoring_multiplies_through_the_nesting() {
        let hand = "1345678m2456p9s11z";
        let flat = plan_percentages(&render_scored(
            hand,
            4,
            1,
            Score::from_kinds(&[ScoreKind::Plans]),
        ));
        let deep = plan_percentages(&render_scored(
            hand,
            4,
            1,
            Score::from_kinds(&[ScoreKind::Plans, ScoreKind::Cumulative]),
        ));
        assert_eq!(flat.len(), deep.len(), "{flat:?} vs {deep:?}");
        assert!(
            flat.iter().zip(&deep).any(|(f, d)| d < f),
            "nesting under a sub-100% plan must shrink the row: {flat:?} vs {deep:?}"
        );
        assert!(
            flat.iter().zip(&deep).all(|(f, d)| d <= f),
            "a cumulative row is never larger than its group-local one: {flat:?} vs {deep:?}"
        );
    }

    fn render_opts(hand_str: &str, mg: u8, pg: u8, all_views: bool, mode: Mode) -> String {
        render_slack(hand_str, mg, pg, all_views, mode, 0)
    }

    fn render(hand_str: &str, mg: u8, pg: u8) -> String {
        render_opts(hand_str, mg, pg, false, Mode::Shape)
    }

    #[test]
    fn default_goals_match_hand_sizes() {
        assert_eq!(default_goal(13), (4, 1));
        assert_eq!(default_goal(14), (4, 1));
        assert_eq!(default_goal(7), (2, 1));
        assert_eq!(default_goal(6), (2, 0));
        assert_eq!(default_goal(5), (1, 1));
        assert_eq!(default_goal(2), (0, 1));
    }

    #[test]
    fn disabled_style_output_has_no_ansi_sequences() {
        let out = render("234456m123p789s11z", 4, 1);
        assert!(!out.contains('\x1b'));
    }

    #[test]
    fn nested_group_renders_views_with_acceptance() {
        let out = render("3456778m", 2, 1);
        assert!(out.contains("[345m]"), "output:\n{out}");
        assert!(out.contains("Group: 6778m"), "output:\n{out}");
        assert!(out.contains("acc=7m×2"), "output:\n{out}");
        assert!(out.contains("View 1"), "output:\n{out}");
    }

    #[test]
    fn goal_shares_render_alternatives() {
        let out = render("2344556m123p789s1z", 4, 1);
        assert!(out.contains("goals 2m|2m+1p:1"), "output:\n{out}");
    }

    /// Collapses alignment padding so assertions don't depend
    /// on column widths.
    fn collapse(out: &str) -> String {
        out.lines()
            .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn shape_mode_shows_structure_without_plans() {
        let out = render("34789m77p2355779s", 4, 1);
        let collapsed = collapse(&out);
        // Plans are plan mode's job; shape mode is structure
        // only, with per-share distances on the goals line.
        assert!(!out.contains("Plan"), "output:\n{out}");
        assert!(!out.contains("dist="), "output:\n{out}");
        // Single-block groups collapse onto one line under
        // their block token...
        assert!(
            collapsed.contains("(34m) goals cut|1m:1 acc=25m×8 imp=34m×6"),
            "output:\n{out}"
        );
        assert!(
            collapsed.contains("<77p> goals cut|1p|1m:1"),
            "output:\n{out}"
        );
        assert!(!out.contains("Group: 34m"), "output:\n{out}");
        // ...while groups with several readings keep their
        // View structure.
        assert!(
            collapsed.contains("Group: 2355779s goals 1m+1p:1|2m:2|2m+1p:2|3m:3"),
            "output:\n{out}"
        );
        assert!(out.contains("View 1"), "output:\n{out}");
    }

    #[test]
    fn cut_only_views_are_hidden_by_default() {
        let out = render("34789m77p2355779s", 4, 1);
        assert!(!out.contains("3m 4m"), "output:\n{out}");
        assert!(!out.contains("7p 7p"), "output:\n{out}");
        // Complete plans legitimately show acc=-, but no
        // remaining view should (those were all cut-only).
        assert!(!out.contains("View 1  acc=-"), "output:\n{out}");
        assert!(!out.contains("View 2  acc=-"), "output:\n{out}");
        // 34m collapses to a single one-block view, so it
        // renders as its token, without a Group header.
        let collapsed = collapse(&out);
        assert!(
            collapsed.contains("(34m) goals cut|1m:1 acc=25m×8 imp=34m×6"),
            "output:\n{out}"
        );

        let all = render_opts("34789m77p2355779s", 4, 1, true, Mode::Shape);
        assert!(all.contains("3m 4m"), "output:\n{all}");
        assert!(all.contains("7p 7p"), "output:\n{all}");
    }

    #[test]
    fn plan_mode_commits_groups_and_filters_views() {
        let out = render_opts("34789m77p2355779s", 4, 1, false, Mode::Plan);
        let collapsed = collapse(&out);
        // Each root plan becomes a subtree of committed groups...
        assert!(
            collapsed.contains("Plan: (34m) [789m] <77p> 2355779s→2m:2 acc=25m145678s×28"),
            "output:\n{out}"
        );
        assert!(
            collapsed.contains("Group: 2355779s →2m:2 acc=145678s×20"),
            "output:\n{out}"
        );
        // ...while cut, complete and one-away shapes stay in
        // their plan cells without subtrees of their own...
        assert!(!out.contains("Group: 77p"), "output:\n{out}");
        assert!(!out.contains("Group: 34m"), "output:\n{out}");
        assert!(!out.contains("Group: 23s"), "output:\n{out}");
        // ...views are merged rather than nested: no View
        // headers, with rows from different block readings of
        // the same tiles listed together in view order...
        assert!(!out.contains("View"), "output:\n{out}");
        assert!(
            collapsed.contains("Plan: (23s) 55779s→1m:1"),
            "output:\n{out}"
        );
        assert!(
            collapsed.contains("Plan: 235s→1m:1 5779s→1m:1"),
            "output:\n{out}"
        );
        // ...and committing to 2m+1p resolves 2355779s to a
        // single plan, so its cells are pre-expanded into the
        // root plan row rather than nested one level down.
        assert!(
            collapsed.contains("Plan: (34m) [789m] ~77p (23s) 55779s→1m+1p:1 acc=25m14578s×24"),
            "output:\n{out}"
        );
        assert!(!out.contains("Group: 2355779s  →2m+1p:2"), "output:\n{out}");
        // One-away shapes resolving into more than one block
        // still expand: 1m+1p must show which tiles take the
        // pair.
        assert!(
            collapsed.contains("Group: 2355779s →1m+1p:1"),
            "output:\n{out}"
        );
        assert!(
            collapsed
                .contains("Group: 55779s →1m+1p:1 acc=578s×8 imp=3469s×14\nPlan: <55s> 779s→1m:1"),
            "output:\n{out}"
        );
    }

    #[test]
    fn plan_mode_pre_expands_sole_plan_subtrees() {
        let out = render_opts("34789m77p2355779s", 4, 1, false, Mode::Plan);
        let collapsed = collapse(&out);
        // 5779s committed to 2m resolves to a single plan, so
        // instead of a one-line subtree its cells replace the
        // 5779s cell in the parent rows...
        assert!(
            collapsed.contains("Plan: ~235s (57s) (79s) acc=68s×8"),
            "output:\n{out}"
        );
        assert!(
            collapsed.contains("Plan: 235s→1m:1 (57s) (79s) acc=1468s×16"),
            "output:\n{out}"
        );
        assert!(!out.contains("Group: 5779s"), "output:\n{out}");
        // ...while a group with several committed plans still
        // gets its subtree.
        assert!(out.contains("Group: 55779s"), "output:\n{out}");
    }

    #[test]
    fn slack_zero_hides_upside() {
        let out = render_slack("3478p344567899s", 4, 1, false, Mode::Plan, 0);
        assert!(!out.contains("Plan+"), "output:\n{out}");
        assert!(!out.contains('«'), "output:\n{out}");
        let collapsed = collapse(&out);
        assert!(
            collapsed.contains("Plan: (34p) (78p) [345s] ~4s [678s] <99s> acc=2569p×16"),
            "output:\n{out}"
        );
    }

    #[test]
    fn slack_surfaces_upside_plans() {
        let out = render_slack("3478p344567899s", 4, 1, false, Mode::Plan, 1);
        let collapsed = collapse(&out);
        // The sole exact plan still leads, rendered exactly as
        // without slack...
        assert!(
            collapsed.contains("Plan: (34p) (78p) [345s] ~4s [678s] <99s> acc=2569p×16"),
            "output:\n{out}"
        );
        // ...and the flexible souzu run now carries the upside:
        // three mentsu plus the pair at one extra tile, promoted
        // by the improvement draws that reorganize it.
        assert!(
            collapsed.contains("Plan+: ~34p (78p) 344567899s→3m+1p:2 promo=234569s×17"),
            "output:\n{out}"
        );
        // The committed upgrade subtree shows exact realizations.
        assert!(
            collapsed.contains("Group: 344567899s →3m+1p:2 acc=234569s×17"),
            "output:\n{out}"
        );
        assert!(
            collapsed.contains("Plan: 3445s→2m:2 [678s] <99s>"),
            "output:\n{out}"
        );
    }

    #[test]
    fn upgrade_goals_annotate_shape_mode() {
        let out = render_slack("3478p344567899s", 4, 1, false, Mode::Shape, 1);
        let collapsed = collapse(&out);
        assert!(
            collapsed.contains("Group: 344567899s goals 2m+1p|«3m:1»|«3m+1p:2»"),
            "output:\n{out}"
        );
        assert!(
            collapsed.contains("(34p) goals 1m:1|«1p:1»"),
            "output:\n{out}"
        );
        assert!(!out.contains("Plan"), "output:\n{out}");
    }

    #[test]
    fn slack_budget_is_per_path() {
        // A Plan+ row must never sit inside another Plan+
        // subtree: the slack budget is spent once per path.
        for (hand_str, mg, pg) in [
            ("3478p344567899s", 4, 1),
            ("3478p1344567899s", 4, 1),
            ("34789m77p2355779s", 4, 1),
            ("2344556m123p789s1z", 4, 1),
        ] {
            let out = render_slack(hand_str, mg, pg, false, Mode::Plan, 1);
            let mut upside_indents: Vec<usize> = Vec::new();
            for line in out.lines() {
                let indent = line.len() - line.trim_start().len();
                while upside_indents.last().is_some_and(|&i| indent <= i) {
                    upside_indents.pop();
                }
                if line.trim_start().starts_with("Plan+") {
                    assert!(
                        upside_indents.is_empty(),
                        "nested Plan+ in {hand_str}:\n{out}"
                    );
                    upside_indents.push(indent);
                }
            }
        }
    }

    #[test]
    fn plan_mode_all_views_expands_every_shape() {
        let out = render_opts("34789m77p2355779s", 4, 1, true, Mode::Plan);
        assert!(out.contains("~77p"), "output:\n{out}");
        // Committed single-block groups still collapse onto
        // their token line, brackets carrying the share and
        // stats following.
        assert!(out.contains("(34m)  acc=25m×8"), "output:\n{out}");
        // A complete pair's line is just its token.
        assert!(out.contains("<77p>\n"), "output:\n{out}");
    }
}
