use clap::parser::ValueSource;
use clap::{CommandFactory, FromArgMatches, Parser, ValueEnum};
use riichi::algo::shanten;
use riichi::algo::structure::{
    Block, GoalShape, MAX_EXACT_DISTANCE, Node, PlainShape, Plan, PlanScorer, ShapeStats,
    TileGroup, View, ViewStyle, analyze_hand_slack, analyze_hand_with_live, cell_wait_equivalent,
    enumerate_plans_multi, node_wait_equivalent, shape_completion, shape_distance,
    shape_stats_with_live, unseen_of,
};
use riichi::algo::yaku::{
    Arrangement, Cell, ConstrainedShape, Context, PlannedBlock, Pricer, Yaku, count_dora, points,
};
use riichi::hand::{hand, hand_with_aka};
use riichi_cli_tools::format_shanten;
use std::cmp::Ordering;
use std::collections::HashMap;
use std::fmt::Write as _;
use std::io::{self, IsTerminal};

const DETAIL_LINE_INDENT: &str = "  ";

const LEGEND: &str = "\
Reading the output:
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
  shanten        a whole hand's distance — on the Tiles: line and
                 a --value reading's row — is given in standard
                 riichi terms: complete, tenpai (one tile away),
                 then N-shanten (N+1 tiles away). It is standard
                 form (4 mentsu + 1 pair) shanten; where chiitoitsu
                 or kokushi is strictly closer, the Tiles: line
                 names that too ('3-shanten; chiitoitsu: tenpai'),
                 but the rest of the analysis is standard form only.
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
                 goals and stats — nested in a view, the goals
                 only when it has more than one share; otherwise
                 it reads as a plain block. In shape mode every
                 unfinished block (a taatsu, or a group's lone
                 tile with a share) shows its uke/imp; finished
                 blocks show nothing extra.
  goals cut|2m|2m+1p:1
                 valid (mentsu, pair) shares this group may contribute
                 to its parent; several can be optimal simultaneously.
                 ':N' marks a share N tiles away (omitted when 0);
                 the group's own distance is the smallest of them.
                 Share distances are tile counts, not shanten:
                 a plan's shares add up to the hand's tiles away
                 (shanten + 1), which shanten numbers would not —
                 shares 2m:2 and 1m+1p:1 beside complete blocks
                 make a hand three tiles away, 2-shanten. Plan
                 cells (→2m:2) and «1m:1» count the same way.
                 'cut' means the group contributes nothing
  Plan           one jointly feasible split of a goal across the
                 sibling shapes of a view; each cell assigns one
                 share to one sibling: block cells carry it in
                 their brackets, group cells annotate it
                 (2355779s→2m:2). The shares
                 sum to the goal — so a share on one sibling is only
                 ever reachable in the combinations shown — and the
                 line ends with the plan's committed acceptance.
                 Plans belong to a view (one block reading of the
                 tiles); when several views survive, their plans
                 are listed together, likeliest to complete in
                 the draws left first (see --turn; under --value,
                 best ev first) — rows name their shapes, so each
                 stands alone.
                 By default (--mode=plan) each plan is its own
                 subtree: every group below is committed to its
                 share (Group: 55779s 1m+1p:1), with views,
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
                 complement to the plan tree. Under --value it is
                 that same tree with every goal the list would
                 offer hung on the tiles that reach it: a yaku
                 restricting which tiles may be held reduces the
                 hand to a smaller one, and where that smaller
                 hand is already a group it hangs there as
                 another share those tiles can be read for
                 (goals 3m|4m:2|4m+1p+chinitsu(m):4 ev=777, with
                 its own readings among the group's views), the
                 cut being what unlocks it. Where the reduction cuts
                 across a group instead — tanyao strikes
                 terminals from inside one — there is no group to
                 belong under and the goal heads a tree of its
                 own after the plain one. The same goals are offered
                 either way; only the showing differs
  Readings (--value)
                 every way the hand can be read, in one list,
                 best expected value first. A Plan row is one
                 reading: its cells, then its shanten, its
                 own odds of arriving (p=), what it pays (ev=)
                 and the yaku, riichi and dora that make up its
                 han. A reading that aims at a yaku is a reading
                 that throws more tiles away, so it appears in
                 the same list with its discards as cut cells —
                 there is no separate goal analysis, and the
                 yaku a reading lands are in its credits rather
                 than in a heading. Only the best reading and
                 the best that throws nothing away unfold their
                 groups into subtrees.
  which goals   every row is a reading; a goal with nothing
                 worth showing is left out rather than summarised
                 on a line of its own, since a summary is not a
                 reading and cannot be compared with one. A goal
                 is shown when its best reading is worth at least
                 as much as the *weakest* reading of the hand as
                 it stands at the best shanten — the line to beat
                 is the cheapest thing already on offer, not the
                 dearest, so an expensive goal several draws
                 further out can still earn its place. It is
                 dropped when the hand already lands it for
                 certain on a reading above, when a yaku that
                 supersedes it is no further off, when it holds
                 the same tiles as another reading while
                 accepting fewer of them (you cannot narrow your
                 own wait to chase a yaku — passing the tile is
                 furiten), and, for a family like the seven
                 sanshoku, when it is not the closest member.
                 --yaku overrides all of it. Chanta, junchan,
                 pinfu and toitoi have no plan tree — they
                 constrain which blocks may be built rather than
                 which tiles may be held, so the ordinary
                 decomposition would plan blocks they forbid —
                 and their readings are enumerated from their
                 legal blocks instead. Ittsu and the sanshoku
                 pair do have a tree: they forbid nothing and
                 instead demand particular blocks, which are
                 held out of the tree and shown in front of it
                 the way a yakuhai triplet is
  yaku (N%)      a yaku a reading reaches without paying a draw
                 is reachable, not certain: 123m23m789p111s99s
                 is one tile from junchan and one tile from a
                 thousand points, and which it becomes is
                 decided by whether the 1m or the 4m arrives. A
                 row therefore names every outcome it has with
                 the share of its completions that lands there,
                 and its ev is the average. One draw from home
                 those shares are exact — the winning tiles,
                 weighted by their copies — so the outcome names
                 them: 'riichi+junchan+iipeiko(123m) 5 han 8000
                 (1m, 43%) · riichi 1 han 1000 (4m, 57%)' says
                 the 1m is the takame and the 4m is not.
                 Further out no
                 tile is decided yet, the shares come from the
                 odds of completing under each yaku's own
                 constraint, and the outcome carries a bare
                 percentage. A row with one outcome is one whose
                 yaku is not in doubt
  ev=N           the hand's own odds of arriving, split between
                 the readings by their relative completion and
                 multiplied by what each pays. The readings of
                 the hand as it stands that the list shows
                 therefore sum to the figure in the header.
                 Prices are a non-dealer ron at 30 fu, and every
                 one is a floor: no --dora means no dora; fu
                 above 30 is not counted; menzen tsumo, ippatsu,
                 ura dora, double riichi and the situational yaku
                 (haitei, houtei, rinshan, chankan) are not
                 counted; chiitoitsu, kokushi and every yakuman
                 are not modelled, nor are sanankou, sankantsu,
                 shousangen or honroutou, so a closed toitoi is
                 understated by at least sanankou's 2 han;
                 ryanpeiko is credited only as its two iipeiko
                 (2 han, not 3); calls are not modelled so an
                 open hand's odds are the closed ones; and pinfu
                 is credited on its blocks alone because the
                 two-sided wait is not modelled. 'ev=0*' is a
                 floor rather than a measurement: the completion
                 recursion returns an honest zero for a shape
                 more than four tiles from its target (a whole
                 hand at 4-shanten or worse) instead of guessing,
                 so those readings are unranked among themselves
                 and sort below every reading that was actually
                 scored. A reading that needs more draws than
                 are left is an exact ev=0, with no star.
                 Off unless --value is passed: by default the
                 tool ranks on speed alone and shows the hand's
                 own plan tree, and a hand shorter than 13
                 tiles is always ranked that way
  uke=tiles×N    ukeire: tiles that bring the shape closer to a goal
                 share; N counts live copies (4 minus copies
                 already in the hand); 'uke=-' means no tile
                 does, as for a complete shape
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
                 slack budget. Its own distance is always shown,
                 :0 included
  --fractal      a table of discards, best EV first. hand is the
                 shanten after the discard and uke the tiles that
                 lower it, with their unseen copies. The next
                 --horizon own draws are searched exactly, drawn
                 without replacement from the unseen tiles (all
                 but the hand, --visible and --dora, or exactly
                 --pool), with the best discard chosen after
                 every draw. win is the chance of a tsumo within
                 those draws; EV the expected tsumo receipts, a
                 miss counting zero; payoff the average win when
                 there is one ('—' when no win is reachable),
                 to two significant figures below 0.1%. Without
                 --horizon the search covers the draws the
                 nearest discard needs to win plus one to spare,
                 dropping the spare when it would exceed
                 --max-work (as it does for a few 2-shanten hands
                 and most worse ones); the header says which.
                 --branches lists each top discard's first draws:
                 the cut that follows (tsumogiri when it is the
                 draw), the hand it leaves with its uke, and that
                 line's part of the row's win and EV. Self-draw
                 only: no calls, ron, riichi or opponents

Exit status: 0 on success; 2 when the input is refused or the
analysis cannot finish, with the reason after 'error:'.";

#[derive(Parser, Debug)]
#[command(author, version, about, after_long_help = LEGEND)]
struct Args {
    /// Hand string (e.g. 234456m123p789s11z)
    hand: String,

    /// Mentsu goal, 0-4 (default: derived from hand size)
    #[arg(long, value_parser = clap::value_parser!(u8).range(0..=4))]
    mg: Option<u8>,

    /// Pair goal, 0-1 (default: derived from hand size)
    #[arg(long, value_parser = clap::value_parser!(u8).range(0..=1))]
    pg: Option<u8>,

    /// One view per interpretation instead of factoring shared
    /// blocks out into nested groups, within each group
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

    /// Current turn (1-18). Plans are ordered by how likely they
    /// are to complete in the draws you have left (18 - turn),
    /// so the turn decides whether a slow but wide shape has
    /// time to pay off: early, a lone tile two draws from a
    /// mentsu can outrank a narrow taatsu one draw away; late,
    /// it cannot
    #[arg(long, default_value_t = 6, value_parser = clap::value_parser!(u8).range(1..=18))]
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
    #[arg(long, value_parser = parse_indicators)]
    dora: Option<Indicators>,

    /// Value the hand as one you intend to open. Costs the
    /// riichi han the closed assumption grants, and scores the
    /// flushes one lower. Does not yet change completion odds —
    /// calls are not modelled
    #[arg(long)]
    open: bool,

    /// Seat wind (E/S/W/N). Without it the wind yaku are simply
    /// not candidates: the analysis is blind to them rather than
    /// guessing which wind scores. --fractal cannot be blind to
    /// winds: it assumes seat S and round E, and says so
    #[arg(long, value_parser = parse_wind)]
    seat: Option<u8>,

    /// Round wind (E/S/W/N), as --seat
    #[arg(long, value_parser = parse_wind)]
    round: Option<u8>,

    /// Rank the hand's readings by what they are worth rather
    /// than by speed alone: one list of every way to read the
    /// hand, priced by the yaku it lands. Off by default, which
    /// ranks on speed and shows the hand's own plan tree; never
    /// available for a hand shorter than 13 tiles, which has no
    /// value to speak of. Red fives (0m/0p/0s) count as plain
    /// fives here: aka dora are not priced
    #[arg(long)]
    value: bool,

    /// Analyse this yaku whatever it costs, bypassing the slack
    /// and value filters (e.g. --yaku chinitsu(s)), and always
    /// expanded into readings however far off it is. Naming one
    /// this hand cannot score or reach is an error rather than
    /// silence. Repeatable.
    /// A bare 'honitsu', 'chinitsu' or 'ittsu' means every
    /// suit; a bare 'sanshoku', 'doukou' or 'iipeiko', every
    /// number (e.g. --yaku iipeiko(234m))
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
    /// 0 (the default) restores exact-only output; at most 1
    #[arg(long, default_value_t = 0, value_parser = clap::value_parser!(u8).range(0..=1))]
    slack: u8,

    #[command(flatten)]
    fractal: riichi_cli_tools::discard_ev::Options,
}

/// `--seat` and `--round`: one wind, as its tile id.
fn parse_wind(text: &str) -> Result<u8, String> {
    const EXPECTED: &str = "expected one wind: E, S, W, N or 1z-4z";
    let counts = hand(text).map_err(|e| format!("{EXPECTED} ({e})"))?;
    match (27..31).find(|&t| counts[t] > 0) {
        Some(t) if counts.iter().sum::<u8>() == 1 => Ok(t as u8),
        _ => Err(EXPECTED.to_owned()),
    }
}

/// `--dora`: the indicators as written, and as tiles.
#[derive(Debug, Clone)]
struct Indicators {
    text: String,
    tiles: Vec<u8>,
}

fn parse_indicators(text: &str) -> Result<Indicators, String> {
    let counts = hand(text).map_err(|e| format!("expected tiles, e.g. 3m5p ({e})"))?;
    let tiles: Vec<u8> = (0..34_u8)
        .flat_map(|t| std::iter::repeat_n(t, counts[t as usize] as usize))
        .collect();
    if tiles.len() > 5 {
        return Err(format!(
            "{} indicators given; there are at most five",
            tiles.len()
        ));
    }
    Ok(Indicators {
        text: text.to_owned(),
        tiles,
    })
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
    /// Blocks held out of the analysis — the yakuhai triplet,
    /// or an ittsu's three runs — with what the hand already
    /// holds toward each.
    committed: Vec<PlannedBlock>,
    /// The ways a block-constrained yaku can read this hand.
    /// It has no tree — the ordinary decomposition would plan
    /// blocks it forbids — but the constraint is what makes
    /// that unnecessary: its legal blocks are a fixed list, so
    /// the readings can simply be enumerated, and each one is
    /// already a plan with nothing left to interpret below it.
    arrangements: Vec<Arrangement>,
    /// Tiles of the hand this goal's tree does not contain,
    /// because aiming at it means discarding them. They are
    /// part of the reading and are shown as cut cells, so a
    /// restricted row still accounts for all thirteen tiles.
    cut: Vec<u8>,
    distance: u8,
    points: i32,
    /// Completion odds of this goal's best exact plan, when
    /// there are plans to score.
    odds: Option<f64>,
    /// Named on the command line, so shown whatever it costs.
    forced: bool,
    /// What this goal's plans are priced against, for the goal
    /// whose tree reads the hand as it stands. Only the plain
    /// goal has one: a yaku goal's tree reads a hand with tiles
    /// struck out of it, so its plans are not readings of the
    /// hand you hold.
    pricing: Option<Pricing>,
}

impl ValueGoal {
    fn ev(&self) -> Option<f64> {
        Some(self.odds? * f64::from(self.points))
    }

    /// Whether this goal's zero odds are a floor; see
    /// [`unscored`].
    fn floored(&self, horizon: u8) -> bool {
        self.odds
            .is_some_and(|odds| unscored(odds, self.distance, horizon))
    }
}

/// The odds that a goal is reached within the horizon, as one
/// whole-hand recursion rather than a product over cells.
///
/// The plan trees score their cells independently, which is
/// right for ranking plans over the same cells — the error is
/// common to both sides — and wrong for ranking one goal
/// against another, because a distant goal has more unfinished
/// cells for the error to accumulate over. The reading list
/// compares goals, so it asks the whole hand at once, and asks
/// every goal the same way: the only difference between a plain
/// goal and a chanta one is which [`GoalShape`] measures the
/// distance.
fn goal_odds(shape: &mut dyn GoalShape, counts: &[u8; 34], share: (u8, u8), draws: Draws) -> f64 {
    shape_completion(
        shape,
        counts,
        share,
        &draws.live,
        draws.unseen,
        draws.horizon,
    )
}

/// The tiles a restricted goal leaves behind: what the hand
/// holds, less what its tree plans and less the block it holds
/// out. Rendering them keeps a restricted reading honest — it
/// is still a reading of all thirteen tiles, and the ones it
/// throws away are the price of aiming at it.
fn cut_tiles(tehai: &[u8; 34], kept: &[u8; 34], held: &[PlannedBlock]) -> Vec<u8> {
    let mut left = *tehai;
    for (l, &k) in left.iter_mut().zip(kept.iter()) {
        *l -= k;
    }
    for block in held {
        for (l, &h) in left.iter_mut().zip(block.held.iter()) {
            *l = l.saturating_sub(h);
        }
    }
    (0..34_u8)
        .flat_map(|t| std::iter::repeat_n(t, left[t as usize] as usize))
        .collect()
}

/// The yaku `--yaku` asks for, checked.
///
/// One argument can name many: bare `iipeiko` is every run,
/// bare `honitsu` every suit. So a member that scores nothing
/// or cannot be reached is dropped quietly, and only an
/// argument left with no member at all is an error — otherwise
/// naming a family would fail on whichever of its members the
/// hand happens to have no tiles for.
///
/// Asking is the point: silence in answer to a direct question
/// is indistinguishable from a typo, so an argument that names
/// nothing showable says which of the three things went wrong
/// rather than printing a list without it.
fn forced_yaku(
    names: &[String],
    ctx: Context,
    tehai: &[u8; 34],
    live: &[u8; 34],
    mg: u8,
    pg: u8,
) -> Result<Vec<Yaku>, YakuArgError> {
    let mut forced: Vec<Yaku> = Vec::new();
    for name in names {
        let Some(members) = Yaku::parse(name) else {
            return Err(YakuArgError::Unknown(name.clone()));
        };
        let scoring: Vec<Yaku> = members.iter().copied().filter(|y| y.han(ctx) > 0).collect();
        if scoring.is_empty() {
            return Err(YakuArgError::ScoresNothing {
                name: name.clone(),
                needs_closed: members.iter().all(|y| y.requires_closed()),
            });
        }
        let reachable: Vec<Yaku> = scoring
            .into_iter()
            .filter(|y| y.distance(ctx, tehai, live, mg, pg).is_some())
            .collect();
        if reachable.is_empty() {
            return Err(YakuArgError::Unreachable(name.clone()));
        }
        forced.extend(reachable);
    }
    Ok(forced)
}

/// Why a `--yaku` argument was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
enum YakuArgError {
    /// No yaku goes by this name.
    Unknown(String),
    /// Every member is worth no han here: it needs a closed
    /// hand, or it is a wind that is neither seat nor round.
    ScoresNothing { name: String, needs_closed: bool },
    /// Every scoring member needs tiles the hand can no longer
    /// get.
    Unreachable(String),
}

impl std::fmt::Display for YakuArgError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unknown(name) => write!(
                f,
                "unknown yaku: {name}. Known: tanyao, pinfu, chanta, junchan, \
                 toitoi, honitsu, chinitsu and ittsu (optionally with a suit, as \
                 honitsu(s)), yakuhai (or yakuhai(E/S/W/N/P/F/C)), sanshoku(1-7), \
                 doukou(1-9) and iipeiko (or iipeiko(123m))"
            ),
            Self::ScoresNothing { name, needs_closed } => {
                let why = if *needs_closed {
                    "it needs a closed hand"
                } else {
                    "it is neither this seat's wind nor the round's"
                };
                write!(f, "{name} scores nothing here: {why}")
            }
            Self::Unreachable(name) => write!(
                f,
                "{name} cannot be reached from this hand: the tiles it needs are gone"
            ),
        }
    }
}

/// What the analysis is told about the hand beyond its tiles.
struct Situation {
    ctx: Context,
    /// Dora indicators, as tile ids.
    dora_indicators: Vec<u8>,
    /// Yaku named to be analysed whatever they cost; see
    /// [`forced_yaku`].
    yaku: Vec<String>,
    /// How many tiles over the plain goal's distance a yaku
    /// goal may cost before it is dropped unanalysed.
    yaku_slack: u8,
    /// How a yaku goal's own tree is factored.
    view_style: ViewStyle,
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
    situation: &Situation,
    t: TreeOpts,
) -> Result<Vec<ValueGoal>, YakuArgError> {
    let ctx = situation.ctx;
    let closed = ctx.closed;
    let dora_indicators = &situation.dora_indicators;
    let forced = forced_yaku(&situation.yaku, ctx, tehai, &t.draws.live, mg, pg)?;

    let plain_distance = plain.stats.distance;
    // A closed hand can always riichi, so the plain goal is
    // never worth nothing. An open one cannot: with no yaku
    // there is no legal win, however fast the shape. Dora do
    // not rescue it — they are not a yaku.
    let base_han = u8::from(closed) + count_dora(tehai, dora_indicators);
    let plain_odds = goal_odds(&mut PlainShape, tehai, (mg, pg), t.draws);
    let mut dora_counts = [0_u8; 34];
    for &tile in dora_indicators {
        dora_counts[tile as usize] += 1;
    }
    let mut goals = vec![ValueGoal {
        odds: Some(plain_odds),
        yaku: None,
        live: t.draws.live,
        committed: Vec::new(),
        distance: plain_distance,
        points: if closed { points(base_han) } else { 0 },
        root: Some(plain),
        forced: false,
        arrangements: Vec::new(),
        cut: Vec::new(),
        pricing: Some(Pricing {
            ctx,
            dora: dora_counts,
            hand_odds: plain_odds,
        }),
    }];

    // Anything named on the command line joins the candidates
    // however far off it is; `forced_yaku` has already refused
    // the ones this context cannot score or reach.
    let mut candidates = Yaku::candidates(ctx);
    for yaku in &forced {
        if !candidates.contains(yaku) {
            candidates.push(*yaku);
        }
    }
    // A family is one plan at several numbers, and only its
    // closest member earns a row; see [`Yaku::family`]. Ties go
    // to the one worth more han, which is what makes
    // sanshoku(123) beat sanshoku(234) when both are four draws
    // out and only one of them keeps junchan company.
    let mut closest: HashMap<u8, (u8, u8, Yaku)> = HashMap::new();
    for &yaku in &candidates {
        let (Some(family), Some(d)) = (
            yaku.family(),
            yaku.distance(ctx, tehai, &t.draws.live, mg, pg),
        ) else {
            continue;
        };
        let rank = (d, u8::MAX - yaku.han(ctx), yaku);
        if closest.get(&family).is_none_or(|&best| rank < best) {
            closest.insert(family, rank);
        }
    }
    for yaku in candidates {
        let forced = forced.contains(&yaku);
        if !forced
            && yaku
                .family()
                .and_then(|f| closest.get(&f))
                .is_some_and(|&(_, _, best)| best != yaku)
        {
            continue;
        }
        // A yaku worth no han is one this seat and round do not
        // score — a wind that is neither of ours. Naming one is
        // an error rather than a row, so nothing reaching here
        // is worth showing.
        if yaku.han(ctx) == 0 {
            continue;
        }
        let Some(distance) = yaku.distance(ctx, tehai, &t.draws.live, mg, pg) else {
            continue;
        };
        if !forced && distance > plain_distance.saturating_add(situation.yaku_slack) {
            continue;
        }
        // A shape-constrained yaku has an exact distance and
        // odds, but no tree: the ordinary decomposition would
        // plan blocks it forbids, so it is priced and ranked
        // with nothing shown below the table.
        let Some(red) = yaku.reduce(ctx, tehai, &t.draws.live, mg, pg) else {
            let han = yaku.han(ctx) + u8::from(closed) + count_dora(tehai, dora_indicators);
            let mut shape = ConstrainedShape::new(yaku, ctx, &t.draws.live);
            let odds = shape
                .as_mut()
                .map(|shape| goal_odds(shape, tehai, (mg, pg), t.draws));
            let arrangements = shape
                .as_mut()
                .map(|shape| shape.arrangements(tehai, mg, pg))
                .unwrap_or_default();
            goals.push(ValueGoal {
                yaku: Some(yaku),
                root: None,
                live: t.draws.live,
                committed: Vec::new(),
                odds,
                distance,
                points: points(han),
                forced,
                arrangements,
                cut: Vec::new(),
                pricing: Some(Pricing {
                    ctx,
                    dora: dora_counts,
                    hand_odds: odds.unwrap_or(0.),
                }),
            });
            continue;
        };
        let root = analyze_hand_with_live(
            &red.tiles,
            red.mg,
            red.pg,
            situation.view_style,
            t.slack,
            &red.live,
        );
        // Dora among the tiles this goal can actually use, plus
        // any sitting in the blocks it holds back.
        let held: u8 = red
            .committed
            .iter()
            .map(|block| count_dora(&block.want, dora_indicators))
            .sum();
        let han = yaku.han(ctx) + u8::from(closed) + count_dora(&red.tiles, dora_indicators) + held;
        // The blocks held back still have to arrive, and they
        // draw from the unrestricted wall, so their odds
        // multiply the odds of the tree that answers for the
        // rest of the hand.
        let held_odds: f64 = red
            .committed
            .iter()
            .map(|block| block.odds(&t.draws.live, t.draws.unseen, t.draws.horizon))
            .product();
        let odds = goal_odds(
            &mut PlainShape,
            &red.tiles,
            (red.mg, red.pg),
            t.draws.with_live(red.live),
        ) * held_odds;
        goals.push(ValueGoal {
            odds: Some(odds),
            yaku: Some(yaku),
            live: red.live,
            distance,
            points: points(han),
            root: Some(root),
            forced,
            arrangements: Vec::new(),
            cut: cut_tiles(tehai, &red.tiles, &red.committed),
            committed: red.committed,
            pricing: Some(Pricing {
                ctx,
                dora: dora_counts,
                hand_odds: odds,
            }),
        });
    }
    goals.sort_by(|a, b| match (a.ev(), b.ev()) {
        (Some(x), Some(y)) => y.total_cmp(&x),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => a.distance.cmp(&b.distance),
    });
    Ok(goals)
}

/// The context line above the readings: what was assumed about
/// the hand, and what the analysis is blind to.
fn reading_header(args: &Args, style: ColorStyle, floored: bool) -> String {
    let context = [
        Some(if args.open { "open" } else { "closed, riichi" }.to_owned()),
        args.dora.as_ref().map(|d| format!("dora {}", d.text)),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(", ");
    format!(
        "Readings ({context}), best expected value first{}{}",
        if args.dora.is_none() {
            style.neutral("  [no dora given: every reading priced without dora]")
        } else {
            String::new()
        },
        if floored {
            style.neutral(
                "  [ev=0* is a floor, not a measurement: those readings are \
                 further out than the odds are scored, and sort last]",
            )
        } else {
            String::new()
        }
    )
}

/// One row of the reading list: a reading, with its cells and
/// its price. Every row is a reading of the whole hand — a goal
/// that has nothing worth showing is left out of the list
/// rather than summarised in it.
enum Row<'a> {
    Plan {
        goal: &'a ValueGoal,
        nodes: &'a [Node],
        plan: &'a Plan,
        price: &'a Price,
    },
    /// One reading of a block-constrained yaku: cells like any
    /// other row's, and nothing below it.
    Blocks {
        goal: &'a ValueGoal,
        reading: BlockReading<'a>,
    },
    /// A goal that throws tiles away, as one row: what it cuts,
    /// the blocks it holds back, and everything left as a
    /// single group committed to the share the goal wants of
    /// it.
    ///
    /// Its readings are that group's plans, one level down,
    /// where the rest of the tree keeps its own. Listing them
    /// at the top instead put fifteen ways of resolving one
    /// decision beside the decision itself, and buried the
    /// comparison the list exists for.
    Reduced {
        goal: &'a ValueGoal,
        entry: &'a GoalPlans<'a>,
        price: Price,
    },
}

impl Row<'_> {
    fn price(&self) -> &Price {
        match self {
            Self::Plan { price, .. } => price,
            Self::Blocks { reading, .. } => &reading.price,
            Self::Reduced { price, .. } => price,
        }
    }

    fn ev(&self) -> f64 {
        self.price().ev
    }

    /// Whether this reading's odds are a floor rather than a
    /// measurement. `completion_prob` returns an honest zero
    /// past [`MAX_EXACT_DISTANCE`] rather than an optimistic
    /// estimate, so zero odds there mean "not scored", not
    /// "impossible"; see [`unscored`].
    fn floored(&self) -> bool {
        self.price().floored
    }
}

/// One goal's tree, scored and priced, kept alive so its plans
/// can be borrowed into the reading list.
struct GoalPlans<'a> {
    goal: &'a ValueGoal,
    /// The tree options this goal's plans were read under: the
    /// hand's, with the goal's own live counts.
    tree: TreeOpts,
    /// The whole hand this goal's rows are read against; see
    /// [`PriceCtx`].
    price: PriceCtx,
    views: Vec<&'a View>,
    per_view: Vec<Vec<Plan>>,
    exact: Vec<ScoredPlan>,
}

/// The readings a block-constrained yaku offers, priced.
///
/// Its arrangements divide its odds the way a tree's plans
/// divide a goal's: each is scored on the blocks it still owes,
/// and takes its share of the whole.
fn priced_arrangements<'a>(
    goal: &'a ValueGoal,
    t: TreeOpts,
    valuer: &mut Valuer,
) -> Vec<BlockReading<'a>> {
    let Some(pricing) = goal.pricing else {
        return Vec::new();
    };
    let odds: Vec<f64> = goal
        .arrangements
        .iter()
        .map(|a| a.odds(&t.draws.live, t.draws.unseen, t.draws.horizon))
        .collect();
    let total: f64 = odds.iter().sum();
    let priced: Vec<(&Arrangement, Price)> = goal
        .arrangements
        .iter()
        .zip(&odds)
        .map(|(arrangement, &own)| {
            let cells = arrangement_cells(arrangement);
            let yaku = valuer.pricer.yaku_of(&cells);
            let mut kept = [0_u8; 34];
            for block in &arrangement.blocks {
                for (k, h) in kept.iter_mut().zip(block.held.iter()) {
                    *k += h;
                }
            }
            // Every block of an arrangement is already named, so
            // there is nothing left for the draws to decide: its
            // yaku is not in doubt the way a plan's is.
            let share = if total > 0. { own / total } else { 0. };
            let odds = pricing.hand_odds * share;
            let outcomes = outcomes_of(&cells, &yaku, pricing, t, &kept, odds, valuer);
            let price = Price {
                ev: odds
                    * outcomes
                        .iter()
                        .map(|o| o.share * f64::from(o.points))
                        .sum::<f64>(),
                outcomes,
                odds,
                floored: unscored(odds, arrangement.cost, t.draws.horizon),
            };
            (arrangement, price)
        })
        .collect();
    merge_readings(priced)
}

/// Arrangements holding the same tiles for the same purposes,
/// gathered into one reading each; see [`BlockReading`].
///
/// Readings whose completions land different yaku are left
/// apart however alike their cells: what a row is worth is the
/// one thing a reader cannot be asked to work out for
/// themselves.
fn merge_readings(priced: Vec<(&Arrangement, Price)>) -> Vec<BlockReading<'_>> {
    let mut out: Vec<BlockReading> = Vec::new();
    for (arrangement, price) in priced {
        let shape = arrangement.reading_key();
        let credits: Vec<&[Yaku]> = price.outcomes.iter().map(|o| o.yaku.as_slice()).collect();
        let same = out.iter_mut().find(|have| {
            have.merged[0].reading_key() == shape
                && have
                    .price
                    .outcomes
                    .iter()
                    .map(|o| o.yaku.as_slice())
                    .eq(credits.iter().copied())
        });
        match same {
            Some(have) => {
                have.merged.push(arrangement);
                // The shares partition the goal's odds, so the
                // merged row's are their sum, and its outcomes
                // are the old ones weighted by the odds each
                // brought.
                let total = have.price.odds + price.odds;
                if total > 0. {
                    for (mine, theirs) in have.price.outcomes.iter_mut().zip(&price.outcomes) {
                        mine.share =
                            (mine.share * have.price.odds + theirs.share * price.odds) / total;
                        mine.tiles.extend_from_slice(&theirs.tiles);
                        mine.tiles.sort_unstable();
                        mine.tiles.dedup();
                    }
                }
                have.price.odds = total;
                have.price.ev += price.ev;
            }
            None => out.push(BlockReading {
                merged: vec![arrangement],
                price,
            }),
        }
    }
    out
}

/// An arrangement as cells the pricer can read: one per block,
/// each committed to the block it is, plus what it throws away.
fn arrangement_cells(arrangement: &Arrangement) -> Vec<Cell> {
    arrangement
        .blocks
        .iter()
        .map(|block| Cell {
            counts: block.held,
            share: block.share,
            dist: block.need(),
            block: Some(block.want),
        })
        .chain(std::iter::once(Cell {
            counts: arrangement.cut,
            share: (0, 0),
            dist: 0,
            block: None,
        }))
        .collect()
}

/// One reading of a block-constrained goal.
///
/// A yaku that constrains block shape is enumerated one legal
/// block at a time, so a lone 7s under pinfu comes back three
/// times — as 567s, as 678s, as 789s. Those are not three
/// readings: the cell is a 7s growing into a run, and which run
/// is a question the draws answer, not the reader. Readings
/// agreeing on what every cell *holds* and what it is for are
/// therefore one reading, and the cells they disagree about
/// drop the arrow that named a single completion.
///
/// Merging is not only tidier, it is more honest. Each
/// arrangement takes its share of the goal's odds, so the
/// merged share is their sum — the odds of the 7s becoming
/// *any* run, which is what a reader who cannot choose actually
/// faces, and strictly more than any one of them.
struct BlockReading<'a> {
    /// The arrangements this row stands for, the first of which
    /// supplies the cells every one of them agrees on.
    merged: Vec<&'a Arrangement>,
    price: Price,
}

impl BlockReading<'_> {
    /// Tiles any of them still wants, with the copies left.
    fn acceptance(&self, live: &[u8; 34]) -> (Vec<u8>, u8) {
        let mut tiles: Vec<u8> = self
            .merged
            .iter()
            .flat_map(|a| a.acceptance(live).0)
            .collect();
        tiles.sort_unstable();
        tiles.dedup();
        let count = tiles.iter().map(|&t| live[t as usize]).sum();
        (tiles, count)
    }
}

/// A goal that throws tiles away, on one line: its discards,
/// the blocks it holds back, and the rest of the hand as a
/// single group committed to the share the goal wants of it.
fn reduced_row(goal: &ValueGoal, price: &Price, ctx: &PriceCtx, opts: RenderOpts) -> String {
    let style = opts.color;
    let credits = goal.pricing.map_or_else(Context::default, |p| p.ctx);
    let root = goal.root.as_ref().expect("a reduced row has a tree");
    let share = root.goals.first().copied().unwrap_or((0, 0));
    let mut counts = [0_u8; 34];
    for &t in &root.tiles {
        counts[t as usize] += 1;
    }
    let cell = format!(
        "{}→{}",
        format_tiles(&root.tiles),
        format_share(share, shape_distance(&counts, share.0, share.1))
    );
    // A goal holding blocks out of its tree owes their tiles on
    // top of whatever the tree owes, and a tree with nothing
    // left to do would otherwise say the hand accepts nothing.
    let mut acc = root.stats.acceptance.clone();
    let mut count = root.stats.acceptance_count;
    for block in &goal.committed {
        for tile in 0..34_u8 {
            let at = tile as usize;
            if block.want[at] > block.held[at] && !acc.contains(&tile) {
                acc.push(tile);
                // Against the whole wall, not this goal's live
                // count: the goal has already spent that on the
                // block itself.
                count += ctx.wall[at];
            }
        }
    }
    acc.sort_unstable();
    format!(
        "{DETAIL_LINE_INDENT}{} {}{}  {}  {}  {}  {}",
        style.neutral("Plan:"),
        reading_lead(goal, opts),
        cell,
        format_acceptance("uke", &acc, count, style),
        style.neutral(format!(
            "{}  p={:.1}%",
            format_shanten(goal.distance.into()),
            price.odds * 100.
        )),
        style.emphasis(price.format_ev()),
        style.neutral(format!(
            "{}{}",
            describe_outcomes(price, credits),
            asked_for(goal)
        )),
    )
}

/// One reading's row: its blocks, what it still wants, and what
/// it pays.
fn blocks_row(goal: &ValueGoal, reading: &BlockReading, opts: RenderOpts) -> String {
    let style = opts.color;
    let ctx = goal.pricing.map_or_else(Context::default, |p| p.ctx);
    let arrangement = reading.merged[0];
    let price = &reading.price;
    let mut cells: Vec<String> = arrangement
        .blocks
        .iter()
        .enumerate()
        .map(|(at, block)| {
            // A cell the merged readings disagree about is a
            // cell with no single completion to name.
            let pinned = reading
                .merged
                .iter()
                .all(|a| a.blocks[at].want == block.want);
            block_cell(block, pinned)
        })
        .collect();
    let cut = expand_counts(&arrangement.cut);
    if !cut.is_empty() {
        cells.push(style.neutral(format!("~{}", format_tiles(&cut))));
    }
    let (tiles, count) = reading.acceptance(&opts.tree.draws.live);
    format!(
        "{DETAIL_LINE_INDENT}{} {}  {}  {}  {}  {}",
        style.neutral("Plan:"),
        cells.join("  "),
        format_acceptance("uke", &tiles, count, style),
        style.neutral(format!(
            "{}  p={:.1}%",
            format_shanten(arrangement.cost.into()),
            price.odds * 100.
        )),
        style.emphasis(price.format_ev()),
        style.neutral(format!(
            "{}{}",
            describe_outcomes(price, ctx),
            asked_for(goal)
        )),
    )
}

/// The mark a `--yaku` row wears. The list is otherwise the
/// tool's own judgement of what is worth showing, and a row it
/// was told to print is not that.
fn asked_for(goal: &ValueGoal) -> &'static str {
    if goal.forced { "  (asked for)" } else { "" }
}

/// One block of an arrangement, as a plan cell.
///
/// A block the hand has not started shows the tiles it wants
/// rather than the ones it holds, since it holds none: `(EEE)`
/// is a triplet of east from nothing, three draws out.
fn block_cell(block: &PlannedBlock, pinned: bool) -> String {
    let held = block.held_tiles();
    if block.need() == 0 {
        return block_of(&held).map_or_else(
            || format_tiles(&held),
            |b| format_block_token(&b, Some(block.share)),
        );
    }
    // An unfinished block of an arrangement may be committed to
    // one completion, and which one is the whole difference
    // between such a row and the ordinary reading of the same
    // tiles: `(23m)` takes a 1m or a 4m, `(23m→123m)` only the
    // 1m. A cell whose row stands for every completion the yaku
    // allows drops the arrow, having no one completion to name.
    // A block the hand has not started shows the tiles it wants
    // and nothing else, since it holds none.
    let want = format_tiles(&block.want_tiles());
    let body = if held.is_empty() {
        want
    } else if pinned {
        format!("{}→{want}", format_tiles(&held))
    } else {
        format_tiles(&held)
    };
    if block.share == (0, 1) {
        format!("{{{body}}}")
    } else {
        format!("({body})")
    }
}

/// The block a cell's tiles already form.
fn block_of(tiles: &[u8]) -> Option<Block> {
    match tiles {
        [a, b, c] if a == b && b == c => Some(Block::Kotsu(*a)),
        [a, _, _] => Some(Block::Shuntsu(*a)),
        [a, b] if a == b => Some(Block::Pair(*a)),
        [a, b] if *b == a + 2 => Some(Block::Kanchan(*a, *b)),
        [a, b] if a % 9 == 0 || b % 9 == 8 => Some(Block::Penchan(*a, *b)),
        [a, b] => Some(Block::Ryanmen(*a, *b)),
        [a] => Some(Block::Isolated(*a)),
        _ => None,
    }
}

fn expand_counts(counts: &[u8; 34]) -> Vec<u8> {
    (0..34_u8)
        .flat_map(|t| std::iter::repeat_n(t, counts[t as usize] as usize))
        .collect()
}

/// What one reading keeps and what it is waiting for.
///
/// The row's cells, not the plan's raw ones: a committed group
/// that resolves to a single plan is spliced into the row, and
/// what that plan cuts is cut. Counting the group whole kept
/// tiles the row visibly discards, and two rows holding the
/// same thirteen tiles then looked like different hands.
fn plan_shape(nodes: &[Node], plan: &Plan, goal: &ValueGoal, t: TreeOpts) -> ([u8; 34], Vec<u8>) {
    let mut kept = [0_u8; 34];
    for cell in flatten_plan_cells(nodes, plan, t) {
        if cell.share != (0, 0) {
            for (k, c) in kept.iter_mut().zip(node_counts(cell.node).iter()) {
                *k += c;
            }
        }
    }
    let mut acc = plan.acceptance.clone();
    for block in &goal.committed {
        for (k, h) in kept.iter_mut().zip(block.held.iter()) {
            *k += h;
        }
        for tile in 0..34_u8 {
            let at = tile as usize;
            if block.want[at] > block.held[at] && !acc.contains(&tile) {
                acc.push(tile);
            }
        }
    }
    acc.sort_unstable();
    (kept, acc)
}

/// What a row keeps and what it is waiting for.
///
/// A goal that holds blocks out of its tree keeps their tiles
/// and wants what they still want, both of which the plan alone
/// knows nothing about — and a row compared on the tree alone
/// looks like a different line from one that reads the same
/// thirteen tiles without holding anything back.
fn row_shape(row: &Row, t: TreeOpts) -> Option<([u8; 34], Vec<u8>)> {
    match row {
        Row::Plan {
            nodes, plan, goal, ..
        } => Some(plan_shape(nodes, plan, goal, t)),
        // A goal stands or falls on the best reading it has: if
        // that is a reading the hand as it stands already
        // offers, aiming at the goal adds nothing to aim at.
        Row::Reduced { goal, entry, .. } => {
            let scored = entry.exact.first()?;
            Some(plan_shape(
                &entry.views[scored.view].nodes,
                &entry.per_view[scored.view][scored.plan],
                goal,
                entry.tree,
            ))
        }
        Row::Blocks { reading, .. } => {
            let mut kept = [0_u8; 34];
            for block in &reading.merged[0].blocks {
                for (k, h) in kept.iter_mut().zip(block.held.iter()) {
                    *k += h;
                }
            }
            Some((kept, reading.acceptance(&[4; 34]).0))
        }
    }
}

/// Drop readings that hold the same tiles as another and accept
/// only some of what it accepts, and readings that are simply
/// the same line said twice.
///
/// A narrower row is not a line you can play. Narrowing a wait
/// means passing a tile that would have completed the hand, and
/// a hand that passes its own winning tile is furiten — so
/// "keep the same thirteen tiles but only take the 1m" is not
/// an alternative to "take the 1m or the 4m", it is the same
/// hand with a worse ending. What the narrow row was really
/// saying is that the wide one does not always pay the same,
/// and that now lives in the wide row's outcomes.
///
/// The same tiles and the *same* acceptance is not a choice at
/// all, and a yaku whose blocks the ordinary decomposition
/// happens to agree with produces one: an arrangement and a
/// plan saying the same five blocks. Then the arrangement gives
/// way, because the two are not quoting the same price. A plan
/// takes its share of the hand's own odds and an arrangement
/// its share of its goal's, so only the plans sum to the figure
/// in the header — and the plan row unfolds, which the
/// arrangement cannot.
fn drop_undeclinable(rows: &mut Vec<Row>, t: TreeOpts) {
    let shapes: Vec<Option<([u8; 34], Vec<u8>)>> =
        rows.iter().map(|row| row_shape(row, t)).collect();
    let mut keep = vec![true; rows.len()];
    for (i, mine) in shapes.iter().enumerate() {
        let Some((kept, acc)) = mine else { continue };
        // A goal named on the command line is shown whatever it
        // costs, and that includes costing its own playability:
        // being told the line collapses into another is more use
        // than being told nothing.
        if matches!(
            rows[i],
            Row::Plan { goal, .. } | Row::Blocks { goal, .. } | Row::Reduced { goal, .. }
            if goal.forced
        ) {
            continue;
        }
        // A goal's row and a block-constrained yaku's row both
        // restate a hand the plain readings may already offer;
        // a plain reading restates nothing.
        let restating = matches!(rows[i], Row::Blocks { .. } | Row::Reduced { .. });
        for (j, theirs) in shapes.iter().enumerate() {
            if i == j || !keep[j] {
                continue;
            }
            let Some((other_kept, other_acc)) = theirs else {
                continue;
            };
            if kept != other_kept || !acc.iter().all(|t| other_acc.contains(t)) {
                continue;
            }
            let narrower = acc.len() < other_acc.len();
            let restated = acc.len() == other_acc.len()
                && restating
                && matches!(rows[j], Row::Plan { .. } | Row::Reduced { .. });
            if narrower || restated {
                keep[i] = false;
                break;
            }
        }
    }
    let mut iter = keep.iter();
    rows.retain(|_| *iter.next().unwrap_or(&true));
}

/// Every reading of the hand, in one list ordered by expected
/// value.
///
/// A yaku goal is not a separate kind of thing from a plan —
/// it is a plan that throws more tiles away. Rendering them in
/// one list says so: a restricted reading carries its discards
/// as cut cells, so every row accounts for the whole hand, and
/// the yaku a row lands is in its credits rather than in a
/// heading above it. What a goal decides is only how far down
/// the list it can afford to be shown: the readings that beat
/// the hand as it stands get their cells and subtrees, and the
/// rest are quoted on one line so nothing considered vanishes.
/// Every goal with a tree, scored and priced. A goal whose
/// constraint is on block shape has none and is absent here;
/// its readings come from [`priced_arrangements`] instead.
fn scored_goals<'a>(goals: &'a [ValueGoal], t: TreeOpts) -> Vec<GoalPlans<'a>> {
    goals
        .iter()
        .filter_map(|goal| {
            let (root, pricing) = (goal.root.as_ref()?, goal.pricing?);
            let tree = t.with_live(goal.live);
            let price = PriceCtx::root(pricing, &goal.committed, &t.draws.live);
            let views = visible_views(root, t.all_views, None, t.slack > 0);
            let (per_view, exact) = scored_plans(&views, &root.goals, tree, Some(&price));
            Some(GoalPlans {
                goal,
                tree,
                price,
                views,
                per_view,
                exact,
            })
        })
        .collect()
}

/// The hand as it stands is the bar: a goal that throws tiles
/// away has to compete with what not throwing them already
/// offers.
///
/// The *weakest* plain reading at the best shanten is the line
/// to beat, not the best one. A goal two or three draws further
/// out can never match the best reading's ev — odds fall away
/// far faster than points climb — so a bar set there admits
/// nothing but goals the hand is already on, and the
/// expensive-but-distant line the reader most wants told about
/// is exactly what it hides. Readings past the best shanten are
/// excluded so a single stray one cannot drop the bar to the
/// floor.
fn reading_bar(plain: Option<&GoalPlans>) -> f64 {
    plain.map_or(0., |g| {
        let floor = g
            .exact
            .iter()
            .filter(|e| plan_distance(&g.per_view[e.view][e.plan]) == g.goal.distance)
            .filter_map(|e| e.price.as_ref())
            .map(|p| p.ev)
            .fold(f64::INFINITY, f64::min);
        if floor.is_finite() { floor } else { 0. }
    })
}

/// One goal's readings, as rows.
fn expand<'a>(entry: &'a GoalPlans<'a>, rows: &mut Vec<Row<'a>>) {
    for e in &entry.exact {
        if let Some(price) = e.price.as_ref() {
            rows.push(Row::Plan {
                goal: entry.goal,
                nodes: &entry.views[e.view].nodes,
                plan: &entry.per_view[e.view][e.plan],
                price,
            });
        }
    }
}

/// Whether any reading of this goal is a line you could
/// actually declare, given what the hand as it stands already
/// offers.
///
/// A reading holding the same tiles as another while accepting
/// fewer of them is not a choice — passing your own winning
/// tile is furiten — and a goal all of whose readings are that
/// is not a goal, however much it pays. The plan list learns
/// this by comparing its rows; the shape tree has no rows to
/// compare, so it asks the same question here rather than
/// offering a goal the other view refuses.
fn declinable(entry: &GoalPlans, plain: Option<&GoalPlans>, t: TreeOpts) -> bool {
    let Some(plain) = plain else { return true };
    let mut rows: Vec<Row> = Vec::new();
    expand(plain, &mut rows);
    let base = rows.len();
    expand(entry, &mut rows);
    if rows.len() == base {
        return false;
    }
    drop_undeclinable(&mut rows, t);
    rows.iter()
        .any(|row| matches!(row, Row::Plan { goal, .. } if std::ptr::eq(*goal, entry.goal)))
}

/// Several readings as one: their odds together, and their
/// outcomes weighted by the odds each brought.
///
/// The shares of readings of the same goal partition that
/// goal's odds, so summing them is exact rather than an
/// approximation — what it loses is only which reading got
/// there, which is the question the row below it answers.
fn combined_price<'a>(prices: impl Iterator<Item = &'a Price>) -> Price {
    let mut odds = 0.;
    let mut ev = 0.;
    let mut floored = false;
    let mut outcomes: Vec<Outcome> = Vec::new();
    for price in prices {
        odds += price.odds;
        ev += price.ev;
        floored |= price.floored;
        for outcome in &price.outcomes {
            let weight = outcome.share * price.odds;
            match outcomes.iter_mut().find(|o| o.yaku == outcome.yaku) {
                Some(have) => {
                    have.share += weight;
                    have.tiles.extend_from_slice(&outcome.tiles);
                }
                None => outcomes.push(Outcome {
                    share: weight,
                    ..outcome.clone()
                }),
            }
        }
    }
    let total: f64 = outcomes.iter().map(|o| o.share).sum();
    for outcome in &mut outcomes {
        outcome.share = if total > 0. {
            outcome.share / total
        } else {
            0.
        };
        outcome.tiles.sort_unstable();
        outcome.tiles.dedup();
    }
    outcomes.sort_by(|a, b| b.points.cmp(&a.points));
    if outcomes.is_empty() {
        outcomes.push(Outcome {
            yaku: Vec::new(),
            han: 0,
            points: 0,
            dora: 0,
            share: 1.,
            tiles: Vec::new(),
        });
    }
    Price {
        outcomes,
        odds,
        ev,
        floored: floored && odds == 0.,
    }
}

/// What aiming at a goal is worth: its readings together.
///
/// This is what a goal is admitted on, rather than its best
/// reading alone. A goal's odds are divided between the ways it
/// can resolve, so a goal with fifteen readings is judged on a
/// fifteenth of itself if only its widest counts, while a goal
/// with one is judged whole — and the flush that splits every
/// which way is exactly the distant, expensive line the list is
/// meant to volunteer.
fn goal_ev(entry: &GoalPlans) -> f64 {
    entry
        .exact
        .iter()
        .filter_map(|e| e.price.as_ref())
        .map(|p| p.ev)
        .sum()
}

/// The yaku the hand as it stands is *certain* to land on some
/// reading.
///
/// Such a yaku is not a goal to steer toward — it is an
/// outcome, already written in that reading's credits, and a
/// line of its own would quote the same hand twice at two
/// different prices. One the hand lands only sometimes is a
/// different matter: the reading above takes whatever arrives,
/// and the goal below is the line that holds out for it. Both
/// are real, and the pair of them is the choice.
fn certain_yaku(plain: Option<&GoalPlans>) -> Vec<Yaku> {
    plain.map_or_else(Vec::new, |entry| {
        entry
            .exact
            .iter()
            .filter_map(|e| e.price.as_ref())
            .flat_map(|price| {
                price
                    .outcomes
                    .iter()
                    .filter(|o| o.share > 0.99)
                    .flat_map(|o| o.yaku.iter().copied())
            })
            .collect()
    })
}

/// Whether a goal the list would otherwise offer is already
/// answered by one of these.
///
/// Junchan and chanta are the same line on a hand that reaches
/// both at the same price, and the one that pays more is the
/// one to show. A superseding yaku that costs *more* supersedes
/// nothing in practice — chinitsu five draws out is no reason
/// to stop offering honitsu at three.
fn suppressed(goals: &[ValueGoal], landed: &[Yaku], yaku: Yaku, distance: u8) -> bool {
    let shown = landed.contains(&yaku) || landed.iter().any(|l| l.supersedes(yaku));
    let implied = goals.iter().any(|g| {
        g.yaku
            .is_some_and(|other| other.supersedes(yaku) && g.distance <= distance)
    });
    shown || implied
}

/// What the readings of the hand as it stands that the list
/// actually shows are worth together: the figure in the header.
/// Summed over the rows that survive [`drop_undeclinable`], so
/// a reading the list drops as unplayable does not count toward
/// a total the listed ones are said to add up to.
fn hand_ev(rows: &[Row]) -> f64 {
    rows.iter()
        .filter(|row| matches!(row, Row::Plan { goal, .. } if goal.yaku.is_none()))
        .map(Row::ev)
        .sum()
}

/// A yaku goal as the shape tree shows it.
///
/// A yaku that restricts which tiles may be held reduces the
/// hand to a smaller one, and where that smaller hand is
/// already a group of the plain tree the goal is simply another
/// share those tiles can be read for — cutting the rest is what
/// unlocks it, and the group it belongs under is the one it
/// shares its tiles with. Where the reduction cuts across a
/// group instead (tanyao strikes terminals from inside one),
/// there is no group to belong under and the goal carries its
/// own tree.
struct ShapeGoal<'a> {
    goal: &'a ValueGoal,
    /// The tiles this goal's own tree reads, which is how it
    /// finds the group it belongs under.
    tiles: Vec<u8>,
    /// Its readings, where its constraint is on block shape and
    /// there is no tree to show instead.
    readings: Vec<BlockReading<'a>>,
    header: String,
    /// What aiming at it is worth: its readings together, which
    /// is the figure to compare one goal with another on.
    ev: f64,
}

impl ShapeGoal<'_> {
    /// This goal as an entry in a group's goal list: the share
    /// it wants of these tiles, the yaku that buys it, and what
    /// aiming at it is worth.
    fn goal_token(&self, opts: RenderOpts) -> String {
        let name = self
            .goal
            .yaku
            .map_or_else(|| "plain".to_owned(), Yaku::name);
        let share = self
            .goal
            .root
            .as_ref()
            .and_then(|root| root.goals.first().copied())
            .unwrap_or((0, 0));
        let ev = if self.goal.floored(opts.tree.draws.horizon) {
            format!("ev={:.0}*", self.ev)
        } else {
            format!("ev={:.0}", self.ev)
        };
        opts.color.emphasis(format!(
            "{}+{name}:{} {ev}",
            format_share(share, 0).trim_end_matches(":0"),
            self.goal.distance,
        ))
    }
}

/// One yaku goal under the shape tree: what it costs and pays,
/// then its shapes.
///
/// `standalone` says whether its tiles are its own — a goal
/// hanging under the group it shares tiles with has had that
/// group's header printed already, and repeating it would say
/// the same tiles twice.
fn render_shape_goal(
    out: &mut String,
    sub: &ShapeGoal,
    indent_level: usize,
    opts: RenderOpts,
    standalone: bool,
) {
    let indent = DETAIL_LINE_INDENT.repeat(indent_level);
    let _ = writeln!(out, "{indent}{}", sub.header);
    if let Some(root) = sub.goal.root.as_ref() {
        if standalone {
            render_group(out, root, indent_level + 1, opts, None, None, &[]);
        } else {
            let views = visible_views(root, opts.tree.all_views, None, opts.tree.slack > 0);
            render_views(out, &views, indent_level, opts, &[]);
        }
        return;
    }
    // A block-constrained yaku has no shapes to break down: its
    // legal blocks are a fixed list, so its readings are already
    // enumerated and there is nothing under them.
    let body = DETAIL_LINE_INDENT.repeat(indent_level + 1);
    for reading in &sub.readings {
        let row = blocks_row(sub.goal, reading, opts);
        let _ = writeln!(out, "{body}{}", row.trim_start());
    }
}

/// The one-line head of a goal under the shape tree: its name,
/// what it throws away, how far off it is, and what aiming at
/// it is worth.
///
/// `price` is its readings together, so the heading names every
/// way the goal can finish with the share landing there, as a
/// goal's row does in the plan list. Its odds are the goal's
/// own, one whole-hand number, which its readings divide.
fn shape_goal_header(goal: &ValueGoal, ev: f64, price: Option<&Price>, opts: RenderOpts) -> String {
    let style = opts.color;
    let name = goal.yaku.map_or_else(|| "plain".to_owned(), Yaku::name);
    let mut lead = reading_lead(goal, opts);
    // The share it asks these tiles for. A goal hanging under a
    // group is exactly another way to read that group, and the
    // share is what says which way.
    if let Some(root) = goal.root.as_ref() {
        let mut counts = [0_u8; 34];
        for &t in &root.tiles {
            counts[t as usize] += 1;
        }
        let shares = root
            .goals
            .iter()
            .map(|&(m, p)| format_share((m, p), shape_distance(&counts, m, p)))
            .collect::<Vec<_>>()
            .join("|");
        if !shares.is_empty() {
            let _ = write!(lead, "{}  ", style.neutral(format!("goals {shares}")));
        }
    }
    let odds = goal
        .odds
        .map_or_else(|| "p=-".to_owned(), |o| format!("p={:.1}%", o * 100.));
    let ev = if goal.floored(opts.tree.draws.horizon) {
        format!("ev={ev:.0}*")
    } else {
        format!("ev={ev:.0}")
    };
    format!(
        "{} {}{}  {}  {}  {}",
        style.emphasis(format!("{name}:")),
        lead,
        style.neutral(format_shanten(goal.distance.into())),
        style.neutral(odds),
        style.emphasis(ev),
        style.neutral(price.map_or_else(
            || "no reading to price".to_owned(),
            |price| {
                describe_outcomes(price, goal.pricing.map_or_else(Context::default, |p| p.ctx))
            },
        )),
    )
}

/// The reading list as shapes: one tree, with every goal the
/// list would offer hung under the tiles that reach it.
///
/// The plan rendering answers "which reading, and what is it
/// worth"; this one answers "what can these tiles become" and
/// prices the answers. A goal is admitted by the same rule
/// either way, so the two views never disagree about what is
/// worth considering — only about how to show it.
fn render_shape_readings(out: &mut String, goals: &[ValueGoal], args: &Args, opts: RenderOpts) {
    let scored = scored_goals(goals, opts.tree);
    let plain = scored.iter().find(|g| g.goal.yaku.is_none());
    let bar = reading_bar(plain);
    let landed = certain_yaku(plain);
    let mut valuer = goals
        .iter()
        .find_map(|g| g.pricing)
        .map(|p| Valuer::new(p, &opts.tree.draws.live));

    let mut subs: Vec<ShapeGoal> = Vec::new();
    for entry in &scored {
        let goal = entry.goal;
        let Some(yaku) = goal.yaku else { continue };
        if suppressed(goals, &landed, yaku, goal.distance) && !goal.forced {
            continue;
        }
        if !goal.forced && (goal_ev(entry) < bar || !declinable(entry, plain, opts.tree)) {
            continue;
        }
        let ev: f64 = entry
            .exact
            .iter()
            .filter_map(|e| e.price.as_ref())
            .map(|p| p.ev)
            .sum();
        let prices: Vec<&Price> = entry
            .exact
            .iter()
            .filter_map(|e| e.price.as_ref())
            .collect();
        let price = (!prices.is_empty()).then(|| combined_price(prices.into_iter()));
        subs.push(ShapeGoal {
            tiles: goal
                .root
                .as_ref()
                .map(|r| r.tiles.clone())
                .unwrap_or_default(),
            header: shape_goal_header(goal, ev, price.as_ref(), opts),
            readings: Vec::new(),
            ev,
            goal,
        });
    }
    for goal in goals.iter().filter(|g| g.root.is_none()) {
        if goal
            .yaku
            .is_some_and(|y| suppressed(goals, &landed, y, goal.distance))
            && !goal.forced
        {
            continue;
        }
        let priced = valuer.as_mut().map_or_else(Vec::new, |valuer| {
            priced_arrangements(goal, opts.tree, valuer)
        });
        let ev: f64 = priced.iter().map(|r| r.price.ev).sum();
        if !goal.forced && ev < bar {
            continue;
        }
        let price = (!priced.is_empty()).then(|| combined_price(priced.iter().map(|r| &r.price)));
        subs.push(ShapeGoal {
            tiles: Vec::new(),
            header: shape_goal_header(goal, ev, price.as_ref(), opts),
            readings: priced,
            ev,
            goal,
        });
    }

    // Best first, and a goal whose odds are a floor rather than
    // a measurement below every goal that was actually scored.
    subs.sort_by(|a, b| {
        let floored = |s: &ShapeGoal| s.goal.floored(opts.tree.draws.horizon);
        floored(a)
            .cmp(&floored(b))
            .then_with(|| b.ev.total_cmp(&a.ev))
    });
    // The figure the plan list's readings of the hand add up
    // to, so the two modes quote one header.
    let hand_ev = hand_ev(&reading_rows(&scored, goals, opts.tree));
    let floored = subs.iter().any(|s| s.goal.floored(opts.tree.draws.horizon));
    let _ = writeln!(
        out,
        "{}{}",
        reading_header(args, opts.color, floored),
        opts.color
            .neutral(format!("  [the hand as it stands: ev={hand_ev:.0}]")),
    );
    let Some(plain) = plain else { return };
    let root = plain.goal.root.as_ref().expect("a scored goal has a tree");
    // A goal whose tiles are nobody's group has no group to
    // hang under, so it follows the tree instead of sitting
    // inside it.
    let (attached, free): (Vec<ShapeGoal>, Vec<ShapeGoal>) = subs
        .into_iter()
        .partition(|sub| !sub.tiles.is_empty() && group_holds(root, &sub.tiles));
    render_group(out, root, 0, opts, None, None, &attached);
    for sub in &free {
        render_shape_goal(out, sub, 0, opts, true);
    }
}

/// Whether some group of this tree reads exactly these tiles.
fn group_holds(tg: &TileGroup, tiles: &[u8]) -> bool {
    if tg.tiles == tiles {
        return true;
    }
    tg.views.iter().any(|v| {
        v.nodes.iter().any(|n| match n {
            Node::Group(sub) => group_holds(sub, tiles),
            Node::Block(_) => false,
        })
    })
}

/// The rows of the reading list, before ordering: the readings
/// of the hand as it stands, then every goal the bar admits, with
/// the unplayable ones dropped.
fn reading_rows<'a>(
    scored: &'a [GoalPlans<'a>],
    goals: &'a [ValueGoal],
    t: TreeOpts,
) -> Vec<Row<'a>> {
    let plain = scored.iter().find(|g| g.goal.yaku.is_none());
    let bar = reading_bar(plain);
    let landed = certain_yaku(plain);

    let mut rows: Vec<Row> = Vec::new();
    if let Some(entry) = plain {
        expand(entry, &mut rows);
    }
    for entry in scored {
        let goal = entry.goal;
        let Some(yaku) = goal.yaku else {
            continue;
        };
        if suppressed(goals, &landed, yaku, goal.distance) && !goal.forced {
            continue;
        }
        // A goal is shown as its readings or not at all: a
        // summary line is not a reading, and one standing among
        // readings invited every comparison it could not
        // honour.
        if goal.forced || goal_ev(entry) >= bar {
            rows.push(Row::Reduced {
                goal,
                entry,
                price: combined_price(entry.exact.iter().filter_map(|e| e.price.as_ref())),
            });
        }
    }
    // A yaku with no tree has arrangements instead, and the
    // same rule decides whether they are shown.
    let mut valuer = goals
        .iter()
        .find_map(|g| g.pricing)
        .map(|p| Valuer::new(p, &t.draws.live));
    for goal in goals.iter().filter(|g| g.root.is_none()) {
        if goal
            .yaku
            .is_some_and(|y| suppressed(goals, &landed, y, goal.distance))
            && !goal.forced
        {
            continue;
        }
        let priced = valuer
            .as_mut()
            .map_or_else(Vec::new, |valuer| priced_arrangements(goal, t, valuer));
        // A goal is admitted on what aiming at it is worth —
        // its readings together — not on whichever one of them
        // happens to be widest. Splitting into more readings is
        // not a reason to be judged more harshly.
        let total: f64 = priced.iter().map(|r| r.price.ev).sum();
        if goal.forced || total >= bar {
            for reading in priced {
                rows.push(Row::Blocks { goal, reading });
            }
        }
    }
    drop_undeclinable(&mut rows, t);
    rows
}

fn render_readings(out: &mut String, goals: &[ValueGoal], args: &Args, opts: RenderOpts) {
    let scored = scored_goals(goals, opts.tree);
    let plain = scored.iter().find(|g| g.goal.yaku.is_none());
    let mut rows = reading_rows(&scored, goals, opts.tree);
    let hand_ev = hand_ev(&rows);
    // A reading past the distance the odds are scored to has an
    // ev of zero that is a floor rather than a measurement, so
    // it cannot be ranked against a reading that was actually
    // measured — it sorts below every one of them instead, and
    // wears a star saying why.
    let floored = rows.iter().any(Row::floored);
    rows.sort_by(|a, b| {
        a.floored()
            .cmp(&b.floored())
            .then_with(|| b.ev().total_cmp(&a.ev()))
    });

    let _ = writeln!(
        out,
        "{}{}",
        reading_header(args, opts.color, floored),
        opts.color
            .neutral(format!("  [the hand as it stands: ev={hand_ev:.0}]")),
    );
    // Two readings unfold their groups: the best one, and the
    // best that throws nothing away. Every row still names its
    // cells, but a dozen of them each unfolding every group
    // buries the comparison the list exists to support — and
    // the hand as it stands has to be one of the two, or the
    // reader loses the line they are already on.
    let mut unfolded_plain = false;
    for (rank, row) in rows.iter().enumerate() {
        match row {
            Row::Plan {
                goal,
                nodes,
                plan,
                price,
            } => {
                let entry = scored.iter().find(|g| std::ptr::eq(g.goal, *goal));
                let opts = entry.map_or(opts, |g| RenderOpts {
                    tree: g.tree,
                    ..opts
                });
                render_plan_row(
                    out,
                    nodes,
                    plan,
                    &[plan.goal],
                    1,
                    opts,
                    RowExtras {
                        ratio: None,
                        price: Some(price),
                        lead: reading_lead(goal, opts),
                        ctx: entry.map(|g| &g.price),
                        note: asked_for(goal),
                        subtrees: {
                            let plain_first = goal.yaku.is_none() && !unfolded_plain;
                            unfolded_plain |= goal.yaku.is_none();
                            rank == 0 || plain_first
                        },
                    },
                );
            }
            Row::Blocks { goal, reading } => {
                let _ = writeln!(out, "{}", blocks_row(goal, reading, opts));
            }
            Row::Reduced { goal, entry, price } => {
                let _ = writeln!(
                    out,
                    "{}",
                    reduced_row(
                        goal,
                        price,
                        &entry.price,
                        RenderOpts {
                            tree: entry.tree,
                            ..opts
                        }
                    )
                );
                // Only the leaders unfold, as with any other
                // row: the cell names its tiles and its share,
                // which is enough to compare goals by.
                if rank == 0 {
                    let root = goal.root.as_ref().expect("a reduced row has a tree");
                    for &share in &root.goals {
                        render_group(
                            out,
                            root,
                            1,
                            RenderOpts {
                                tree: entry.tree,
                                ..opts
                            },
                            Some(share),
                            Some(&entry.price),
                            &[],
                        );
                    }
                }
            }
        }
    }
    // Upside last, and only for the hand as it stands. A slack
    // plan is not a reading competing for the top of the list —
    // it is a draw the readings above it all miss, and what it
    // would turn the hand into. It carries no price for the
    // same reason: it is not a hand you can have yet.
    if let Some(entry) = plain {
        let mut upside: Vec<(usize, &Plan)> = entry
            .per_view
            .iter()
            .enumerate()
            .flat_map(|(vi, plans)| plans.iter().filter(|p| p.slack > 0).map(move |p| (vi, p)))
            .collect();
        upside.sort_by(|a, b| b.1.promotion_count.cmp(&a.1.promotion_count));
        for (vi, plan) in upside {
            render_plan_row(
                out,
                &entry.views[vi].nodes,
                plan,
                &[plan.goal],
                1,
                RenderOpts {
                    tree: entry.tree,
                    ..opts
                },
                RowExtras::none(),
            );
        }
    }
}

/// The cells a restricted reading carries in front of its
/// tree's own: the tiles it discards, and the block it holds
/// back.
fn reading_lead(goal: &ValueGoal, opts: RenderOpts) -> String {
    let mut lead = String::new();
    if !goal.cut.is_empty() {
        let _ = write!(
            lead,
            "{}  ",
            opts.color.neutral(format!("~{}", format_tiles(&goal.cut)))
        );
    }
    // The blocks the goal holds out of its tree, each said the
    // way an arrangement says one: what it holds, what it wants,
    // and what it still owes.
    for block in &goal.committed {
        let _ = write!(
            lead,
            "{}{}  ",
            block_cell(block, true),
            format_dist_suffix(block.need()),
        );
    }
    lead
}

/// `:n` for a cell still n draws from its share, and nothing
/// for one that has arrived.
fn format_dist_suffix(dist: u8) -> String {
    if dist > 0 {
        format!("→1m:{dist}")
    } else {
        String::new()
    }
}

/// The flags among `ids` typed on the command line, as typed.
fn given_flags(matches: &clap::ArgMatches, ids: &[&str]) -> Vec<String> {
    ids.iter()
        .filter(|id| matches.value_source(id) == Some(ValueSource::CommandLine))
        .map(|id| format!("--{}", id.replace('_', "-")))
        .collect()
}

/// The refusal for --fractal's own flags given without it.
fn stray_fractal_flags(matches: &clap::ArgMatches) -> Option<String> {
    if matches.get_flag("fractal") {
        return None;
    }
    let stray = given_flags(matches, &riichi_cli_tools::discard_ev::FRACTAL_ONLY);
    let verb = if stray.len() == 1 { "needs" } else { "need" };
    (!stray.is_empty()).then(|| format!("{} {verb} --fractal", stray.join(", ")))
}

fn main() {
    let matches = Args::command().get_matches();
    let args = Args::from_arg_matches(&matches).unwrap_or_else(|e| e.exit());
    if let Some(stray) = stray_fractal_flags(&matches) {
        fail(&stray);
    }

    if args.fractal.fractal {
        // The plan tree's flags have nothing to act on here, and
        // --turn's draws left would compete with --horizon.
        let ignored = given_flags(
            &matches,
            &[
                "turn",
                "mode",
                "flat",
                "all_views",
                "score",
                "no_score",
                "slack",
                "yaku_slack",
            ],
        );
        if !ignored.is_empty() {
            eprintln!(
                "Note: {} ignored: --fractal ranks discards rather than drawing \
                 the plan tree, and searches --horizon draws rather than --turn's",
                ignored.join(", ")
            );
        }
        match riichi_cli_tools::discard_ev::run(
            &args.hand,
            &args.fractal,
            args.dora.as_ref().map(|d| d.text.as_str()),
            args.seat,
            args.round,
        ) {
            Ok(report) => print!("{report}"),
            Err(error) => fail(&error),
        }
        return;
    }

    let tehai =
        hand(&args.hand).unwrap_or_else(|e| fail(&format!("invalid hand {:?}: {e}", args.hand)));
    let count: u8 = tehai.iter().sum();
    if count == 0 {
        fail("the hand is empty");
    }
    if count > 14 {
        fail(&format!("got {count} tiles; a hand holds at most 14"));
    }
    let (default_mg, default_pg) = default_goal(count);
    let mg = args.mg.unwrap_or(default_mg);
    let pg = args.pg.unwrap_or(default_pg);
    // One tile over the hand is the most it can hold after a draw.
    let needed = 3 * mg + 2 * pg;
    if needed > count + 1 {
        fail(&format!(
            "a goal of {mg} mentsu + {pg} pair needs {needed} tiles, but a {count}-tile \
             hand holds at most {} after a draw",
            count + 1
        ));
    }

    let style = if args.flat {
        ViewStyle::Flat
    } else {
        ViewStyle::Refined
    };
    let slack = args.slack;
    // A hand runs 18 turns; the player has that many draws left
    // minus the ones already taken, and at least one.
    let horizon = 18_u8.saturating_sub(args.turn).clamp(1, 17);
    let root = analyze_hand_slack(&tehai, mg, pg, style, slack);

    let mut live = [0_u8; 34];
    for (l, &c) in live.iter_mut().zip(tehai.iter()) {
        *l = 4_u8.saturating_sub(c);
    }
    let opts = RenderOpts {
        tree: TreeOpts {
            draws: Draws {
                live,
                unseen: unseen_of(&live),
                horizon,
            },
            all_views: args.all_views,
            slack,
            budget: slack,
        },
        color: ColorStyle::detect(),
        mode: args.mode,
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
        "Tiles: {}  Goal: {} mentsu + {} pair  ({}{})",
        count,
        mg,
        pg,
        format_shanten(root.stats.distance.into()),
        irregular_note(&tehai, count, (mg, pg), root.stats.distance)
    );
    // Value only means anything for a hand that could win.
    // A fragment has no yaku to reach and no points to name, so
    // it is ranked on speed alone whatever the value flags say.
    let partial = count < FULL_HAND;
    if !args.value || partial {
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
            let why = if partial {
                format!("{count} tiles is short of a full hand, which is what --value prices")
            } else {
                "pass --value to rank the hand's readings by what they are worth".to_owned()
            };
            eprintln!("Note: {} ignored: {why}", ignored.join(", "));
        }
    }
    if !args.value || partial {
        render_group(&mut out, &root, 0, opts, None, None, &[]);
        print!("{out}");
        return;
    }

    if hand_with_aka(&args.hand).is_ok_and(|t| t[34..].iter().any(|&n| n > 0)) {
        eprintln!("Note: red fives count as plain fives under --value: aka dora are not priced");
    }
    let goals = match value_goals(&tehai, root, mg, pg, &situation(&args, style), opts.tree) {
        Ok(goals) => goals,
        Err(e) => fail(&e.to_string()),
    };
    if opts.mode == Mode::Shape {
        render_shape_readings(&mut out, &goals, &args, opts);
    } else {
        render_readings(&mut out, &goals, &args, opts);
    }
    print!("{out}");
}

/// What `--value` is told about the hand, from the command line.
fn situation(args: &Args, view_style: ViewStyle) -> Situation {
    Situation {
        ctx: Context {
            closed: !args.open,
            seat: args.seat,
            round: args.round,
        },
        dora_indicators: args
            .dora
            .as_ref()
            .map(|d| d.tiles.clone())
            .unwrap_or_default(),
        yaku: args.yaku.clone(),
        yaku_slack: args.yaku_slack,
        view_style,
    }
}

/// Every refusal ends the same way, as clap's own do: `error:`
/// and exit status 2.
fn fail(message: &str) -> ! {
    eprintln!("error: {message}");
    std::process::exit(2);
}

/// The draws a hand has left to complete in: what the wall
/// still holds, and how many draws there are.
#[derive(Debug, Clone, Copy)]
struct Draws {
    /// Remaining copies of each tile type given the whole hand,
    /// for acceptance weights in recomputed committed stats.
    live: [u8; 34],
    /// Tiles not yet seen. Held apart from `live` because a
    /// yaku goal zeroes the live count of tiles it cannot use,
    /// and those tiles are still in the wall.
    unseen: u16,
    /// Draws left in the hand, used to order plans by how
    /// likely they are to complete in the time available.
    horizon: u8,
}

/// What decides which parts of a plan tree exist: the draws,
/// and which views and upside plans are shown.
#[derive(Debug, Clone, Copy)]
struct TreeOpts {
    draws: Draws,
    all_views: bool,
    /// The configured slack budget (whether upside analysis is
    /// on at all).
    slack: u8,
    /// Slack still spendable on the current path; starts at
    /// `slack` and drops to 0 below a slack plan, so upside
    /// never compounds.
    budget: u8,
}

impl Draws {
    /// The same draws for a goal that can use only `live`.
    fn with_live(self, live: [u8; 34]) -> Self {
        Self { live, ..self }
    }
}

impl TreeOpts {
    /// The same options for a goal that can use only `live`.
    fn with_live(self, live: [u8; 34]) -> Self {
        Self {
            draws: self.draws.with_live(live),
            ..self
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct RenderOpts {
    tree: TreeOpts,
    color: ColorStyle,
    mode: Mode,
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
/// What a plan row needs to be priced: the situation, the dora
/// indicators, and the odds the hand completes at all.
///
/// A nested plan reads only part of the hand, so the yaku it
/// lands depends on cells it cannot see; [`PriceCtx`] is what
/// carries those cells down to it.
#[derive(Debug, Clone, Copy)]
struct Pricing {
    ctx: Context,
    /// Dora indicators, as copies of each tile type.
    dora: [u8; 34],
    /// The hand's own odds of reaching its goal within the
    /// horizon, computed as one whole-hand recursion. A plan's odds
    /// are its share of this rather than a number in their own
    /// right; see [`Price`].
    hand_odds: f64,
}

impl Pricing {
    fn indicators(&self) -> Vec<u8> {
        (0..34_u8)
            .flat_map(|t| std::iter::repeat_n(t, self.dora[t as usize] as usize))
            .collect()
    }
}

/// What one reading of the hand is worth.
///
/// `ev` is why the tree carries prices at all, and it is built
/// to be read against the other readings rather than only
/// against its siblings: the hand's own completion odds — one exact
/// whole-hand number — split between the plans by their
/// relative completion, then multiplied by what each plan pays.
/// The plan EVs of the root group therefore sum to the hand's
/// expected value.
///
/// The split is the approximate part. It reads a plan's share
/// of the group's completion as the chance the hand finishes
/// *as that plan*, which is exactly what the per-plan
/// percentage already claims, so the two columns agree; see
/// [`riichi::algo::structure::plan_completion`] for why that
/// product is a ratio and not a probability.
#[derive(Debug, Clone)]
struct Price {
    /// How this reading's completions divide between the yaku
    /// they land, best-paying first. One entry means the yaku
    /// is not in doubt; several mean the reading sometimes
    /// arrives as something cheaper, and `ev` is the average
    /// over them.
    outcomes: Vec<Outcome>,
    /// This reading's own odds of arriving: the hand's odds
    /// times its share of them.
    odds: f64,
    ev: f64,
    /// Whether zero odds are a floor rather than a measurement;
    /// see [`unscored`].
    floored: bool,
}

impl Price {
    /// Its best-paying outcome — what the reading is worth when
    /// it comes in as intended.
    fn best(&self) -> &Outcome {
        &self.outcomes[0]
    }

    /// `ev=N`, starred when the number is a floor rather than a
    /// measurement: past [`MAX_EXACT_DISTANCE`] the completion
    /// recursion returns an honest zero instead of an estimate,
    /// and a bare `ev=0` there reads as a verdict when it is
    /// only a refusal to guess. A zero for a reading that cannot
    /// finish in the draws left is a verdict, and is not
    /// starred.
    fn format_ev(&self) -> String {
        if self.floored {
            format!("ev={:.0}*", self.ev)
        } else {
            format!("ev={:.0}", self.ev)
        }
    }
}

/// Whether zero odds for a reading `distance` tiles away are a
/// floor rather than a measurement. The completion recursion
/// answers zero in two cases: the reading needs more draws than
/// are left, which is exact, and it is further out than
/// [`MAX_EXACT_DISTANCE`], which is a refusal to guess. Only the
/// second is unscored.
fn unscored(odds: f64, distance: u8, horizon: u8) -> bool {
    odds == 0. && distance > MAX_EXACT_DISTANCE && distance <= horizon
}

impl Outcome {
    /// The yaku, riichi and dora that add up to the han,
    /// written out so the number can be checked rather than
    /// taken on trust.
    fn credits(&self, ctx: Context) -> String {
        // An open hand with no yaku cannot win, so its dora are
        // not worth listing as though they added up to
        // something.
        if self.points == 0 {
            return "no yaku: an open hand needs one".to_owned();
        }
        // A wind that is both seat and round is two yakuhai,
        // and says so, so the credits add up to the han.
        let mut parts: Vec<String> = self
            .yaku
            .iter()
            .map(|y| match y.han(ctx) {
                n @ 2.. if matches!(y, Yaku::Yakuhai(_)) => format!("{}×{n}", y.name()),
                _ => y.name(),
            })
            .collect();
        if ctx.closed {
            parts.insert(0, "riichi".to_owned());
        }
        if self.dora > 0 {
            parts.push(format!("{} dora", self.dora));
        }
        parts.join("+")
    }

    /// One outcome as a row reads it.
    fn describe(&self, ctx: Context) -> String {
        if self.points == 0 {
            return self.credits(ctx);
        }
        format!("{} {} han {}", self.credits(ctx), self.han, self.points)
    }
}

/// How many ways of finishing a row names before it starts
/// counting them instead.
const OUTCOMES_SHOWN: usize = 4;

/// What a reading pays, written out: the single outcome where
/// there is only one, and otherwise every outcome with the
/// share of completions that lands it.
///
/// The shares are the point. A yaku that costs a reading no
/// extra draw is reachable, not certain, and a row that only
/// named its best outcome said the opposite.
///
/// One draw from home the share has a cause the reader can act
/// on: `(2m, 57%)` says the 2m is the takame and the 3m is not.
/// The row's acceptance names the same tiles undivided, so the
/// split is what tells you which half of it you are hoping for.
/// Further out no tile is decided yet and the share stands
/// alone.
fn describe_outcomes(price: &Price, ctx: Context) -> String {
    if price.outcomes.len() == 1 {
        return price.best().describe(ctx);
    }
    // A reading whose odds were not measured has no shares to
    // give either: every one would read 0%, so none is shown.
    let measured = price.outcomes.iter().any(|o| o.share > 0.);
    // A row standing for a whole goal can have a dozen ways to
    // finish, most of them a percent apiece. The likeliest few
    // are the answer; the rest are counted rather than named,
    // since a list nobody reads to the end says less than a
    // short one.
    let mut shown: Vec<&Outcome> = price.outcomes.iter().collect();
    let mut rest = 0.;
    if shown.len() > OUTCOMES_SHOWN {
        shown.sort_by(|a, b| b.share.total_cmp(&a.share));
        rest = shown[OUTCOMES_SHOWN..].iter().map(|o| o.share).sum();
        shown.truncate(OUTCOMES_SHOWN);
        shown.sort_by(|a, b| b.points.cmp(&a.points));
    }
    let hidden = price.outcomes.len() - shown.len();
    let mut out = shown
        .iter()
        .map(|o| {
            if !measured {
                return o.describe(ctx);
            }
            let tiles = if o.tiles.is_empty() {
                String::new()
            } else {
                format!("{}, ", format_tiles(&o.tiles))
            };
            format!("{} ({tiles}{:.0}%)", o.describe(ctx), o.share * 100.)
        })
        .collect::<Vec<_>>()
        .join(" · ");
    if hidden > 0 {
        let ways = if hidden == 1 { "way" } else { "ways" };
        let _ = write!(out, " · {hidden} cheaper {ways}");
        if measured {
            let _ = write!(out, " ({:.0}%)", rest * 100.);
        }
    }
    out
}

/// What it takes to price the rows of one subtree: the
/// situation, and the rest of the reading those rows are read
/// against.
///
/// A row at the root reads the whole hand, so the pricer sees
/// every block it will build. A row nested inside a committed
/// group reads one cell of a reading the rows above it have
/// already fixed, and on its own it is not a hand at all —
/// which is why nested rows used to carry acceptance and
/// nothing else. `outside` is that fixed remainder, so the
/// pricer is handed a whole hand either way, and
/// `pricing.hand_odds` is the odds the path down to here has
/// already spent, so a nested EV is on the same scale as a
/// root one and the rows of a subtree sum to the row above
/// them.
struct PriceCtx {
    pricing: Pricing,
    /// Cells of the reading that lie outside this subtree.
    outside: Vec<Cell>,
    /// Copies of each tile left in the wall, unrestricted.
    /// Held apart from `RenderOpts::live`, which a yaku goal
    /// has already spent on the blocks it holds back: those
    /// blocks draw from the whole wall, so weighing what they
    /// still want against what is left over for the tree
    /// undercounts them.
    wall: [u8; 34],
}

impl PriceCtx {
    /// What a whole-hand tree is read against: nothing but the
    /// blocks its goal holds back — the yakuhai triplet, an
    /// ittsu's three runs. They are part of every reading below
    /// them, so they join the cells being priced; without them
    /// the pricer would look at a yakuhai goal's tree and not
    /// find the yakuhai.
    fn root(pricing: Pricing, held: &[PlannedBlock], wall: &[u8; 34]) -> Self {
        let outside = held
            .iter()
            .map(|block| Cell {
                counts: block.held,
                share: block.share,
                dist: block.need(),
                block: Some(block.want),
            })
            .collect();
        Self {
            pricing,
            outside,
            wall: *wall,
        }
    }

    /// What one cell's subtree is read against: every other
    /// cell of the row joins the fixed remainder, and the
    /// row's own odds become the odds its subtree divides.
    fn nested(&self, siblings: &[Cell], odds: f64) -> Self {
        let mut outside = self.outside.clone();
        outside.extend_from_slice(siblings);
        Self {
            pricing: Pricing {
                hand_odds: odds,
                ..self.pricing
            },
            outside,
            wall: self.wall,
        }
    }

    /// Draws owed by the cells outside this subtree, which its
    /// own plans do not count but its reading still owes.
    fn extra_draws(&self) -> u8 {
        self.outside
            .iter()
            .fold(0_u8, |acc, c| acc.saturating_add(c.dist))
    }
}

/// The parts of a plan row that come from outside the plan: what
/// the reading is worth, and any cells that belong to it but
/// live outside the tree that produced it.
struct RowExtras<'a> {
    /// This plan's completion odds over the group's denominator
    /// — the best plan shown, or under 'split' the total over
    /// the plans shown — when scores are being shown.
    ratio: Option<f64>,
    price: Option<&'a Price>,
    lead: String,
    /// Whether this row's committed group cells expand into
    /// subtrees. The reading list turns it off below the
    /// leaders: a dozen readings each unfolding their groups
    /// buries the comparison they exist to support.
    subtrees: bool,
    /// The whole hand this row is one reading of, where it is
    /// being priced; see [`PriceCtx`]. It also supplies the
    /// draws owed outside the tree — the yakuhai triplet, and
    /// everything an ancestor row fixed — which the plan's own
    /// distances do not count.
    ctx: Option<&'a PriceCtx>,
    /// Trailing note, for a row the list would not have
    /// volunteered. Without it a `--yaku` row is
    /// indistinguishable from one the hand earned.
    note: &'static str,
}

impl RowExtras<'_> {
    /// A row with nothing to add: a nested plan, or one in a
    /// tree that is not being priced.
    fn none() -> Self {
        Self {
            note: "",
            ratio: None,
            price: None,
            lead: String::new(),
            ctx: None,
            subtrees: true,
        }
    }
}

/// Shapes for the questions an outcome split asks one cell:
/// the yaku that forbid, and the blocks that cell has been
/// asked to build. Kept because the same questions recur across
/// every cell of every reading and because each shape's own
/// cost tables stay warm inside it.
type ShapeCache = HashMap<(Vec<Yaku>, Vec<[u8; 34]>), Option<ConstrainedShape>>;

/// The working state that pricing a hand's readings shares
/// between them: what credits a reading, the shapes its outcome
/// split asks about, and the dora it is counted against. The
/// caches inside are what keep the split affordable — the same
/// yaku sets recur across every row.
struct Valuer {
    pricer: Pricer,
    shapes: ShapeCache,
    indicators: Vec<u8>,
}

impl Valuer {
    fn new(pricing: Pricing, live: &[u8; 34]) -> Self {
        Self {
            pricer: Pricer::new(pricing.ctx, live),
            shapes: ShapeCache::new(),
            indicators: pricing.indicators(),
        }
    }
}

/// One way a reading can finish: the yaku it lands, what that
/// pays, and how much of the reading's completion ends there.
#[derive(Debug, Clone)]
struct Outcome {
    yaku: Vec<Yaku>,
    han: u8,
    points: i32,
    dora: u8,
    /// Share of the reading's completions that land exactly
    /// this — no more and no less.
    share: f64,
    /// The winning tiles that land exactly this. A reading one
    /// draw from home knows which tile buys which yaku — that
    /// is the whole difference between a takame and a yasume —
    /// and further out it does not, so this is empty there.
    tiles: Vec<u8>,
}

/// Odds that `cells` complete *and* land every yaku in `set`.
///
/// The set conditions the same recursion the unconstrained odds
/// use: the tiles it forbids are struck out of the wall, and
/// the blocks it forbids out of the goal. So the ratio of this
/// to the unconstrained odds is the fraction of a reading's
/// completions that keep the yaku — which is the number a row
/// needs and did not have.
///
/// A yaku that *demands* blocks conditions one cell rather than
/// all of them, and which cell is not something the cells can
/// be asked one at a time — so the pricer is asked where it
/// puts the demand first. Without that the constraint is simply
/// dropped, the conditional odds come back equal to the
/// unconstrained ones, and a reading claims an ittsu that only
/// one of its own branches lands.
fn odds_landing(
    cells: &[Cell],
    set: &[Yaku],
    ctx: Context,
    t: TreeOpts,
    valuer: &mut Valuer,
) -> f64 {
    let live = Yaku::live_for(set, &t.draws.live);
    // A set that demands nothing constrains every cell equally
    // and needs no placement — which is worth saying, because
    // asking for one would also re-derive the reading's own
    // distance, and a plan whose cells were costed elsewhere
    // need not agree with it.
    let (rest, placed) = if set.iter().all(|y| y.anchor().is_none()) {
        (set.to_vec(), vec![Vec::new(); cells.len()])
    } else {
        let dist: u32 = cells.iter().map(|c| u32::from(c.dist)).sum();
        match valuer.pricer.placement(set, cells, dist) {
            Some(found) => found,
            None => return 0.,
        }
    };
    cells
        .iter()
        .zip(&placed)
        .map(|(cell, demands)| {
            if cell.share == (0, 0) {
                return 1.;
            }
            if let Some(want) = cell.block {
                if !set.iter().all(|y| y.permits_block(ctx, &want, cell.share)) {
                    return 0.;
                }
                return PlannedBlock {
                    want,
                    held: cell.counts,
                    share: cell.share,
                }
                .odds(&t.draws.live, t.draws.unseen, t.draws.horizon);
            }
            let mut counts = cell.counts;
            for (tile, held) in counts.iter_mut().enumerate() {
                if !rest.iter().all(|y| y.allows(tile as u8)) {
                    *held = 0;
                }
            }
            let key = (rest.clone(), demands.clone());
            let mut shape = valuer
                .shapes
                .remove(&key)
                .unwrap_or_else(|| ConstrainedShape::intersect(&rest, demands, ctx, &live));
            let res = match shape.as_mut() {
                Some(shape) => shape_completion(
                    shape,
                    &counts,
                    cell.share,
                    &live,
                    t.draws.unseen,
                    t.draws.horizon,
                ),
                None => shape_completion(
                    &mut PlainShape,
                    &counts,
                    cell.share,
                    &live,
                    t.draws.unseen,
                    t.draws.horizon,
                ),
            };
            valuer.shapes.insert(key, shape);
            res
        })
        .product()
}

/// How a reading's completions divide between the yaku they
/// land.
///
/// A yaku that costs the reading no extra draw is *reachable*,
/// which is not the same as certain: `123m 23m 789p 111s 99s`
/// is one draw from junchan and one draw from a thousand-point
/// hand, and which it becomes is decided by whether the 1m or
/// the 4m arrives. Pricing such a row at its best outcome
/// overstated it by a factor of two.
///
/// The yaku are chained rather than enumerated as a lattice:
/// they are added one at a time, the least fragile first, so
/// each step is a strictly harder hand than the last and the
/// gaps between their odds are the shares that land there.
fn outcomes_of(
    cells: &[Cell],
    credited: &[Yaku],
    pricing: Pricing,
    t: TreeOpts,
    kept: &[u8; 34],
    odds: f64,
    valuer: &mut Valuer,
) -> Vec<Outcome> {
    let ctx = pricing.ctx;
    let dora = count_dora(kept, &valuer.indicators);
    let pay = |set: &[Yaku], share: f64| {
        let han: u8 = set.iter().map(|y| y.han(ctx)).sum::<u8>() + u8::from(ctx.closed) + dora;
        let scores = ctx.closed || !set.is_empty();
        // One canonical order, so the same yaku reached in a
        // different order are recognised as one outcome by
        // [`merge_outcomes`] and [`combined_price`], and always
        // read the same way.
        let mut yaku = set.to_vec();
        yaku.sort_unstable();
        Outcome {
            yaku,
            han,
            points: if scores { points(han) } else { 0 },
            dora,
            share,
            tiles: Vec::new(),
        }
    };
    // A reading that will not arrive has nothing to average,
    // and the split is the expensive part of pricing one.
    if credited.is_empty() || odds <= 0. {
        return vec![pay(credited, 1.)];
    }
    // One draw from home the question has an exact answer:
    // every tile that finishes the hand finishes it as
    // something, so the outcomes are the winning tiles sorted
    // by what they pay and weighted by their copies.
    if let Some(split) = winning_tiles(cells, t, &mut valuer.pricer) {
        let total: f64 = split.iter().map(|(_, _, w)| *w).sum();
        if total > 0. {
            let mut res: Vec<Outcome> = split
                .into_iter()
                .map(|(tile, set, weight)| Outcome {
                    tiles: vec![tile],
                    ..pay(&set, weight / total)
                })
                .collect();
            res.sort_by(|a, b| b.points.cmp(&a.points));
            return merge_outcomes(res);
        }
    }
    let whole = odds_landing(cells, &[], ctx, t, valuer);
    if whole <= 0. {
        return vec![pay(credited, 1.)];
    }

    // Least fragile first: the yaku the reading is likeliest to
    // keep is the one it gives up last.
    let mut order: Vec<(Yaku, f64)> = credited
        .iter()
        .map(|&y| (y, odds_landing(cells, &[y], ctx, t, valuer)))
        .collect();
    order.sort_by(|a, b| b.1.total_cmp(&a.1));

    let mut chain: Vec<(Vec<Yaku>, f64)> = Vec::new();
    let mut set: Vec<Yaku> = Vec::new();
    for (yaku, _) in order {
        set.push(yaku);
        let with = odds_landing(cells, &set, ctx, t, valuer);
        chain.push((set.clone(), (with / whole).clamp(0., 1.)));
    }

    let mut res = Vec::new();
    for (i, (set, ratio)) in chain.iter().enumerate() {
        let next = chain.get(i + 1).map_or(0., |(_, r)| *r);
        let share = ratio - next;
        if share > 0.005 {
            res.push(pay(set, share));
        }
    }
    let none = 1. - chain.first().map_or(0., |(_, r)| *r);
    if none > 0.005 {
        res.push(pay(&[], none));
    }
    if res.is_empty() {
        res.push(pay(credited, 1.));
    }
    res.sort_by(|a, b| b.points.cmp(&a.points));
    res
}

/// Outcomes that pay the same are one outcome, however
/// differently they got there.
fn merge_outcomes(outcomes: Vec<Outcome>) -> Vec<Outcome> {
    let mut res: Vec<Outcome> = Vec::new();
    for outcome in outcomes {
        match res.iter_mut().find(|o| o.yaku == outcome.yaku) {
            Some(have) => {
                have.share += outcome.share;
                have.tiles.extend_from_slice(&outcome.tiles);
                have.tiles.sort_unstable();
                have.tiles.dedup();
            }
            None => res.push(outcome),
        }
    }
    res
}

/// Each winning tile, the yaku it lands and its live copies,
/// for a reading one draw from home. `None` when the reading is
/// further out than that, where which tile wins is not yet
/// decided.
fn winning_tiles(
    cells: &[Cell],
    t: TreeOpts,
    pricer: &mut Pricer,
) -> Option<Vec<(u8, Vec<Yaku>, f64)>> {
    let owed: u8 = cells.iter().map(|c| c.dist).sum();
    if owed != 1 {
        return None;
    }
    let at = cells.iter().position(|c| c.dist == 1)?;
    let mut res = Vec::new();
    for tile in 0..34_u8 {
        let copies = t.draws.live[tile as usize];
        if copies == 0 {
            continue;
        }
        let mut cell = cells[at];
        cell.counts[tile as usize] += 1;
        let wins = match cell.block {
            Some(want) => want[tile as usize] > cells[at].counts[tile as usize],
            None => shape_distance(&cell.counts, cell.share.0, cell.share.1) == 0,
        };
        if !wins {
            continue;
        }
        cell.dist = 0;
        let mut done: Vec<Cell> = cells.to_vec();
        done[at] = cell;
        res.push((tile, pricer.yaku_of(&done), f64::from(copies)));
    }
    (!res.is_empty()).then_some(res)
}

/// One exact plan of a group, scored and — where the group is
/// the whole hand — priced.
struct ScoredPlan {
    view: usize,
    plan: usize,
    odds: f64,
    price: Option<Price>,
}

/// Draws a plan still owes across all of its cells. It counts
/// nothing outside the tree — a goal holding blocks back owes
/// those on top; see [`PriceCtx::extra_draws`].
fn plan_distance(plan: &Plan) -> u8 {
    plan.dists.iter().sum()
}

/// The tiles of one plan cell, as counts.
fn node_counts(node: &Node) -> [u8; 34] {
    let mut counts = [0_u8; 34];
    let tiles = match node {
        Node::Group(tg) => tg.tiles.clone(),
        Node::Block(b) => b.tiles(),
    };
    for t in tiles {
        counts[t as usize] += 1;
    }
    counts
}

/// Every plan of `views` against `goals`, with the exact ones
/// scored, priced if `opts` carries [`Pricing`], and ordered
/// best first across all the views — by expected value when
/// they are priced, and by completion odds when they are not.
///
/// Pricing changes the order deliberately. Unpriced, a group's
/// plans rank on speed alone, which is the right answer only
/// while every reading is worth the same; the moment one plan
/// lands a yaku another misses, the fastest plan and the best
/// plan stop being the same plan.
fn scored_plans(
    views: &[&View],
    goals: &[(u8, u8)],
    t: TreeOpts,
    price: Option<&PriceCtx>,
) -> (Vec<Vec<Plan>>, Vec<ScoredPlan>) {
    let mut scorer = PlanScorer::new(&t.draws.live, t.draws.unseen, t.draws.horizon);
    let node_lists: Vec<&[Node]> = views.iter().map(|v| v.nodes.as_slice()).collect();
    let per_view: Vec<Vec<Plan>> = enumerate_plans_multi(
        &node_lists,
        goals,
        &t.draws.live,
        t.draws.unseen,
        t.budget,
        t.draws.horizon,
    )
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

    let total: f64 = exact.iter().map(|e| e.odds).sum();
    let mut valuer = Valuer::new(pricing, &t.draws.live);
    for entry in &mut exact {
        let plan = &per_view[entry.view][entry.plan];
        let mut cells: Vec<Cell> = views[entry.view]
            .nodes
            .iter()
            .zip(plan.shares.iter().zip(&plan.dists))
            .map(|(node, (&share, &dist))| Cell {
                counts: node_counts(node),
                share,
                dist,
                block: None,
            })
            .collect();
        // The cells the rows above this one have already
        // fixed. Without them a nested plan is not a hand and
        // the pricer has nothing to say about it.
        cells.extend_from_slice(&price.outside);
        let yaku = valuer.pricer.yaku_of(&cells);
        // Dora in a cell the plan cuts are dora you discard.
        let mut kept = [0_u8; 34];
        for cell in cells.iter().filter(|c| c.share != (0, 0)) {
            for (k, c) in kept.iter_mut().zip(cell.counts.iter()) {
                *k += c;
            }
        }
        let share = if total > 0. { entry.odds / total } else { 0. };
        let odds = pricing.hand_odds * share;
        let outcomes = outcomes_of(&cells, &yaku, pricing, t, &kept, odds, &mut valuer);
        let distance = plan_distance(plan).saturating_add(price.extra_draws());
        entry.price = Some(Price {
            ev: odds
                * outcomes
                    .iter()
                    .map(|o| o.share * f64::from(o.points))
                    .sum::<f64>(),
            outcomes,
            odds,
            floored: unscored(odds, distance, t.draws.horizon),
        });
    }
    exact.sort_by(|a, b| {
        let ev = |e: &ScoredPlan| e.price.as_ref().map_or(0., |p| p.ev);
        ev(b).total_cmp(&ev(a))
    });
    (per_view, exact)
}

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
    price: Option<&PriceCtx>,
    attach: &[ShapeGoal],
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
    let display_upgrades = opts.tree.slack > 0 && committed.is_some();
    let views = visible_views(tg, opts.tree.all_views, committed, display_upgrades);

    // A group whose sole visible reading is a single block is
    // that block: its token replaces the Group header and the
    // one-line body restating the same tiles. A committed
    // share lives in the token's brackets, leaving only stats
    // to append.
    if let [view] = views[..]
        && let [Node::Block(b)] = view.nodes.as_slice()
    {
        // Plan mode reads an uncommitted group with a single
        // goal — the root — as committed to it, so a lone tile
        // there wears its target's brackets like any plan cell.
        let role = match (committed, &tg.goals[..]) {
            (None, &[goal]) if opts.mode == Mode::Plan => Some(goal),
            _ => committed,
        };
        let token = format_block_token(b, role);
        let summary = match committed {
            Some(share) => committed_stats(tg, share, opts),
            None => group_summary(tg, opts, attach),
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
        None => group_summary(tg, opts, attach),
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
        let plan_upgrades = opts.tree.slack > 0 && (committed.is_some() || opts.tree.budget > 0);
        let plan_views = visible_views(tg, opts.tree.all_views, committed, plan_upgrades);
        // A group already complete in its share has nothing left
        // to arrive: its plans are namings of the same finished
        // tiles, so they are listed but not priced — dividing the
        // row's odds between them would invent a choice, and
        // each would only repeat the reading's distance.
        let complete = committed.is_some_and(|(m, p)| {
            let mut counts = [0_u8; 34];
            for &t in &tg.tiles {
                counts[t as usize] += 1;
            }
            shape_distance(&counts, m, p) == 0
        });
        let price = price.filter(|_| !complete);
        render_group_plans(out, &plan_views, &goals, indent_level + 1, opts, price);
        return;
    }

    let mut views = views;
    // The extra readings the hung goals bring: ways to
    // interpret these tiles that only make sense once the rest
    // of the hand is thrown away, so they belong beside the
    // group's own views rather than under a heading.
    for sub in attach.iter().filter(|sg| sg.tiles == tg.tiles) {
        let Some(root) = sub.goal.root.as_ref() else {
            continue;
        };
        for view in visible_views(root, opts.tree.all_views, None, opts.tree.slack > 0) {
            if !views.iter().any(|had| had.nodes == view.nodes) {
                views.push(view);
            }
        }
    }
    render_views(out, &views, indent_level, opts, attach);
}

/// A group's visible views, uncommitted: the structural
/// complement to its plans.
fn render_views(
    out: &mut String,
    views: &[&View],
    indent_level: usize,
    opts: RenderOpts,
    attach: &[ShapeGoal],
) {
    let indent = DETAIL_LINE_INDENT.repeat(indent_level);
    if let [view] = views {
        render_nodes(out, &view.nodes, indent_level + 1, opts, attach);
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
            format_acceptance("uke", &view.acceptance, view.acceptance_count, opts.color),
        );
        render_nodes(out, &view.nodes, indent_level + 2, opts, attach);
    }
}

/// Plan-mode rendering of a group's visible views: plans are
/// enumerated jointly across the views so slack plans can be
/// judged against every exact plan, then rendered in two
/// passes — exact plans first, likeliest first across every
/// view (no View headers: plan rows name their shapes, so rows
/// from different block readings stay unambiguous listed
/// together), then surviving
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
    price: Option<&PriceCtx>,
) {
    let (per_view, exact) = scored_plans(views, goals, opts.tree, price);
    if per_view.iter().all(Vec::is_empty) {
        if let Some(v) = views.first() {
            render_nodes(out, &v.nodes, indent_level, opts, &[]);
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
    let worth_quoting = exact.len() > 1 || (opts.score.cumulative && opts.inherited < 1.);
    let denom: Option<f64> = (opts.score.plans && worth_quoting)
        .then(|| {
            let odds = exact.iter().map(|e| e.odds);
            if opts.score.split {
                odds.sum()
            } else {
                odds.fold(0_f64, f64::max)
            }
        })
        .filter(|&b| b > 0.);
    for entry in &exact {
        let ratio = denom.map(|b| entry.odds / b);
        render_plan_row(
            out,
            &views[entry.view].nodes,
            &per_view[entry.view][entry.plan],
            goals,
            indent_level,
            opts,
            RowExtras {
                ratio,
                price: entry.price.as_ref(),
                lead: String::new(),
                ctx: price,
                subtrees: true,
                note: "",
            },
        );
    }
    let mut upside: Vec<(usize, &Plan)> = per_view
        .iter()
        .enumerate()
        .flat_map(|(vi, plans)| plans.iter().filter(|p| p.slack > 0).map(move |p| (vi, p)))
        .collect();
    upside.sort_by(|a, b| b.1.promotion_count.cmp(&a.1.promotion_count));
    for (vi, plan) in upside {
        // A slack plan is not competing with the exact ones —
        // it explains a draw they miss — so it gets no ratio,
        // and no price: it is not yet a reading of the hand.
        render_plan_row(
            out,
            &views[vi].nodes,
            plan,
            goals,
            indent_level,
            opts,
            RowExtras::none(),
        );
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
    extras: RowExtras<'_>,
) {
    let price = extras.ctx;
    let indent = DETAIL_LINE_INDENT.repeat(indent_level);
    // Under 'cumulative' a nested plan is quoted against the
    // whole hand, so this row's odds multiply into everything
    // below it. A slack plan carries no ratio of its own and so
    // passes the factor through unchanged.
    let child_opts = RenderOpts {
        tree: TreeOpts {
            budget: opts.tree.budget - plan.slack,
            ..opts.tree
        },
        inherited: if opts.score.cumulative {
            opts.inherited * extras.ratio.unwrap_or(1.)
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
    let cells = if opts.tree.all_views {
        nodes
            .iter()
            .zip(plan.shares.iter().zip(&plan.dists))
            .map(|(node, (&share, &dist))| FlatCell { node, share, dist })
            .collect()
    } else {
        flatten_plan_cells(nodes, plan, child_opts.tree)
    };
    let (label, stat) = if plan.slack > 0 {
        (
            "Plan+:",
            format_acceptance("promo", &plan.promotions, plan.promotion_count, opts.color),
        )
    } else {
        // The row's acceptance is the reading's, not the tree's.
        // A block held outside the tree still wants tiles, and a
        // goal whose tree is already complete wants nothing else
        // — an ittsu one draw from its 9m would otherwise say
        // it accepts nothing at all.
        let (mut tiles, mut count) = (plan.acceptance.clone(), plan.acceptance_count);
        if let Some(ctx) = price {
            for cell in &ctx.outside {
                let Some(want) = cell.block else { continue };
                for tile in 0..34_u8 {
                    let at = tile as usize;
                    if want[at] > cell.counts[at] && !tiles.contains(&tile) {
                        tiles.push(tile);
                        count += ctx.wall[at];
                    }
                }
            }
        }
        tiles.sort_unstable();
        ("Plan:", format_acceptance("uke", &tiles, count, opts.color))
    };
    let odds = match extras.ratio {
        Some(r) => opts
            .color
            .neutral(format!("  {:.0}%", r * opts.inherited * 100.)),
        None => String::new(),
    };
    let value = match (extras.price, price) {
        (Some(price), Some(ctx)) => format!(
            "  {}  {}  {}",
            opts.color.neutral(format!(
                "{}  p={:.1}%",
                format_shanten(
                    plan.dists.iter().map(|&d| u16::from(d)).sum::<u16>()
                        + u16::from(ctx.extra_draws())
                ),
                price.odds * 100.
            )),
            opts.color.emphasis(price.format_ev()),
            opts.color.neutral(format!(
                "{}{}",
                describe_outcomes(price, ctx.pricing.ctx),
                extras.note
            )),
        ),
        _ => String::new(),
    };
    let _ = writeln!(
        out,
        "{}{} {}{}{}  {}{}{}",
        indent,
        opts.color.neutral(label),
        opts.color.neutral(goal_prefix),
        extras.lead,
        cells
            .iter()
            .map(|c| format_plan_cell(c.node, c.share, c.dist, child_opts))
            .collect::<Vec<_>>()
            .join("  "),
        stat,
        odds,
        value,
    );
    if !extras.subtrees {
        return;
    }
    // What the subtree of any one cell is read against: this
    // row minus that cell, on top of whatever the row itself
    // was read against. A slack row is priced at nothing and
    // passes nothing down — it is not a reading of the hand
    // yet, so neither is anything below it.
    let nested = |at: usize, siblings: &[FlatCell]| -> Option<PriceCtx> {
        let ctx = price?;
        let odds = extras.price?.odds;
        let rest: Vec<Cell> = siblings
            .iter()
            .enumerate()
            .filter(|&(i, _)| i != at)
            .map(|(_, c)| Cell {
                counts: node_counts(c.node),
                share: c.share,
                dist: c.dist,
                block: None,
            })
            .collect();
        Some(ctx.nested(&rest, odds))
    };
    if opts.tree.all_views {
        render_nodes_committed(
            out,
            nodes,
            plan,
            indent_level + 1,
            child_opts,
            price,
            extras.price,
        );
        return;
    }
    for (at, cell) in cells.iter().enumerate() {
        if let Node::Group(sub) = cell.node
            && committed_needs_expansion(cell.share, cell.dist)
        {
            let sub_price = nested(at, &cells);
            render_group(
                out,
                sub,
                indent_level + 1,
                child_opts,
                Some(cell.share),
                sub_price.as_ref(),
                &[],
            );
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
fn flatten_plan_cells<'a>(nodes: &'a [Node], plan: &Plan, t: TreeOpts) -> Vec<FlatCell<'a>> {
    fn push<'a>(
        nodes: &'a [Node],
        shares: &[(u8, u8)],
        dists: &[u8],
        t: TreeOpts,
        cells: &mut Vec<FlatCell<'a>>,
    ) {
        for (node, (&share, &dist)) in nodes.iter().zip(shares.iter().zip(dists)) {
            if let Node::Group(sub) = node
                && share != (0, 0)
                && let Some((sub_nodes, sub_plan)) = sole_committed_plan(sub, share, t)
            {
                push(sub_nodes, &sub_plan.shares, &sub_plan.dists, t, cells);
                continue;
            }
            cells.push(FlatCell { node, share, dist });
        }
    }
    let mut cells = Vec::new();
    push(nodes, &plan.shares, &plan.dists, t, &mut cells);
    cells
}

/// The unique plan a committed group resolves to, when exactly
/// one survives across its visible views at the current budget
/// and it is exact. Such a group's subtree would be one plan
/// line restating the parent cell, so the caller splices the
/// plan's cells into the parent row instead. A group that also
/// keeps upside plans is never spliced — its subtree has more
/// to say than the parent cell.
fn sole_committed_plan(tg: &TileGroup, share: (u8, u8), t: TreeOpts) -> Option<(&[Node], Plan)> {
    let views = visible_views(tg, t.all_views, Some(share), t.slack > 0);
    let lists: Vec<&[Node]> = views.iter().map(|v| v.nodes.as_slice()).collect();
    let per_view = enumerate_plans_multi(
        &lists,
        &[share],
        &t.draws.live,
        t.draws.unseen,
        t.budget,
        t.draws.horizon,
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

/// Expands every group sibling of a plan row under it, each
/// committed to its plan share (--all-views). Nothing that
/// would be a bare token prints — a block sibling, a cut group,
/// or a group collapsing to a block with no stats to add: the
/// row's own cells already show each of those in the brackets
/// of its share, and a line of them below the row would only
/// repeat it.
fn render_nodes_committed(
    out: &mut String,
    nodes: &[Node],
    plan: &Plan,
    indent_level: usize,
    opts: RenderOpts,
    price: Option<&PriceCtx>,
    row: Option<&Price>,
) {
    let cells: Vec<Cell> = nodes
        .iter()
        .zip(plan.shares.iter().zip(&plan.dists))
        .map(|(node, (&share, &dist))| Cell {
            counts: node_counts(node),
            share,
            dist,
            block: None,
        })
        .collect();
    for (at, (node, &share)) in nodes.iter().zip(plan.shares.iter()).enumerate() {
        let Node::Group(sub) = node else { continue };
        let sub_price = price.zip(row).map(|(ctx, p)| {
            let rest: Vec<Cell> = cells
                .iter()
                .enumerate()
                .filter(|&(i, _)| i != at)
                .map(|(_, c)| *c)
                .collect();
            ctx.nested(&rest, p.odds)
        });
        let mut lines = String::new();
        render_group(
            &mut lines,
            sub,
            indent_level,
            opts,
            Some(share),
            sub_price.as_ref(),
            &[],
        );
        let token_only = lines.lines().count() == 1 && !lines.trim().contains(' ');
        if !token_only {
            out.push_str(&lines);
        }
    }
}

/// The single block a committed group is left with, when its
/// share admits exactly one visible reading of one block
/// (23p→1m is just the taatsu): such a cell renders as the
/// block token instead of a bare group needing an annotation.
/// Only exact servers count — a reading that needs slack to
/// serve the share doesn't change what the cell is.
fn committed_single_block(tg: &TileGroup, share: (u8, u8), t: TreeOpts) -> Option<&Block> {
    match visible_views(tg, t.all_views, Some(share), false)[..] {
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
            if let Some(b) = committed_single_block(tg, share, opts.tree) {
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
    let wait = node_wait_equivalent(
        node,
        share,
        &opts.tree.draws.live,
        opts.tree.draws.unseen,
        opts.tree.draws.horizon,
    );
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
    let stats = shape_stats_with_live(&counts, &[share], &opts.tree.draws.live);
    let mut summary = opts.color.neutral(format_share(share, stats.distance));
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
    format_stats(
        &shape_stats_with_live(&counts, &[share], &opts.tree.draws.live),
        opts.color,
    )
}

/// Renders a view's nodes: consecutive blocks are coalesced
/// onto shared lines while nested groups recurse.
fn render_nodes(
    out: &mut String,
    nodes: &[Node],
    indent_level: usize,
    opts: RenderOpts,
    attach: &[ShapeGoal],
) {
    let indent = DETAIL_LINE_INDENT.repeat(indent_level);
    let mut pending: Vec<String> = Vec::new();
    let flush = |out: &mut String, pending: &mut Vec<String>| {
        if !pending.is_empty() {
            let _ = writeln!(out, "{}{}", indent, pending.join(" "));
            pending.clear();
        }
    };

    // A block with stats takes a line of its own; finished
    // blocks, which have none, share one.
    let block = |out: &mut String, pending: &mut Vec<String>, token: String, stats: String| {
        if stats.is_empty() {
            pending.push(token);
        } else {
            flush(out, pending);
            let _ = writeln!(out, "{indent}{token}  {stats}");
        }
    };
    for node in nodes {
        match node {
            Node::Block(b) => {
                let stats = block_stats(b, opts);
                block(out, &mut pending, format_block_token(b, None), stats);
            }
            Node::Group(sub) => {
                if let Some((token, stats)) = plain_block_token(sub, opts, attach) {
                    block(out, &mut pending, token, stats);
                    continue;
                }
                flush(out, &mut pending);
                render_group(out, sub, indent_level, opts, None, None, attach);
            }
        }
    }
    flush(out, &mut pending);
}

/// The acceptance of an unfinished block sitting in a view, toward
/// the mentsu its brackets say it is forming; nothing for a
/// finished block, and nothing for a lone tile, which in an
/// uncommitted view has no target to measure against.
fn block_stats(block: &Block, opts: RenderOpts) -> String {
    if !matches!(
        block,
        Block::Ryanmen(..) | Block::Kanchan(..) | Block::Penchan(..)
    ) {
        return String::new();
    }
    let mut counts = [0_u8; 34];
    for t in block.tiles() {
        counts[t as usize] += 1;
    }
    format_stats(
        &shape_stats_with_live(&counts, &[(1, 0)], &opts.tree.draws.live),
        opts.color,
    )
}

/// `uke=… imp=…` for a shape's stats, each part omitted when empty.
fn format_stats(stats: &ShapeStats, style: ColorStyle) -> String {
    let mut parts = Vec::new();
    if !stats.acceptance.is_empty() {
        parts.push(format_acceptance(
            "uke",
            &stats.acceptance,
            stats.acceptance_count,
            style,
        ));
    }
    if !stats.improvements.is_empty() {
        parts.push(format_acceptance(
            "imp",
            &stats.improvements,
            stats.improvement_count,
            style,
        ));
    }
    parts.join("  ")
}

/// The token, and stats if unfinished, of a nested group that is
/// one block with a single share, so its goal list would only
/// restate the token. Such a group renders exactly like a block
/// sibling — an unfinished one with its acceptance, a finished
/// one bare — so whether a block is annotated never depends on
/// how the analysis happened to represent it. Upgrade shares
/// count toward "more than one" only for an unfinished block —
/// on a finished run, triplet or pair they are noise. A group
/// some value goal hangs on always keeps its line, since that
/// goal is named there.
fn plain_block_token(
    tg: &TileGroup,
    opts: RenderOpts,
    attach: &[ShapeGoal],
) -> Option<(String, String)> {
    let [view] = visible_views(tg, opts.tree.all_views, None, false)[..] else {
        return None;
    };
    let [Node::Block(b)] = view.nodes.as_slice() else {
        return None;
    };
    let [goal] = tg.goals[..] else {
        return None;
    };
    if goal == (0, 0) || attach.iter().any(|sub| sub.tiles == tg.tiles) {
        return None;
    }
    let mut counts = [0_u8; 34];
    for &t in &tg.tiles {
        counts[t as usize] += 1;
    }
    let finished = shape_distance(&counts, goal.0, goal.1) == 0;
    if opts.tree.slack > 0 && !finished && !tg.upgrade_goals.is_empty() {
        return None;
    }
    let stats = if finished {
        String::new()
    } else {
        format_stats(&tg.stats, opts.color)
    };
    Some((format_block_token(b, None), stats))
}

fn group_summary(tg: &TileGroup, opts: RenderOpts, attach: &[ShapeGoal]) -> String {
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
        let wait = cell_wait_equivalent(
            &counts,
            (m, p),
            &opts.tree.draws.live,
            opts.tree.draws.unseen,
            opts.tree.draws.horizon,
        );
        // A goal out of reach in the draws left would read
        // ≈0.0, a number that says less than its distance does.
        if wait < 0.05 {
            return String::new();
        }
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
                .filter(|_| opts.tree.slack > 0)
                .map(|&(m, p)| {
                    // Always with its distance, :0 included: an
                    // upgrade costs a tile at the parent, so a
                    // bare «1p» would read as free.
                    format!(
                        "«{}:{}{}»",
                        format_goal(m, p),
                        shape_distance(&counts, m, p),
                        odds(m, p)
                    )
                }),
        )
        .chain(
            // A yaku that restricts which tiles may be held
            // reduces the hand to a smaller one, and where that
            // smaller hand is these tiles the yaku is simply
            // another share they can be read for — the rest of
            // the hand being thrown away is what buys it. So it
            // joins the goal list rather than heading a section
            // of its own, named and priced in place.
            attach
                .iter()
                .filter(|sub| sub.tiles == tg.tiles)
                .map(|sub| sub.goal_token(opts)),
        )
        .collect::<Vec<_>>()
        .join("|");
    let mut summary = style.neutral(format!("goals {goals}"));
    if !tg.stats.acceptance.is_empty() {
        let _ = write!(
            summary,
            "  {}",
            format_acceptance(
                "uke",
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

/// The header's shanten is the standard form's, which a riichi
/// player reads as the hand's shanten outright. Where chiitoitsu
/// or kokushi is strictly closer, say so beside it, so a complete
/// seven pairs does not read as a 3-shanten hand.
fn irregular_note(tehai: &[u8; 34], count: u8, goal: (u8, u8), tiles_away: u8) -> String {
    if goal != (4, 1) || count < FULL_HAND {
        return String::new();
    }
    let standard = i16::from(tiles_away) - 1;
    [
        ("chiitoitsu", shanten::calc_chitoi(tehai)),
        ("kokushi", shanten::calc_kokushi(tehai)),
    ]
    .into_iter()
    .filter(|&(_, s)| i16::from(s) < standard)
    .min_by_key(|&(_, s)| s)
    .map_or_else(String::new, |(name, s)| {
        // Shanten + 1 is tiles away; the lowest shanten is -1.
        let away = u16::try_from(i16::from(s) + 1).unwrap_or(0);
        format!("; {name}: {}", format_shanten(away))
    })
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

    /// The reading list a hand renders, as a string.
    /// The same hand under `--mode=shape`: one tree, with every
    /// goal hung on the tiles that reach it.
    fn shape_value_report(argv: &[&str]) -> String {
        value_report_mode(argv, Mode::Shape)
    }

    fn value_report(argv: &[&str]) -> String {
        value_report_mode(argv, Mode::Plan)
    }

    /// The list with the yaku goals held back, leaving only the
    /// readings of the hand as it stands.
    fn plain_report(argv: &[&str]) -> String {
        value_report_goals(argv, Mode::Plan, true)
    }

    fn value_report_mode(argv: &[&str], mode: Mode) -> String {
        value_report_goals(argv, mode, false)
    }

    /// Uncoloured options at the default horizon.
    fn test_opts(
        live: [u8; 34],
        all_views: bool,
        mode: Mode,
        slack: u8,
        score: Score,
    ) -> RenderOpts {
        RenderOpts {
            tree: TreeOpts {
                draws: Draws {
                    live,
                    unseen: unseen_of(&live),
                    horizon: DEFAULT_PLAN_HORIZON,
                },
                all_views,
                slack,
                budget: slack,
            },
            color: ColorStyle::disabled(),
            mode,
            score,
            inherited: 1.,
        }
    }

    fn value_report_goals(argv: &[&str], mode: Mode, plain_only: bool) -> String {
        let args = Args::parse_from(
            std::iter::once("analyze_hand")
                .chain(argv.iter().copied())
                .chain(std::iter::once("--value")),
        );
        let tehai = hand(&args.hand).unwrap();
        let mut live = [0_u8; 34];
        for (l, &c) in live.iter_mut().zip(tehai.iter()) {
            *l = 4_u8.saturating_sub(c);
        }
        let opts = test_opts(live, false, mode, 0, Score::default());
        let root = analyze_hand_slack(&tehai, 4, 1, ViewStyle::Refined, 0);
        let mut goals = value_goals(
            &tehai,
            root,
            4,
            1,
            &situation(&args, ViewStyle::Refined),
            opts.tree,
        )
        .unwrap();
        if plain_only {
            goals.retain(|g| g.yaku.is_none());
        }
        let mut out = String::new();
        if mode == Mode::Shape {
            render_shape_readings(&mut out, &goals, &args, opts);
        } else {
            render_readings(&mut out, &goals, &args, opts);
        }
        out
    }

    /// The expanded reading rows of a report, best first.
    fn readings(out: &str) -> Vec<&str> {
        out.lines().filter(|l| l.starts_with("  Plan:")).collect()
    }

    /// The plan rows nested inside an expanded reading.
    fn nested_readings(out: &str) -> Vec<&str> {
        out.lines()
            .filter(|l| l.starts_with("      Plan:"))
            .collect()
    }

    /// The `p=` percentage a priced row quotes.
    fn odds_of(row: &str) -> f64 {
        let at = row.find("p=").unwrap() + 2;
        let rest = &row[at..];
        let end = rest.find('%').unwrap();
        rest[..end].parse().unwrap()
    }

    /// The `ev=` a priced row quotes, star and all.
    fn ev_of(row: &str) -> f64 {
        let at = row.find("ev=").unwrap() + 3;
        let rest = &row[at..];
        let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
        rest[..end].trim_end_matches('*').parse().unwrap()
    }

    /// The han a reading or goal row claims.
    fn han_of(row: &str) -> u8 {
        let words: Vec<&str> = row.split_whitespace().collect();
        let at = words.iter().position(|w| *w == "han").unwrap();
        words[at - 1].parse().unwrap()
    }

    #[test]
    fn a_reading_is_credited_with_every_yaku_it_lands() {
        // Every tile is a simple and every block a run, so the
        // best reading is tanyao and pinfu at once. A list that
        // priced one goal at a time could only report one of
        // them, and would understate the hand by a han.
        let out = value_report(&["23445m234p33667s", "--yaku-slack", "0"]);
        let best = readings(&out)[0];
        assert!(best.contains("tanyao"), "{out}");
        assert!(best.contains("pinfu"), "{out}");
        assert_eq!(han_of(best), 3, "riichi and both yaku: {out}");
    }

    #[test]
    fn a_nested_reading_is_priced_like_a_root_one() {
        // The 3456m group has four readings, and until they
        // were priced they carried acceptance and nothing
        // else — so the choice between them read as "take the
        // widest" even where the widest is the worst. Every
        // nested row now names the yaku the whole hand lands
        // if the group goes that way, and its odds are the
        // parent row's odds divided among them, so the ev
        // column means the same thing at every depth.
        let out = value_report(&["3456m234p567p88s5z", "--yaku-slack", "0"]);
        let parent = readings(&out)
            .into_iter()
            .find(|r| r.contains("3456m\u{2192}2m:2"))
            .unwrap_or_else(|| panic!("{out}"));
        let nested = nested_readings(&out);
        assert!(nested.len() > 1, "{out}");
        for row in &nested {
            assert!(row.contains("ev="), "{out}");
            assert!(row.contains("riichi"), "{out}");
        }
        let odds: f64 = nested.iter().map(|r| odds_of(r)).sum();
        assert!(
            (odds - odds_of(parent)).abs() < 0.15,
            "nested odds divide the row above them: {out}"
        );
    }

    #[test]
    fn the_widest_branch_of_a_group_is_not_always_the_best_one() {
        // Inside 3456m, reading it as 34m+56m accepts fourteen
        // tiles and every one of them keeps tanyao; reading it
        // as 3m+456m accepts seventeen and three of them —
        // the 1m and 2m — are terminals that do not. That is
        // the whole point of pricing a nested row: acceptance
        // alone ranks these the wrong way round.
        let out = value_report(&["3456m234p567p88s5z", "--yaku-slack", "0"]);
        let nested = nested_readings(&out);
        let wide = nested
            .iter()
            .find(|r| r.contains("(3m)"))
            .unwrap_or_else(|| panic!("{out}"));
        let narrow = nested
            .iter()
            .find(|r| r.contains("(34m)"))
            .unwrap_or_else(|| panic!("{out}"));
        assert!(wide.contains("\u{d7}17"), "the wider branch: {out}");
        assert!(narrow.contains("\u{d7}14"), "the narrower branch: {out}");
        assert!(
            ev_of(wide) < ev_of(narrow),
            "and the worse one, having drawn the terminals: {out}"
        );
    }

    #[test]
    fn the_run_that_lands_sanshoku_beats_the_one_that_does_not() {
        // 345m 345p 34s 678p 99s is one draw from home either
        // way, and which draw decides what it is worth: the 5s
        // makes 345s and the sanshoku, the 2s makes 234s and a
        // pinfu. The row has to say both, because a reading
        // priced at its best outcome would claim 7700 and mean
        // it.
        let out = value_report(&["345m345p34s678p99s", "--yaku-slack", "0"]);
        let best = readings(&out)[0];
        assert!(best.contains("sanshoku(345)"), "{out}");
        assert!(
            best.matches("han").count() > 1,
            "and says it is not certain: {out}",
        );
    }

    #[test]
    fn an_ittsu_and_two_dragons_do_not_fit_in_one_hand() {
        // Ittsu wants three of the four mentsu and each dragon
        // wants the fourth. Every reading of 123456789m CC FF
        // is worth the ittsu and one dragon, and the list must
        // not find a reading worth both — which is what asking
        // the yaku one at a time would say.
        let out = value_report(&["123456789m CCFF", "--yaku-slack", "0"]);
        for row in readings(&out) {
            assert!(row.contains("ittsu(m)"), "{out}");
            assert_eq!(
                row.matches("yakuhai").count(),
                1,
                "one spare mentsu, one dragon: {out}",
            );
        }
    }

    #[test]
    fn interchangeable_completions_are_one_reading() {
        // Pinfu enumerates one legal block at a time, so a lone
        // 7s comes back as 567s, as 678s and as 789s. That is
        // one cell — a 7s growing into a run — and the draws
        // decide which, so the row says `(7s)` and takes the
        // odds of all three.
        let out = value_report(&["2345678p11z227s3m"]);
        let row = readings(&out)
            .into_iter()
            .find(|r| r.contains("pinfu") && r.contains("(7s)"))
            .unwrap_or_else(|| panic!("{out}"));
        assert!(!row.contains("7s\u{2192}"), "no completion is named: {out}");
        let acc = row
            .split("uke=")
            .nth(1)
            .unwrap()
            .split('\u{d7}')
            .next()
            .unwrap();
        for tile in ["5s", "6s", "8s"] {
            assert!(
                acc.contains(tile.trim_end_matches('s')),
                "{tile} widens the merged wait: {acc} in {out}"
            );
        }
    }

    #[test]
    fn a_goal_is_one_row_over_a_group_of_its_own() {
        // chinitsu resolves fifteen ways, and listing all
        // fifteen at the top puts the ways of resolving one
        // decision beside the decision itself. The row is the
        // cut and the rest of the hand as one group; the
        // fifteen are that group's plans.
        let out = value_report(&["12345678m99m11p5s"]);
        let rows: Vec<&str> = readings(&out)
            .into_iter()
            .filter(|r| r.contains("chinitsu"))
            .collect();
        assert_eq!(rows.len(), 1, "{out}");
        assert!(rows[0].contains("~11p5s"), "{out}");
        assert!(rows[0].contains("1234567899m\u{2192}4m+1p:4"), "{out}");
        // And it is admitted on what aiming at it is worth
        // rather than on its widest single reading, which is a
        // fifteenth of that and loses to the bar.
        assert!(ev_of(rows[0]) > 700., "{out}");
    }

    #[test]
    fn shape_mode_hangs_a_goal_on_the_tiles_that_reach_it() {
        // chinitsu here reads exactly the tiles of a group of
        // the plain tree — throwing 11p and 5s away is what
        // unlocks it — so it hangs under that group as another
        // share those tiles can be read for, rather than
        // reprinting them as a tree of its own.
        let out = shape_value_report(&["12345678m99m11p5s", "--yaku", "chinitsu(m)"]);
        let owner = out
            .lines()
            .find(|l| l.trim_start().starts_with("Group: 1234567899m "))
            .unwrap_or_else(|| panic!("{out}"));
        // In the goal list of the group whose tiles it reads,
        // not heading a section of its own.
        assert!(
            owner.contains("goals 3m|3m+1p:1|4m:2|4m+1p+chinitsu(m):4 ev="),
            "{out}"
        );
        assert!(
            !out.lines()
                .any(|l| l.trim_start().starts_with("chinitsu(m):")),
            "no header: {out}"
        );
        // And its readings are extra views of those tiles.
        let views = out.lines().filter(|l| l.starts_with("    View ")).count();
        assert!(views > 2, "chinitsu brings views of its own: {out}");
    }

    #[test]
    fn shape_mode_and_plan_mode_offer_the_same_goals() {
        // The two views disagree about how to show a goal,
        // never about whether it is worth considering.
        let hand = "2345678p11z227s3m";
        let shapes = shape_value_report(&[hand]);
        let plans = value_report(&[hand]);
        for yaku in ["tanyao", "ittsu(p)", "pinfu", "sanshoku(234)", "chinitsu"] {
            assert_eq!(
                shapes.contains(yaku),
                plans.contains(yaku),
                "{yaku}: shape\n{shapes}\nplan\n{plans}"
            );
        }
    }

    #[test]
    fn a_goal_is_shown_as_readings_or_not_at_all() {
        // Junchan is one draw off here and pays more than the
        // hand's own reading, and it still earns no line of its
        // own: holding out for it keeps the same thirteen tiles
        // while accepting fewer of them, which is furiten. What
        // it is worth is in the readings that take it when it
        // comes — including which tile brings it.
        let out = value_report(&["1113999m1117999s"]);
        for line in out.lines().skip(1).filter(|l| !l.trim().is_empty()) {
            let head = line.trim_start();
            assert!(
                head.starts_with("Plan:") || head.starts_with("Group:"),
                "every row is a reading, not a summary: {out}"
            );
        }
        let row = readings(&out)
            .into_iter()
            .find(|r| r.contains("1113m"))
            .unwrap_or_else(|| panic!("{out}"));
        assert!(row.contains("junchan"), "{out}");
        assert!(
            row.contains("(2m, 57%)") && row.contains("(3m, 43%)"),
            "the 2m is the takame and the row says so: {out}"
        );
    }

    #[test]
    fn an_expensive_goal_further_out_beats_the_weakest_reading() {
        // The bar is the cheapest thing the hand already offers
        // at its own best shanten, not the dearest. Tanyao here
        // costs a fourth draw and is worth a fraction of the
        // ittsu reading at the top of the list — but far more
        // than the weakest reading of the hand as it stands,
        // which is what a goal has to compete with.
        let out = value_report(&["2345678p11z227s3m"]);
        let rows = readings(&out);
        let tanyao = rows
            .iter()
            .find(|r| r.contains("tanyao"))
            .unwrap_or_else(|| panic!("{out}"));
        // It costs a fourth draw where the hand as it stands
        // needs three, so a bar set at the best reading of the
        // hand would never let it in.
        assert!(tanyao.contains(" 3-shanten"), "{out}");
        let plain: Vec<f64> = rows
            .iter()
            .filter(|r| r.contains(" 2-shanten"))
            .map(|r| ev_of(r))
            .collect();
        assert!(!plain.is_empty(), "{out}");
        let weakest = plain.iter().copied().fold(f64::INFINITY, f64::min);
        let best = plain.iter().copied().fold(0., f64::max);
        assert!(ev_of(tanyao) >= weakest, "{out}");
        assert!(weakest < best, "the bar is the weaker of the two: {out}");
    }

    #[test]
    fn a_yaku_asked_for_by_name_is_answered_or_refused() {
        let ctx = Context {
            closed: true,
            seat: None,
            round: None,
        };
        let tehai = hand("1113999m1117999s").unwrap();
        let mut live = [0_u8; 34];
        for (l, &c) in live.iter_mut().zip(tehai.iter()) {
            *l = 4_u8.saturating_sub(c);
        }
        let asked = |name: &str, ctx: Context| {
            forced_yaku(&[name.to_owned()], ctx, &tehai, &live, 4, 1).map_err(|e| e.to_string())
        };
        assert!(asked("pinfuu", ctx).unwrap_err().contains("unknown yaku"));
        // A family names many, and the hand having no tiles for
        // most of them is not a reason to refuse the question.
        assert!(asked("iipeiko", ctx).unwrap().len() > 1);
        assert_eq!(asked("junchan", ctx).unwrap(), vec![Yaku::Junchan]);
        let open = Context {
            closed: false,
            ..ctx
        };
        assert!(
            asked("pinfu", open)
                .unwrap_err()
                .contains("needs a closed hand")
        );
        assert!(
            asked("yakuhai(W)", ctx)
                .unwrap_err()
                .contains("neither this seat's wind nor the round's")
        );
    }

    #[test]
    fn only_the_closest_member_of_a_family_earns_a_row() {
        // Seven sanshoku are the same advice at seven prices.
        // Only the one the hand is nearest belongs in a list
        // meant for choosing between plans.
        let out = value_report(&["345m345p34s678p99s"]);
        let mut offered: Vec<&str> = out
            .match_indices("sanshoku(")
            .map(|(at, _)| {
                let rest = &out[at..];
                &rest[..rest.find(')').unwrap() + 1]
            })
            .collect();
        offered.sort_unstable();
        offered.dedup();
        assert_eq!(offered, ["sanshoku(345)"], "{out}");
    }

    #[test]
    fn a_goal_that_holds_blocks_back_still_says_what_it_wants() {
        // Aiming at ittsu here leaves the tree with nothing to
        // do: 234p and 55s are finished, and the only draw the
        // hand still owes is the 9m of a block held outside the
        // tree. Reading the acceptance off the tree alone would
        // say the hand accepts nothing.
        let out = value_report(&["123m456m78m234p55s", "--yaku", "ittsu(m)"]);
        let row = readings(&out)
            .into_iter()
            .find(|r| r.contains("789m"))
            .unwrap_or_else(|| panic!("{out}"));
        assert!(
            row.contains("uke=9m\u{d7}4"),
            "and weighs it against the whole wall, which the              goal has already spent on the block itself: {out}",
        );
    }

    #[test]
    fn one_reading_is_not_listed_twice_at_two_prices() {
        // 123m 789m 123p 99p 3s 5s reads as junchan the same
        // way twice: the sanshoku goal holds 123m, 123p and a
        // 3s bound for 123s out of its tree, and the junchan
        // goal arranges the identical five blocks. Same tiles,
        // same wait, two rows — and two prices, because an
        // arrangement takes its share of its own goal's odds
        // and a plan its share of the hand's.
        let out = value_report(&["123m789m123p99p35s"]);
        let rows = readings(&out);
        let same = rows
            .iter()
            .filter(|r| r.contains("uke=12s") && r.contains("(3s\u{2192}123s)"))
            .count();
        assert_eq!(same, 1, "{out}");
    }

    #[test]
    fn the_readings_of_the_hand_sum_to_what_the_header_says() {
        // The header is the hand's own expected value, and the
        // rows that read the hand as it stands are meant to
        // divide it. A row that restates another takes a second
        // share of the same odds and the column stops adding up.
        //
        // Only those rows: a goal that throws tiles away is one
        // row worth its whole self, on the same scale as any
        // other row with a subtree under it, and it has no
        // share of the untouched hand's odds to divide. That a
        // goal must not restate a reading it sits beside is
        // [`one_reading_is_not_listed_twice_at_two_prices`].
        let out = plain_report(&["1113m789p123s99s2m"]);
        let header: f64 = {
            let at = out.find("stands: ev=").unwrap() + 11;
            let rest = &out[at..];
            rest[..rest.find(']').unwrap()].parse().unwrap()
        };
        let total: f64 = readings(&out).iter().map(|r| ev_of(r)).sum();
        assert!(
            (total - header).abs() <= 2.,
            "rows sum to {total}, header says {header}: {out}",
        );
    }

    #[test]
    fn a_hand_that_doubles_a_run_is_credited_with_the_iipeiko() {
        // 234m 234m 456p 789p 99s is finished, and it is pinfu
        // and iipeiko together — the yaku whose anchor wants
        // one run twice, which is the case the fast reduction
        // was proved wrong on and the search has to answer.
        let out = value_report(&["223344m456p789p99s"]);
        let best = readings(&out)[0];
        assert!(best.contains("iipeiko(234m)"), "{out}");
        assert_eq!(han_of(best), 3, "riichi, pinfu and iipeiko: {out}");
    }

    #[test]
    fn a_shared_run_is_paid_for_once() {
        // 123m 123m 123p 123s 55z is chanta, sanshoku and
        // iipeiko at once. Sanshoku wants a 123m and iipeiko
        // wants two; the hand builds two, not three, so all
        // three yaku fit in its four mentsu.
        let out = value_report(&["112233m123p123s55z"]);
        let best = readings(&out)[0];
        for yaku in ["chanta", "sanshoku(123)", "iipeiko(123m)"] {
            assert!(best.contains(yaku), "{yaku} missing: {out}");
        }
        assert_eq!(han_of(best), 6, "{out}");
    }

    #[test]
    fn an_ittsu_a_reading_can_still_miss_is_not_claimed_outright() {
        // 12345m 79m 234p 3p 55s reads as two manzu mentsu from
        // 12345m and a third from 79m, which is an ittsu if the
        // middle one lands on 456m. Drawing the 3m makes 345m
        // instead and there is no ittsu at all — the row's own
        // subtree says so, splitting into a branch that keeps
        // it and one that does not.
        //
        // The parent claimed it outright, because a yaku that
        // demands blocks conditions one cell rather than all of
        // them, and asking the cells one at a time dropped the
        // constraint entirely.
        let out = value_report(&["12345m79m234p55s3p"]);
        let best = readings(&out)[0];
        assert!(best.contains("ittsu(m)"), "{out}");
        assert!(
            best.matches("han").count() > 1,
            "and does not claim it outright: {out}",
        );
    }

    #[test]
    fn a_reachable_yaku_is_not_a_certain_one() {
        // 123m 23m 789p 111s 99s is one draw from home, and
        // which draw decides what it is worth: the 1m makes a
        // second 123m and junchan, the 4m makes 234m and a
        // thousand-point hand. Pricing the row at its best
        // outcome said 7700 and meant it.
        let out = value_report(&["123m23m789p111s99s"]);
        let row = readings(&out)[0];
        assert!(row.contains("junchan"), "{out}");
        assert!(
            row.contains("(1m, 43%)"),
            "three 1m against four 4m, and the row says which: {out}"
        );
        assert!(
            row.contains("1000"),
            "the other 57% pays riichi alone: {out}"
        );
        let ev: f64 = row
            .split("ev=")
            .nth(1)
            .and_then(|rest| rest.split_whitespace().next())
            .and_then(|n| n.parse().ok())
            .unwrap();
        assert!(
            (1500.0..2500.0).contains(&ev),
            "priced between its two outcomes, not at the better one: {out}"
        );
    }

    #[test]
    fn a_wait_you_cannot_narrow_is_not_a_second_reading() {
        // The same hand: "keep these thirteen tiles but take
        // only the 1m" is not a line, because passing the 4m
        // is furiten. It must not appear as a reading of its
        // own alongside the one that takes either.
        let out = value_report(&["123m23m789p111s99s"]);
        let rows = readings(&out);
        assert_eq!(rows.len(), 1, "{out}");
        assert!(rows[0].contains("uke=14m×7"), "{out}");
    }

    #[test]
    fn a_yaku_the_hand_already_lands_is_not_also_a_goal() {
        // Aiming at tanyao here restricts nothing, so it is not
        // a road to choose — it is what the reading above
        // already pays. Listing it again would quote the same
        // tiles twice at two different prices.
        let out = value_report(&["23445m234p33667s", "--yaku-slack", "0"]);
        assert!(readings(&out)[0].contains("tanyao"), "{out}");
        assert!(
            !out.lines().any(|l| l.starts_with("  tanyao:")),
            "no goal row for a yaku the hand already has: {out}"
        );
    }

    #[test]
    fn an_open_hand_with_no_yaku_is_worth_nothing() {
        // Read the chun pair as the hand's pair and an open
        // hand has nothing to win on, dora or no dora.
        let out = value_report(&["234m567p11s99sCC3z", "--open", "--dora", "1m"]);
        let worthless = readings(&out)
            .into_iter()
            .find(|l| l.contains("no yaku"))
            .unwrap_or_else(|| panic!("{out}"));
        assert!(worthless.contains("ev=0"), "{out}");
        assert!(worthless.contains("<77z>"), "the pair reading: {out}");
        // Closed, the same reading can always riichi.
        let closed = value_report(&["234m567p11s99sCC3z", "--dora", "1m"]);
        assert!(!closed.contains("no yaku"), "{closed}");
    }

    #[test]
    fn a_dragon_pair_makes_the_triplet_reading_the_better_one() {
        // The chun pair can be the hand's pair or its fifth
        // block. Both readings are two draws out and one is
        // worth twice the other, which is the whole reason the
        // rows are ordered by what they pay.
        let out = value_report(&["234m567p11s99sCC3z", "--yaku-slack", "0"]);
        let rows = readings(&out);
        assert!(rows[0].contains("yakuhai(C)"), "{out}");
        assert!(
            rows.last().is_some_and(|l| !l.contains("yakuhai")),
            "the pair reading pays riichi alone: {out}"
        );
    }

    #[test]
    fn a_restricted_reading_still_accounts_for_every_tile() {
        // Aiming at honitsu means throwing the 3m and 5s away.
        // The row says so: they are cut cells in it, so the
        // reading covers the same thirteen tiles as the rows it
        // is being compared against.
        let out = value_report(&["3m5s123456789p11z", "--yaku", "honitsu(p)"]);
        let honitsu = readings(&out)
            .into_iter()
            .find(|l| l.contains("honitsu"))
            .unwrap_or_else(|| panic!("{out}"));
        assert!(honitsu.contains("~3m5s"), "{out}");
    }

    #[test]
    fn a_wind_is_only_a_yaku_once_the_seat_is_known() {
        let hand_str = "234m567p11s99sEE3z";
        let blind = value_report(&[hand_str, "--yaku-slack", "0"]);
        assert!(
            !blind.contains("yakuhai(E)"),
            "with no seat or round, East is nobody's yaku: {blind}"
        );
        let seated = value_report(&[hand_str, "--yaku-slack", "0", "--seat", "E"]);
        assert!(seated.contains("yakuhai(E)"), "{seated}");
        // Seat and round both East is a double East, two han.
        let double = value_report(&[hand_str, "--yaku-slack", "0", "--seat", "E", "--round", "E"]);
        fn row(out: &str) -> &str {
            out.lines()
                .find(|l| l.contains("yakuhai(E)"))
                .unwrap_or_else(|| panic!("{out}"))
        }
        assert!(
            han_of(row(&double)) > han_of(row(&seated)),
            "double East must score more han\n{double}"
        );
    }

    #[test]
    fn a_block_constrained_yaku_shows_its_blocks() {
        // 123m 789p 111s EEE 99s: every block touches an end.
        // Chanta has no decomposition — the ordinary one would
        // plan blocks it forbids — but its legal blocks are a
        // fixed list, so the reading can be named outright.
        let out = value_report(&["123m789p111s99sEE1z"]);
        let chanta = readings(&out)
            .into_iter()
            .find(|l| l.contains("chanta"))
            .unwrap_or_else(|| panic!("{out}"));
        for block in ["[123m]", "[789p]", "[111s]", "<99s>", "[111z]"] {
            assert!(chanta.contains(block), "{block} missing from {out}");
        }
        assert!(chanta.contains("  complete  "), "{out}");
    }

    #[test]
    fn an_unfinished_arrangement_says_what_it_still_wants() {
        // 123m 789p 111s EE and a lone 9s: the 9s triplet is
        // the fifth block and it owes two draws.
        let out = value_report(&[
            "123m789p111s9sEE",
            "--yaku",
            "chanta",
            "--mg",
            "4",
            "--pg",
            "1",
        ]);
        let chanta = readings(&out)
            .into_iter()
            .find(|l| l.contains("chanta"))
            .unwrap_or_else(|| panic!("{out}"));
        assert!(chanta.contains("1-shanten"), "{out}");
        assert!(chanta.contains("uke="), "{out}");
    }

    #[test]
    fn toitoi_is_never_a_goal_but_is_always_a_credit() {
        // Aiming at toitoi is what the analyzer misprices, not
        // recognising it: a reading that is already all
        // triplets is in front of us and worth what it is
        // worth. So there is no toitoi road unless one is
        // asked for, and a reading that lands it says so
        // either way.
        let hand_str = "11m22p33s44s55s66s7z";
        let out = value_report(&[hand_str]);
        assert!(
            !out.lines().any(|l| l.starts_with("  toitoi:")),
            "no toitoi goal by default: {out}"
        );
        let asked = value_report(&[hand_str, "--yaku", "toitoi"]);
        assert!(asked.contains("toitoi"), "{asked}");
    }

    /// How many tiles off the best reading crediting `name` is,
    /// read back from the shanten its row prints.
    fn away_of(out: &str, name: &str) -> u8 {
        let row = out
            .lines()
            .find(|l| l.contains(name))
            .unwrap_or_else(|| panic!("no {name} row in:\n{out}"));
        let word = row
            .split_whitespace()
            .find(|w| matches!(*w, "complete" | "tenpai") || w.ends_with("-shanten"))
            .unwrap_or_else(|| panic!("no distance in {row}"));
        match word {
            "complete" => 0,
            "tenpai" => 1,
            w => w.trim_end_matches("-shanten").parse::<u8>().unwrap() + 1,
        }
    }

    #[test]
    fn pinfu_will_not_pair_a_dragon() {
        // Four runs are in place; the only pair on offer is a
        // chun pair, which scores a yakuhai and so is not a
        // pinfu pair. The finished reading is therefore not a
        // pinfu one, and every reading that is costs draws.
        let out = value_report(&["123m456m789m123p CC", "--yaku", "pinfu"]);
        let done = readings(&out)
            .into_iter()
            .find(|l| l.contains("  complete  "))
            .unwrap_or_else(|| panic!("{out}"));
        assert!(
            !done.contains("pinfu"),
            "a chun pair is not a pinfu pair: {out}"
        );
        // Every pinfu reading breaks the finished hand up to
        // buy a pair that scores nothing.
        for row in readings(&out).into_iter().filter(|r| r.contains("pinfu")) {
            assert!(!row.contains("  complete  "), "{out}");
        }
        assert!(away_of(&out, "pinfu") > 0, "{out}");
    }

    #[test]
    fn pinfu_pairs_a_wind_that_scores_nothing_here() {
        // The same shape with a south pair: worthless as a
        // yakuhai in the east round from the east seat, and so
        // a perfectly good pinfu pair — but only once the seat
        // and round are known.
        let hand_str = "123m456m789m123p SS";
        let known = value_report(&[hand_str, "--seat", "E", "--round", "E"]);
        let done = readings(&known)
            .into_iter()
            .find(|l| l.contains("  complete  "))
            .unwrap_or_else(|| panic!("{known}"));
        assert!(done.contains("pinfu"), "{known}");
        let blind = value_report(&[hand_str]);
        let done = readings(&blind)
            .into_iter()
            .find(|l| l.contains("  complete  "))
            .unwrap_or_else(|| panic!("{blind}"));
        assert!(
            !done.contains("pinfu"),
            "an unknown wind is treated as one that might score: {blind}"
        );
    }

    #[test]
    fn a_named_yaku_is_analysed_however_far_off_it_is() {
        let hand_str = "3m123456p2278s11z";
        assert!(
            !value_report(&[hand_str]).contains("chinitsu"),
            "chinitsu is far too distant to volunteer"
        );
        let forced = value_report(&[hand_str, "--yaku", "chinitsu(p)"]);
        let rows: Vec<&str> = readings(&forced)
            .into_iter()
            .filter(|r| r.contains("chinitsu(p)"))
            .collect();
        assert!(!rows.is_empty(), "{forced}");
        // Eight draws out its odds are a floor rather than a
        // measurement, and the row says so rather than passing
        // a refusal to guess off as a verdict.
        assert!(rows.iter().all(|r| r.contains("(asked for)")), "{forced}");
        assert!(rows.iter().all(|r| r.contains("ev=0*")), "{forced}");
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
        let opts = test_opts(live, all_views, mode, slack, Score::default());
        render_group(&mut out, &root, 0, opts, None, None, &[]);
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
        let opts = test_opts(live, false, Mode::Plan, 0, score);
        render_group(&mut out, &root, 0, opts, None, None, &[]);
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
    fn out_of_range_flags_are_refused_rather_than_capped() {
        for argv in [
            &["--turn", "0"][..],
            &["--turn", "19"],
            &["--mg", "5"],
            &["--pg", "2"],
            &["--slack", "2"],
            &["--fractal", "--horizon", "7"],
            &["--fractal", "--max-work", "0"],
            &["--fractal", "--max-nodes", "4097"],
        ] {
            let full = ["analyze_hand", "123m"]
                .into_iter()
                .chain(argv.iter().copied());
            assert!(Args::try_parse_from(full).is_err(), "{argv:?}");
        }
        assert!(Args::try_parse_from(["analyze_hand", "123m", "--turn", "18"]).is_ok());
    }

    #[test]
    fn outcome_lines_add_up_and_count_in_words() {
        let outcome = |yaku: Vec<Yaku>, han: u8, points: i32, share: f64| Outcome {
            yaku,
            han,
            points,
            dora: 0,
            share,
            tiles: Vec::new(),
        };
        let east = Context {
            closed: true,
            seat: Some(27),
            round: Some(27),
        };
        let double = outcome(vec![Yaku::Yakuhai(27)], 3, 3900, 1.);
        assert_eq!(double.describe(east), "riichi+yakuhai(E)×2 3 han 3900");
        let open = Context {
            closed: false,
            seat: None,
            round: None,
        };
        let nothing = outcome(vec![], 0, 0, 1.);
        assert_eq!(nothing.describe(open), "no yaku: an open hand needs one");
        let price = |share: f64, n: usize| Price {
            outcomes: (0..n)
                .map(|i| outcome(vec![], 1, 1000 - i as i32, share))
                .collect(),
            odds: share,
            ev: 0.,
            floored: share == 0.,
        };
        let measured = describe_outcomes(&price(0.2, OUTCOMES_SHOWN + 1), east);
        assert!(measured.ends_with(" · 1 cheaper way (20%)"), "{measured}");
        let unmeasured = describe_outcomes(&price(0., OUTCOMES_SHOWN + 2), east);
        assert!(!unmeasured.contains('%'), "{unmeasured}");
        assert!(unmeasured.ends_with(" · 2 cheaper ways"), "{unmeasured}");
    }

    #[test]
    fn fractal_flags_need_fractal_even_beside_value() {
        let stray = |argv: &[&str]| {
            let argv = ["analyze_hand", "123m"]
                .into_iter()
                .chain(argv.iter().copied());
            stray_fractal_flags(&Args::command().try_get_matches_from(argv).unwrap())
        };
        assert_eq!(
            stray(&["--value", "--horizon", "3"]).as_deref(),
            Some("--horizon needs --fractal")
        );
        assert_eq!(
            stray(&["--open", "--json", "--no-red-fives"]).as_deref(),
            Some("--json, --no-red-fives need --fractal")
        );
        assert_eq!(stray(&["--fractal", "--json"]), None);
        assert_eq!(stray(&["--value"]), None);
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
        assert!(out.contains("uke=7m×2"), "output:\n{out}");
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
            collapsed.contains("(34m) goals cut|1m:1 uke=25m×8 imp=34m×6"),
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
        // Complete plans legitimately show uke=-, but no
        // remaining view should (those were all cut-only).
        assert!(!out.contains("View 1  uke=-"), "output:\n{out}");
        assert!(!out.contains("View 2  uke=-"), "output:\n{out}");
        // 34m collapses to a single one-block view, so it
        // renders as its token, without a Group header.
        let collapsed = collapse(&out);
        assert!(
            collapsed.contains("(34m) goals cut|1m:1 uke=25m×8 imp=34m×6"),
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
            collapsed.contains("Plan: (34m) [789m] <77p> 2355779s→2m:2 uke=25m145678s×28"),
            "output:\n{out}"
        );
        assert!(
            collapsed.contains("Group: 2355779s 2m:2 uke=145678s×20"),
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
            collapsed.contains("Plan: (34m) [789m] ~77p (23s) 55779s→1m+1p:1 uke=25m14578s×24"),
            "output:\n{out}"
        );
        assert!(
            !collapsed.contains("Group: 2355779s 2m+1p:2"),
            "output:\n{out}"
        );
        // One-away shapes resolving into more than one block
        // still expand: 1m+1p must show which tiles take the
        // pair.
        assert!(
            collapsed.contains("Group: 2355779s 1m+1p:1"),
            "output:\n{out}"
        );
        assert!(
            collapsed
                .contains("Group: 55779s 1m+1p:1 uke=578s×8 imp=3469s×14\nPlan: <55s> 779s→1m:1"),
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
            collapsed.contains("Plan: ~235s (57s) (79s) uke=68s×8"),
            "output:\n{out}"
        );
        assert!(
            collapsed.contains("Plan: 235s→1m:1 (57s) (79s) uke=1468s×16"),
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
            collapsed.contains("Plan: (34p) (78p) [345s] ~4s [678s] <99s> uke=2569p×16"),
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
            collapsed.contains("Plan: (34p) (78p) [345s] ~4s [678s] <99s> uke=2569p×16"),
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
            collapsed.contains("Group: 344567899s 3m+1p:2 uke=234569s×17"),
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
        assert!(out.contains("(34m)  uke=25m×8"), "output:\n{out}");
        // A line that would be just a token repeats the row
        // above it, so it is not printed.
        assert!(
            !out.lines()
                .any(|l| l.trim() == "<77p>" || l.trim() == "~55s"),
            "output:\n{out}"
        );
        assert!(out.contains("Plan: (34m)  [789m]  <77p>"), "output:\n{out}");
    }

    #[test]
    fn plans_are_ordered_by_their_odds_across_views() {
        // The hand's plans come from several views; listing them
        // view by view put a 46% plan above a 64% one.
        let out = render_scored(
            "1112345678999m",
            4,
            1,
            Score::from_kinds(&[ScoreKind::Plans]),
        );
        let top: Vec<u32> = out
            .lines()
            .filter(|l| l.starts_with("  Plan:"))
            .filter_map(|l| {
                l.trim_end()
                    .strip_suffix('%')?
                    .rsplit(' ')
                    .next()?
                    .parse()
                    .ok()
            })
            .collect();
        assert_eq!(top.len(), 4, "{out}");
        assert!(top.windows(2).all(|w| w[0] >= w[1]), "{top:?}\n{out}");
    }

    #[test]
    fn all_views_does_not_repeat_a_row_as_a_line_of_blocks() {
        let out = render_opts("23456m345p56788s", 4, 1, true, Mode::Plan);
        assert!(!out.contains("[234m] (56m)\n"), "output:\n{out}");
        assert!(!out.contains("[345p] [567s] <88s>\n"), "output:\n{out}");
    }

    #[test]
    fn a_lone_root_tile_wears_its_target() {
        let out = render_opts("5m", 0, 1, false, Mode::Plan);
        assert!(out.starts_with("{5m}  goals 1p:1"), "output:\n{out}");
        // Shape mode commits nothing, so the tile stays bare.
        let out = render_opts("5m", 0, 1, false, Mode::Shape);
        assert!(out.starts_with("5m  goals 1p:1"), "output:\n{out}");
    }

    #[test]
    fn an_upgrade_share_always_shows_its_distance() {
        let out = render_slack("2355779s123m456p1z", 4, 1, false, Mode::Shape, 1);
        assert!(out.contains("«1p:0»"), "output:\n{out}");
        assert!(!out.contains("«1p»"), "output:\n{out}");
    }

    #[test]
    fn shape_mode_annotates_a_block_only_where_it_has_a_choice() {
        let out = render("13579m2468p11z", 3, 1);
        // Two shares (cut or a mentsu): annotated.
        assert!(out.contains("(68p)  goals cut|1m:1"), "output:\n{out}");
        // One share: a block like any other, with no goal list —
        // but unfinished, so it shows its acceptance, as a plain
        // block in the same tree does.
        assert!(out.contains("      (24p)  uke=3p×4"), "output:\n{out}");
        assert!(out.contains("      (35m)  uke=4m×4"), "output:\n{out}");
        // Finished blocks show nothing extra.
        assert!(out.contains("  <11z>\n"), "output:\n{out}");
        // A finished run's upgrade shares are noise.
        let out = render_slack("334455m2367p789s", 4, 1, false, Mode::Shape, 1);
        assert!(out.contains("  [789s]\n"), "output:\n{out}");
        assert!(out.contains("[345m] [345m]\n"), "output:\n{out}");
    }

    #[test]
    fn an_outcome_names_its_yaku_in_one_order() {
        let out = value_report(&["345m3456p678s5577z"]);
        assert!(out.contains("riichi+tanyao+pinfu"), "{out}");
        assert!(!out.contains("pinfu+tanyao"), "{out}");
    }

    #[test]
    fn the_header_counts_only_the_readings_the_list_keeps() {
        // Some plain readings are dropped as narrower than
        // another holding the same tiles; the header must not
        // count them.
        let out = plain_report(&["113557m2468p11z22z"]);
        let header: f64 = {
            let at = out.find("stands: ev=").unwrap() + 11;
            let rest = &out[at..];
            rest[..rest.find(']').unwrap()].parse().unwrap()
        };
        let rows = readings(&out);
        let total: f64 = rows.iter().map(|r| ev_of(r)).sum();
        let rounding = 0.5 * rows.len() as f64 + 1.;
        assert!(
            (total - header).abs() <= rounding,
            "rows sum to {total}, header says {header}: {out}",
        );
        // Both modes quote the same figure, even where a goal's
        // row is what drops a plain reading from the list.
        let header_of = |out: &str| {
            let at = out.find("stands: ev=").unwrap();
            out[at..at + out[at..].find(']').unwrap()].to_owned()
        };
        let plan = value_report(&["113557m2468p11z22z"]);
        let shape = shape_value_report(&["113557m2468p11z22z"]);
        assert_eq!(header_of(&plan), header_of(&shape), "{plan}\n{shape}");
    }

    #[test]
    fn a_shape_goal_heading_splits_its_outcomes() {
        let out = shape_value_report(&["2345678p11z227s3m"]);
        let pinfu = out.lines().find(|l| l.starts_with("pinfu:")).unwrap();
        assert!(pinfu.contains("%) · "), "{pinfu}\n{out}");
        assert!(pinfu.contains("ittsu"), "{pinfu}\n{out}");
    }

    #[test]
    fn a_complete_group_lists_its_namings_unpriced() {
        let out = value_report(&["2345678p11z227s3m"]);
        let lines: Vec<&str> = out.lines().collect();
        let at = lines
            .iter()
            .position(|l| l.trim() == "Group: 2345678p  2m")
            .unwrap_or_else(|| panic!("{out}"));
        let indent = |l: &str| l.len() - l.trim_start().len();
        let below: Vec<&&str> = lines[at + 1..]
            .iter()
            .take_while(|l| indent(l) > indent(lines[at]))
            .collect();
        assert!(below.len() >= 2, "{out}");
        assert!(below.iter().all(|l| !l.contains("p=")), "{out}");
    }

    #[test]
    fn a_zero_that_is_exact_carries_no_star() {
        // Two draws from home with one draw left: it cannot
        // finish, which is a verdict, not a refusal to guess.
        let out = value_report(&["2345678p11z227s3m", "--turn", "17"]);
        assert!(!out.contains("ev=0*"), "{out}");
        assert!(out.contains("ev=0 "), "{out}");
        // Further out than the odds are scored, with draws to
        // spare, is still a floor.
        let out = value_report(&["1234789m147p25s1z"]);
        assert!(out.contains("ev=0*"), "{out}");
    }
}
