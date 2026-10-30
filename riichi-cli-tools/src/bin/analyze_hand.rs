use clap::parser::ValueSource;
use clap::{CommandFactory, FromArgMatches, Parser, ValueEnum};
use riichi::algo::forms::{Form, FormReading};
use riichi::algo::plan_view::{
    Role, TreeOpts, committed_single_block, fold_interchangeable, group_holds, plain_role,
    upside_plans,
};
use riichi::algo::shanten;
use riichi::algo::structure::{
    Block, Draws, FULL_HAND, MAX_EXACT_DISTANCE, Node, Plan, ShapeStats, TileGroup, View,
    ViewStyle, analyze_hand_with_live, cell_wait_equivalent, counts_of, hand_goal,
    node_wait_equivalent, shape_distance, shape_stats_with_live, tiles_of,
};
use riichi::algo::value::{
    Goal, Goals, Options, Outcome, Outside, Policy, Price, PriceCtx, Ranked, RankedGoal, Reading,
    Row, ScoredPlan, SharePrices, Verdict, scored_plans, share_prices,
};
use riichi::algo::yaku::{Context, PlannedBlock, Yaku};
use riichi::hand::hand;
use riichi_cli_tools::format_shanten;
use riichi_cli_tools::situation::Facts;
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
                   taatsu pairing either tile, sparing the other;
                   a taatsu kept whole replaces the readings that
                   cut one of its tiles, unless the hand must
                   throw a tile before it draws and nothing else
                   is cut: then {4m} ~6m names that discard)
    5m 55m 46m     a block claiming no target: in shape mode,
                   one the plans keeping it put to different
                   targets (55m the pair in one, a mentsu seed
                   in another)
    ~46m ~5m       cut: tiles contributing nothing
    <66m>  25m159p17s2346z→6p:6
                   under --value, a chiitoitsu reading: its pairs,
                   then its singles as one cell committed to the
                   pairs they still owe — six of them pairing,
                   whichever copies arrive first, and the rest
                   going; {7z} each when it needs every one, and
                   {+pair} a pair it must find from nothing
    <11z>  19m19p19s234567z
                   under --value, a kokushi reading: its pair, and
                   the other terminals and honors it holds, one of
                   each, as one bare cell: kept toward no block
  In shape mode, which commits nothing, a bracket is the target
  every plan of the view that keeps the block agrees on, and ~
  marks a block or group every plan cuts; lone tiles a plan cannot tell
  apart are bare unless every plan cuts them all.
    (3m+24m)       under --value, a block a yaku reading has
                   pinned to one completion: the tiles held, then
                   + and the tiles still to draw. Written only
                   where the held tiles don't already name the
                   block — (13m) can only be 123m and {5m} only
                   55m. (+555z) and (+123s) are blocks from
                   nothing that the yaku names; (+run) (+set)
                   {+pair} are blocks from nothing where any
                   legal one will do, and their uke counts every
                   tile the readings they stand for would take.
                   This + is not the + that joins yaku in a
                   credit (riichi+pinfu) or shares in a goal
                   (2m+1p), and no block cell carries an arrow:
                   arrows are only a group's committed share
  shanten        a whole hand's distance — on the Tiles: line and
                 a --value reading's row — is given in standard
                 riichi terms: complete, tenpai (one tile away),
                 then N-shanten (N+1 tiles away). It is standard
                 form (4 mentsu + 1 pair) shanten; where chiitoitsu
                 or kokushi is strictly closer, the Tiles: line
                 names that too ('3-shanten; chiitoitsu: tenpai').
                 The trees are standard form only; --value also
                 prices kokushi and chiitoitsu as goals.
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
                 tile with a share) shows its uke/imp unless
                 every plan cuts it; finished blocks show
                 nothing extra.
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
                 (2355779s→2m:2). A cell holds a tile toward
                 every block its share asks for — a block is
                 never split, and no pair or mentsu is built
                 from tiles the hand lacks — unless the shape
                 has fewer tiles than its goal has blocks.
                 Lone tiles no plan could tell apart — the same
                 unseen copies, distances, acceptance and odds,
                 nothing near them that another cell wants, and
                 under --value the same worth (a dragon is not a
                 guest wind; number tiles never qualify) — are
                 one cell, written like a group cell:
                 1234567z→1p:1 is one of them pairing while the
                 rest go. Its odds and acceptance are computed
                 over all of its tiles (in a hand that must
                 discard first, its acceptance still counts the
                 one thrown), and what it pays as the rows it
                 folds, so its outcomes name each member's
                 yakuhai. It never unfolds. So an arrow always marks
                 the committed share of a cell of several tiles:
                 a group's, whose readings unfold below the row
                 (under --value, below the leading rows only),
                 or such a class's. The
                 shares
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
                 as that block's token. Every other group cell
                 unfolds into a subtree showing which reading it
                 takes and which tiles go (779s→1m:1 is (79s) ~7s
                 or (77s) ~9s) — a group cell is a block token or
                 it unfolds — and one whose subtree would hold a
                 single plan is pre-expanded: that plan's cells
                 replace the group's cell in the parent row (pass
                 --all-views to expand everything). Cut cells
                 and classes never unfold. --mode=shape omits plans and follows
                 the shapes instead: each group renders once with
                 all of its views uncommitted — the structural
                 complement to the plan tree, bracketing each
                 block by the role its view's plans agree on
                 (see above) — and each View
                 header names the shares that view serves,
                 written as in the goals list (View 2 (1p|1m:1)). Under --value it is
                 that same tree with every goal the list would
                 offer hung on the tiles that reach it: a yaku
                 restricting which tiles may be held reduces the
                 hand to a smaller one, and where that smaller
                 hand is already a group it hangs there as
                 another share those tiles can be read for
                 (goals 3m|4m:2|4m+1p+chinitsu(m):4=777, with
                 its own readings among the group's views), the
                 cut being what unlocks it. Where the reduction cuts
                 across a group instead — tanyao strikes
                 terminals from inside one — there is no group to
                 belong under and the goal heads a tree of its
                 own after the plain one. The same goals are offered
                 either way; only the showing differs. Every share
                 of the hand's own tree is priced the same way,
                 =N after the share (goals 2m=69|2m+1p:1=7|3m:2=87):
                 the ev of the readings the plan list commits that
                 group to that share with, each priced where that
                 list prices it, nested rows against the rest of
                 their row. The root's share is the hand as it
                 stands, the plan list's 'as it stands:' figure. A nested group's shares sum to the
                 readings through its view, whichever of its
                 parent's shares they serve, and only roughly in
                 ev, since a nested row's outcomes are its own; a
                 share no reading uses, or one below a group that
                 already holds its share complete, has no =N. Views
                 are never priced: a view is an uncommitted reading
  Readings (--value)
                 every goal the hand can aim at — the hand as it
                 stands is one ('as it stands:') — ranked by
                 what aiming at it is worth, each a heading over
                 its readings. A heading gives the goal's cut
                 and held blocks, its shanten, its odds (p=), its
                 ev and every way it can finish; its ev is the sum
                 of its readings, so it is the figure the list is
                 ranked on and the reader can check. A Plan row is
                 one reading: its cells, then its shanten, its
                 share of its goal's odds (p=), what it pays (ev=)
                 and the yaku, riichi and dora that make up its
                 han. Readings are ranked only within their goal:
                 they are the ways one line can resolve, taken
                 together, so a goal split many ways is not worth
                 less for it, and a heading is never compared with
                 a reading. (That is why headings came back after
                 the list was made one flat list of readings: a
                 summary row among readings outranked the rows
                 that beat it, but here every rank key is a goal
                 total.) A goal with a tree (tanyao, the flushes,
                 tsuuiisou, chinroutou, yakuhai, ittsu, sanshoku,
                 iipeiko) names the rest
                 of the hand as the one group it commits
                 (~11z  3m2345678p227s→4m+1p:4) and lists its
                 readings only when it leads the list; the first
                 reading of the first goal and of the hand as it
                 stands unfold their groups into subtrees.
  which goals   a goal with nothing worth showing is left out.
                 A goal is shown when its readings together are
                 worth at least as much as the *weakest* reading
                 of the hand as it stands at the best shanten that
                 pays anything — the line to beat is the cheapest
                 thing already on offer, not the dearest, so an
                 expensive goal several draws further out can
                 still earn its place, and a reading that cannot
                 win (an open hand with no yaku) is not on offer.
                 The bar is never under half a point, what the
                 list prints as ev=0: a goal worth less has no
                 figure to rank it by. When the hand as it stands
                 is worth that little it is one line saying why —
                 'cannot complete in N draws', 'no yaku: an open
                 hand needs one', 'not measured: more than 4
                 tiles from complete' (its ev=0* is a floor), or
                 'nothing worth a point in N draws' — and 'not
                 shown' below it names the goals left out for the
                 same reasons; its shape is still the plain tree's
                 (without --value). A reading that owes more tiles
                 than there are draws left (--turn) cannot finish,
                 held blocks included, and is dropped; a goal
                 asked for says 'cannot finish in N draws' instead
                 of p= and ev=. It
                 is dropped when the hand already lands it for
                 certain on a reading above, or when a yaku that
                 supersedes it is no further off. A reading is
                 dropped when another keeps the same tiles, is
                 no further away, and accepts every tile it does:
                 it is dominated (at tenpai, you cannot narrow
                 your own wait to chase a yaku — passing the tile
                 is furiten). Within one goal its share passes to
                 the dominating reading, whose outcomes then name
                 what it paid, and between goals it is simply
                 dropped. The same tiles at the same distance
                 with the same wait is one reading, listed once,
                 under the hand as it stands if it is one of its
                 readings. Of a family like the
                 seven sanshoku, the members at the closest
                 distance are priced and the one worth most is
                 shown. --yaku overrides all of it but the last
                 rule: a goal asked for is always shown, its
                 narrower readings too. Chanta, junchan,
                 pinfu and toitoi have no plan tree — they
                 constrain which blocks may be built rather than
                 which tiles may be held, so the ordinary
                 decomposition would plan blocks they forbid —
                 and their readings are enumerated from their
                 legal blocks instead. Ittsu and the sanshoku
                 pair do have a tree: they forbid nothing and
                 instead demand particular blocks, which are
                 held out of the tree and shown in front of it
                 the way a yakuhai triplet is. Kokushi and
                 chiitoitsu are goals of a closed full hand read
                 toward 4 mentsu + 1 pair: they have no blocks to
                 plan, so each is one reading, which is its
                 heading (in shape mode, after the tree), and
                 their odds are measured at any distance, never
                 ev=0*. Chiitoitsu, like every reading, holds
                 thirteen tiles, so each pair it finds costs it a
                 single, and it is
                 credited tanyao, the flushes, honroutou and
                 tsuuiisou only where they cost it no extra draw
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
  ev=N           a reading's p= times what it pays. p= is a
                 share of its goal, not the odds of the line: the
                 goal's own odds of arriving (one whole-hand
                 figure, the heading's p=) divided between every
                 reading of the goal that was found, by their
                 relative completion. So readings compare within
                 a goal, and a goal's readings sum to its heading
                 — those listed plus '… and N more readings', the
                 line that closes a goal listing fewer than it
                 kept (a block-constrained yaku lists its eight
                 widest). That line is not a reading and is not
                 ranked. 'readings incomplete' marks a goal whose
                 search stopped short of every reading it has, so
                 its shares divide what was found. --all-views and
                 --slack change which plans the hand as it stands
                 has, and with them its shares.
                 The odds count your own draws only: no ron, and
                 nobody else wins first, which flatters a distant
                 yakuman most. Every reading holds thirteen tiles,
                 as a plan's % does, so one keeping spare tiles (a
                 class of honours waiting to pair) pays for them as
                 the hand fills where one cutting them does not: a
                 goal that throws such tiles away can be shown, and
                 lead, where the hand as it stands keeps them.
                 Prices are a ron at 30 fu (chiitoitsu at its
                 25), the dealer's when --seat is E (the header
                 says 'dealer ron'), and all but one kind are
                 floors: no --dora means no
                 indicated dora; a red five (0m 0p 0s) is a han
                 where a reading keeps it ('1 aka'), and never
                 where it is still to be drawn — a reading that
                 cuts a five cuts a plain one first, and tokens
                 show the red in the cells that keep it; fu above
                 30 is not counted, which understates triplet
                 hands most, since concealed triplets carry fu;
                 menzen tsumo, ippatsu, ura
                 dora, double riichi and the situational yaku
                 (haitei, houtei, rinshan, chankan) are not
                 counted; every yakuman but suuankou, kokushi,
                 tsuuiisou and chinroutou is not modelled, and
                 each of those is a single yakuman (kokushi's
                 thirteen-sided wait included; two at once pay
                 one); nor are sankantsu or shousangen; sanankou
                 and suuankou count only triplets already
                 complete in hand, since under ron a triplet the
                 winning tile completes is open (exact one tile
                 from home, a floor further out); calls are not
                 modelled so an open hand's odds are the closed
                 ones. The one that may overstate: pinfu needs a
                 two-sided wait, which is checked one tile from
                 home, but further out pinfu is credited on its
                 blocks alone. 'ev=0*' is a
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
                 share; N counts their unseen copies: four, less
                 those in the hand, the --dora indicators and the
                 --visible tiles, or as many as --pool holds. Every
                 mode draws from that wall. 'uke=-' means no tile
                 does, as for a complete shape
  ≈N (--score)   how likely a cell is to reach its share in the
                 draws left, as the width of a one-draw-away wait
                 with the same odds: a cell needing a tile with
                 four unseen copies reads ≈4.0, so the scale is the
                 familiar four-tile kanchan and eight-tile
                 ryanmen. Cells one draw from their share are
                 skipped, since their number only restates their
                 live-copy count — 'all' shows them anyway — as
                 are cells that cannot complete at all; '≈<0.1'
                 is a cell that can, but barely. The hand's own
                 figure, in its root group's goals, holds it to
                 thirteen tiles as a plan's % does; a cell's never
                 meets that limit, a cell not being the hand
  % (--score)    the trailing % on a plan row is the chance the
                 hand completes by this plan in the draws left,
                 quoted against the best plan's in the same group.
                 The play is every tile that helps kept at once,
                 in a hand that holds thirteen tiles (a shorter
                 one, its own size): once its cut tiles are gone,
                 each tile it keeps but the last puts out a spare
                 — a tile one of its cells can do without,
                 whichever costs least. So a plan keeping spare
                 tiles inside its cells — a group read for fewer
                 blocks than its tiles, a class of honours waiting
                 to pair — pays for them as the hand fills, where
                 one that cuts them throws them for nothing. A
                 nested plan is scored as the hand it completes,
                 with every other cell of the rows above it and the
                 blocks a goal holds back, so the plans of a group
                 compare chances of the whole hand; where the hand
                 cannot complete whatever the group does (a cell
                 outside it more than four tiles from its share),
                 on its own cells. The chance is exact for that
                 play, with its cells sharing the draws and a tile
                 two cells want going to the one better off for it
                 (which knows a little more than a player could: at
                 most ~1.5% high). At
                 6-shanten or worse the hand is not held to
                 thirteen tiles, the question growing too large to
                 ask, so there a plan keeping spare tiles reads
                 high. No tile is held for later, so cells several
                 tiles out read low. A plan needing more tiles
                 than there are draws left cannot complete and
                 reads '—' (its subtree quotes nothing), and on
                 turn 18, or with an empty --pool, there being no
                 draws to make, the header says so in place of
                 every score. 'split'
                 divides by the group's total instead, so the
                 column shares 100% out across its exact plans;
                 that reads the concentration of the field, but
                 is not a probability, since the plans overlap
                 (several complete on the same draws) and the set
                 is only the plans on show, so the numbers move as
                 view and slack options change what is listed.
                 'cumulative' multiplies each row through the
                 plans it is nested under, so a nested row is
                 quoted against the hand rather than against its
                 siblings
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
                 and most worse ones); the header says which. No
                 search goes past the draws left on --turn or the
                 tiles --pool holds: with fewer than any win
                 needs, every row reads no win, and says why.
                 --branches lists each top discard's first draws:
                 the cut that follows (tsumogiri when it is the
                 draw), the hand it leaves with its uke, and that
                 line's part of the row's win and EV. Self-draw
                 only: no calls, ron, riichi or opponents
  modes          every mode reads the same hand, winds, dora,
                 wall (--visible, --pool) and draws left (--turn).
                 The models differ: the plan tree and --value
                 count every draw left (or every tile --pool
                 holds, if fewer), where --fractal searches at
                 most 6 of them (usually 2 or 3); --value quotes a
                 ron and
                 credits riichi, --fractal pays a tsumo at its
                 exact fu and credits menzen tsumo; --value counts
                 only the red fives the hand holds, --fractal the
                 ones it draws too; and --value prices the plan a
                 reading commits to, where --fractal plays every
                 draw as well as it can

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

    /// Value the hand as one you intend to open. Costs the
    /// riichi han the closed assumption grants, and scores the
    /// flushes one lower. Does not yet change completion odds —
    /// calls are not modelled
    #[arg(long)]
    open: bool,

    /// Rank the hand's readings by what they are worth rather
    /// than by speed alone: one list of every way to read the
    /// hand, priced by the yaku it lands. Off by default, which
    /// ranks on speed and shows the hand's own plan tree; never
    /// available for a hand shorter than 13 tiles, which has no
    /// value to speak of, nor on turn 18, with no draws left to
    /// price. A red five (0m/0p/0s) held is a han on every
    /// reading that keeps it; one still to be drawn is not
    /// counted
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
    /// Slack can also regroup the hand: tiles a slower reading
    /// ties together become one group, so exact plans may sit
    /// deeper than without it. 0 (the default) restores
    /// exact-only output; at most 1
    #[arg(long, default_value_t = 0, value_parser = clap::value_parser!(u8).range(0..=1))]
    slack: u8,

    #[command(flatten)]
    facts: Facts,

    #[command(flatten)]
    fractal: riichi_cli_tools::discard_ev::Options,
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

    /// What is shown with `draws` draws to make, and the header's
    /// note in place of it: with none there are no odds to
    /// compare — every reading's are zero — and one note says
    /// why (`no_draws`) rather than a column of them, or than
    /// the prices `value` asked for.
    fn for_draws(self, draws: u8, value: bool, no_draws: &str) -> (Self, String) {
        if draws == 0 && (value || self != Self::default()) {
            (Self::default(), format!("  — {no_draws}: no odds to show"))
        } else {
            (self, String::new())
        }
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

/// The context line above the readings: what was assumed about
/// the hand, and what the analysis is blind to. The wall is named
/// on the `Tiles:` line, so only what prices a reading is here.
fn reading_header(args: &Args, goals: &Goals, style: ColorStyle, floored: bool) -> String {
    let mut context = vec![
        if args.open { "open" } else { "closed, riichi" }.to_owned(),
        if goals.ctx.dealer() {
            "dealer ron"
        } else {
            "ron"
        }
        .to_owned(),
    ];
    context.extend(args.facts.context());
    let note = |text: &str| {
        if text.is_empty() {
            String::new()
        } else {
            style.neutral(text)
        }
    };
    format!(
        "Readings ({}), best expected value first{}{}{}",
        context.join(", "),
        note(&args.facts.blind_winds()),
        // Value counts only the reds the hand holds, so without
        // dora those are all it prices.
        if args.facts.dora.is_none() && goals.red_held != [0; 3] {
            note("  [no dora indicators given: priced with held red fives only]")
        } else {
            note(args.facts.blind_dora())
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

/// A goal's heading in the reading list: its name, what it
/// throws away and holds back, how far off it is, and what aiming
/// at it is worth — its readings together, so the heading is the
/// figure the list is ranked on and its readings below sum to it.
///
/// A goal with a tree also names the rest of the hand as the one
/// group cell it commits, with that group's acceptance, since a
/// tree goal's readings are listed only when it leads the list.
fn goal_heading(ranked: &RankedGoal, ctx: Context, opts: RenderOpts) -> String {
    let style = opts.color;
    let (goal, price) = (ranked.goal, &ranked.price);
    let name = goal
        .yaku
        .map_or_else(|| "as it stands".to_owned(), Yaku::name);
    aka::begin_line_cutting(&counts_of(&goal.cut));
    let mut lead = reading_lead(goal, opts);
    if let (Some(_), Some(root), Some(entry)) = (goal.yaku, goal.root.as_ref(), ranked.plans) {
        let share = root.goals.first().copied().unwrap_or((0, 0));
        let (acc, count) = entry
            .price
            .acceptance(&root.stats.acceptance, root.stats.acceptance_count);
        let _ = write!(
            lead,
            "{}→{}  {}  ",
            token_tiles(&root.tiles, false),
            format_share(
                share,
                shape_distance(&counts_of(&root.tiles), share.0, share.1)
            ),
            format_acceptance("uke", &acc, count, style),
        );
    }
    let outcomes = if let Some(verdict) = ranked.verdict {
        verdict_clause(verdict, opts.tree.draws.horizon, true)
    } else if ranked.readings.is_empty() && ranked.truncated.is_none() {
        "every reading is another goal's, listed there".to_owned()
    } else {
        describe_outcomes(price, ctx)
    };
    format!(
        "{} {}{}  {}{}{}",
        style.emphasis(format!("{name}:")),
        lead,
        odds_cells(goal.distance.into(), price, goal.forced, opts),
        style.neutral(outcomes),
        style.neutral(asked_for(goal)),
        style.neutral(incomplete_note(ranked)),
    )
}

/// Why a goal is worth less than a point, as the line that says
/// so instead of its readings; `full` adds why a floor is one.
fn verdict_clause(verdict: Verdict, horizon: u8, full: bool) -> String {
    let draws = if horizon == 1 { "draw" } else { "draws" };
    match verdict {
        Verdict::CannotComplete => format!("cannot complete in {horizon} {draws}"),
        Verdict::NoYaku if full => "no yaku: an open hand needs one".to_owned(),
        Verdict::NoYaku => "no yaku".to_owned(),
        Verdict::NotMeasured if full => {
            format!("not measured: more than {MAX_EXACT_DISTANCE} tiles from complete")
        }
        Verdict::NotMeasured => "not measured".to_owned(),
        Verdict::UnderAPoint => format!("nothing worth a point in {horizon} {draws}"),
    }
}

/// The goals left out for being worth less than a point, named
/// under the hand as it stands when it is too: the reader sees
/// what was weighed, and why each is not on the list.
fn dropped_row(ranked: &Ranked, opts: RenderOpts) -> Option<String> {
    if ranked.dropped.is_empty() {
        return None;
    }
    let horizon = opts.tree.draws.horizon;
    let order = [
        Verdict::NotMeasured,
        Verdict::CannotComplete,
        Verdict::NoYaku,
        Verdict::UnderAPoint,
    ];
    let parts: Vec<String> = order
        .iter()
        .filter_map(|&verdict| {
            let names: Vec<String> = ranked
                .dropped
                .iter()
                .filter(|(_, v)| *v == verdict)
                .filter_map(|(goal, _)| goal.yaku.map(Yaku::name))
                .collect();
            (!names.is_empty()).then(|| {
                format!(
                    "{}: {}",
                    verdict_clause(verdict, horizon, false),
                    names.join(", ")
                )
            })
        })
        .collect();
    Some(format!(
        "{DETAIL_LINE_INDENT}{}",
        opts.color
            .neutral(format!("not shown — {}", parts.join(" · ")))
    ))
}

/// The hand as it stands, when it is worth less than a point: its
/// heading, saying why, and the goals left out for the same
/// reason. Its readings are not listed; the tree still shows the
/// shape.
fn render_verdict(
    out: &mut String,
    ranked: &Ranked,
    plain: &RankedGoal,
    ctx: Context,
    opts: RenderOpts,
) {
    let _ = writeln!(out, "{}", goal_heading(plain, ctx, opts));
    if let Some(row) = dropped_row(ranked, opts) {
        let _ = writeln!(out, "{row}");
    }
}

/// A reading's or goal's shanten, odds and ev — or, for one asked
/// for that cannot finish in the draws left, its shanten and that
/// fact: its odds are not small, they are none.
fn odds_cells(distance: u16, price: &Price, forced: bool, opts: RenderOpts) -> String {
    let style = opts.color;
    let horizon = opts.tree.draws.horizon;
    if forced && distance > u16::from(horizon) {
        let draws = if horizon == 1 { "draw" } else { "draws" };
        return style.neutral(format!(
            "{}  cannot finish in {horizon} {draws}",
            format_shanten(distance)
        ));
    }
    format!(
        "{}  {}",
        style.neutral(format!(
            "{}  p={:.1}%",
            format_shanten(distance),
            price.odds * 100.
        )),
        style.emphasis(format_ev(price)),
    )
}

/// The note a goal wears when the search for its readings
/// stopped short: its readings divide the odds of the ones found.
fn incomplete_note(ranked: &RankedGoal) -> &'static str {
    if ranked.incomplete {
        "  (readings incomplete: p= is a share of those found)"
    } else {
        ""
    }
}

/// The line that closes a goal's readings when it lists fewer
/// than it kept: how many, and their odds and ev together, so the
/// heading is still the sum of what is on screen. It is not a
/// reading — no cells, no outcomes — and is never ranked.
fn truncation_row(ranked: &RankedGoal, opts: RenderOpts) -> Option<String> {
    let cut = ranked.truncated.as_ref()?;
    let noun = if cut.hidden.len() == 1 {
        "reading"
    } else {
        "readings"
    };
    Some(format!(
        "{DETAIL_LINE_INDENT}{}",
        opts.color.neutral(format!(
            "… and {} more {noun}  p={:.1}%  {}",
            cut.hidden.len(),
            cut.price.odds * 100.,
            format_ev(&cut.price)
        ))
    ))
}

/// One reading's row: its blocks, what it still wants, and what
/// it pays.
fn blocks_row(row: &Reading, ctx: Context, opts: RenderOpts) -> String {
    let style = opts.color;
    let Reading::Blocks { reading, .. } = row else {
        unreachable!("a blocks row is a block-constrained reading")
    };
    let arrangement = reading.merged[0];
    let price = row.price();
    let mut kept = [0_u8; 34];
    for block in &arrangement.blocks {
        for (k, h) in kept.iter_mut().zip(block.held.iter()) {
            *k += h;
        }
    }
    aka::begin_line(aka::fives(&kept));
    let mut cells: Vec<String> = arrangement
        .blocks
        .iter()
        .map(|block| {
            // The merged readings agree on what each cell holds
            // and what it is for, though not on where a cell
            // holding nothing sorts, so a cell is found in each
            // by those rather than by position.
            let wants: Vec<[u8; 34]> = reading
                .merged
                .iter()
                .flat_map(|a| &a.blocks)
                .filter(|b| b.held == block.held && b.share == block.share)
                .map(|b| b.want)
                .collect();
            block_cell(block, &wants)
        })
        .collect();
    let cut = tiles_of(&arrangement.cut);
    if !cut.is_empty() {
        cells.push(style.neutral(format!("~{}", token_tiles(&cut, true))));
    }
    let (tiles, count) = row.acceptance();
    format!(
        "{DETAIL_LINE_INDENT}{} {}  {}  {}  {}",
        style.neutral("Plan:"),
        cells.join("  "),
        format_acceptance("uke", &tiles, count, style),
        odds_cells(row.distance(), price, row.goal().forced, opts),
        style.neutral(describe_outcomes(price, ctx)),
    )
}

/// The mark a `--yaku` row wears. The list is otherwise the
/// tool's own judgement of what is worth showing, and a row it
/// was told to print is not that.
fn asked_for(goal: &Goal) -> &'static str {
    if goal.forced { "  (asked for)" } else { "" }
}

/// One block of an arrangement, or one a goal holds back, as a
/// plan cell: its held tiles, then `+` and the tiles it still has
/// to draw.
///
/// `wants` is the block every reading this cell stands for
/// completes it to. Where they agree the block is pinned, and the
/// tiles to draw are written out — unless the held tiles already
/// imply them, as `(13m)` can only be 123m and `{5m}` only 55m,
/// in which case the cell reads as the same block does in any
/// other row. Where they disagree there is no one completion to
/// name: a cell holding tiles reads as those tiles, and one
/// holding none reads as the kind of block any of them would be —
/// `(+run)`, `(+set)`, `{+pair}`. So `(3m+24m)` holds a 3m and
/// wants 2m and 4m, `(+555z)` is a triplet of haku from nothing,
/// and no block cell carries an arrow: arrows are for a group's
/// committed share.
fn block_cell(block: &PlannedBlock, wants: &[[u8; 34]]) -> String {
    let held = block.held_tiles();
    if block.need() == 0 {
        return Block::from_tiles(&held).map_or_else(
            || token_tiles(&held, false),
            |b| format_block_token(&b, Some(block.share)),
        );
    }
    let pinned = wants.iter().all(|w| *w == block.want);
    // The tiles still to draw are plain whatever they turn out to
    // be; only what is held can be red.
    let body = if pinned && (held.is_empty() || !implied(&held, block.share)) {
        let mut draw = block.want;
        for (d, h) in draw.iter_mut().zip(block.held.iter()) {
            *d -= h;
        }
        let held = if held.is_empty() {
            String::new()
        } else {
            token_tiles(&held, false)
        };
        format!("{held}+{}", format_tiles(&tiles_of(&draw)))
    } else if held.is_empty() {
        let kind = |w: &[u8; 34]| {
            if block.share == (0, 1) {
                "pair"
            } else if w.contains(&3) {
                "set"
            } else {
                "run"
            }
        };
        let first = kind(&block.want);
        let word = if wants.iter().all(|w| kind(w) == first) {
            first
        } else {
            "mentsu"
        };
        format!("+{word}")
    } else {
        token_tiles(&held, false)
    };
    if block.share == (0, 1) {
        format!("{{{body}}}")
    } else {
        format!("({body})")
    }
}

/// Whether held tiles name the block they are growing into by
/// themselves: exactly one block of the role `share` gives them
/// contains them. `13m` toward a mentsu can only be 123m, and
/// `5m` toward a pair only 55m; `23m` might be 123m or 234m, and
/// a lone `3p` toward a mentsu a triplet or any of three runs.
fn implied(held: &[u8], share: (u8, u8)) -> bool {
    let counts = counts_of(held);
    let mut blocks: Vec<[u8; 34]> = Vec::new();
    for tile in 0..34_usize {
        let mut block = [0_u8; 34];
        if share == (0, 1) {
            block[tile] = 2;
            blocks.push(block);
            continue;
        }
        block[tile] = 3;
        blocks.push(block);
        if tile < 27 && tile % 9 <= 6 {
            let mut run = [0_u8; 34];
            for t in &mut run[tile..tile + 3] {
                *t = 1;
            }
            blocks.push(run);
        }
    }
    blocks
        .iter()
        .filter(|b| b.iter().zip(counts.iter()).all(|(want, have)| want >= have))
        .count()
        == 1
}

/// What the shape tree hangs on its groups under `--value`: the
/// yaku goals that read a group's tiles, and what each of its own
/// shares is worth.
struct Attached<'a> {
    goals: &'a [ShapeGoal<'a>],
    shares: Option<&'a SharePrices>,
}

impl Attached<'_> {
    const NONE: Attached<'static> = Attached {
        goals: &[],
        shares: None,
    };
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
    goal: &'a Goal,
    /// The tiles this goal's own tree reads, which is how it
    /// finds the group it belongs under.
    tiles: Vec<u8>,
    /// Its readings, where its constraint is on block shape and
    /// there is no tree to show instead.
    readings: &'a [Reading<'a>],
    /// The line closing those readings, if it lists fewer than it
    /// kept.
    truncation: Option<String>,
    header: String,
    /// What its readings are credited against.
    ctx: Context,
    /// What aiming at it is worth: its readings together, which
    /// is the figure to compare one goal with another on.
    ev: f64,
    /// Whether that is a floor rather than a measurement.
    floored: bool,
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
        let ev = if self.floored {
            format!("={:.0}*", self.ev)
        } else {
            format!("={:.0}", self.ev)
        };
        opts.color.emphasis(format!(
            "{}+{name}:{}{ev}",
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
            render_group(
                out,
                root,
                indent_level + 1,
                opts,
                None,
                None,
                None,
                &NO_OUTSIDE,
                &Attached::NONE,
            );
        } else {
            let views = with_roles(&opts.tree.goal_views(root), &root.goals, opts);
            render_views(out, root, &views, indent_level, opts, &Attached::NONE);
        }
        return;
    }
    // A block-constrained yaku has no shapes to break down: its
    // legal blocks are a fixed list, so its readings are already
    // enumerated and there is nothing under them.
    let body = DETAIL_LINE_INDENT.repeat(indent_level + 1);
    for reading in sub.readings {
        let row = blocks_row(reading, sub.ctx, opts);
        let _ = writeln!(out, "{body}{}", row.trim_start());
    }
    if let Some(row) = &sub.truncation {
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
fn shape_goal_header(ranked: &RankedGoal, ctx: Context, opts: RenderOpts) -> String {
    let (goal, price) = (ranked.goal, &ranked.price);
    let style = opts.color;
    let name = goal.yaku.map_or_else(|| "plain".to_owned(), Yaku::name);
    aka::begin_line_cutting(&counts_of(&goal.cut));
    let mut lead = reading_lead(goal, opts);
    // The share it asks these tiles for. A goal hanging under a
    // group is exactly another way to read that group, and the
    // share is what says which way.
    if let Some(root) = goal.root.as_ref() {
        let counts = counts_of(&root.tiles);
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
    format!(
        "{} {}{}  {}{}{}",
        style.emphasis(format!("{name}:")),
        lead,
        odds_cells(goal.distance.into(), price, goal.forced, opts),
        style.neutral(describe_outcomes(price, ctx)),
        style.neutral(asked_for(goal)),
        style.neutral(incomplete_note(ranked)),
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
fn render_shape_readings(out: &mut String, goals: &Goals, args: &Args, opts: RenderOpts) {
    let valued = goals.value();
    let ranked = valued.ranked(&Policy::default());
    let subs: Vec<ShapeGoal> = ranked
        .goals
        .iter()
        .filter(|r| r.goal.yaku.is_some())
        .map(|r| ShapeGoal {
            goal: r.goal,
            tiles: r
                .goal
                .root
                .as_ref()
                .map(|root| root.tiles.clone())
                .unwrap_or_default(),
            readings: if r.plans.is_some() || r.goal.form.is_some() {
                &[]
            } else {
                &r.readings
            },
            truncation: r.plans.is_none().then(|| truncation_row(r, opts)).flatten(),
            header: shape_goal_header(r, goals.ctx, opts),
            ctx: goals.ctx,
            ev: r.ev(),
            floored: r.price.floored,
        })
        .collect();
    // The header quotes the figure the plan list's readings of
    // the hand add up to, so the two modes quote one header.
    let floored = ranked.goals.iter().any(|g| g.price.floored);
    let _ = writeln!(out, "{}", reading_header(args, goals, opts.color, floored));
    let Some(plain) = valued.plain() else { return };
    let root = plain.goal.root.as_ref().expect("a scored goal has a tree");
    // A goal whose tiles are nobody's group has no group to
    // hang under, so it follows the tree instead of sitting
    // inside it.
    let (attached, free): (Vec<ShapeGoal>, Vec<ShapeGoal>) = subs
        .into_iter()
        .partition(|sub| !sub.tiles.is_empty() && group_holds(root, &sub.tiles));
    let shares = ranked.plain().map(share_prices).unwrap_or_default();
    render_group(
        out,
        root,
        0,
        opts,
        None,
        None,
        None,
        &NO_OUTSIDE,
        &Attached {
            goals: &attached,
            shares: Some(&shares),
        },
    );
    if let Some(plain) = ranked.plain().filter(|g| g.verdict.is_some()) {
        render_verdict(out, &ranked, plain, goals.ctx, opts);
    }
    for sub in &free {
        render_shape_goal(out, sub, 0, opts, true);
    }
}

/// The reading list: every goal it offers, best total first —
/// the hand as it stands among them — each a heading over its
/// readings.
///
/// Goals are what is ranked, because a goal's readings are not
/// rival lines: they are the ways one line can resolve, pursued
/// together, so the choice is between goals ("stay put for 659,
/// or rebuild for tanyao at 416"), and a goal split many ways is
/// not thereby worth less. Readings are ranked only within their
/// goal, where every one is a share of the same odds.
///
/// Two goals unfold their trees: the first, and the hand as it
/// stands. A goal with a tree is otherwise its heading alone,
/// which names its cut and the group it commits; the readings of
/// the hand as it stands and of the block-constrained yaku, which
/// have no tree to fold, are always listed.
fn render_readings(out: &mut String, goals: &Goals, args: &Args, opts: RenderOpts) {
    let valued = goals.value();
    let ranked = valued.ranked(&Policy::default());
    // A floored reading wears a star saying why it sorts last.
    let floored = ranked.goals.iter().any(|g| g.price.floored);
    let _ = writeln!(out, "{}", reading_header(args, goals, opts.color, floored));
    for (rank, g) in ranked.goals.iter().enumerate() {
        let opts = RenderOpts {
            tree: g.plans.map_or(opts.tree, |entry| entry.tree),
            ..opts
        };
        if g.verdict.is_some() {
            render_verdict(out, &ranked, g, goals.ctx, opts);
            continue;
        }
        let _ = writeln!(out, "{}", goal_heading(g, goals.ctx, opts));
        let unfolds = rank == 0 || g.goal.yaku.is_none();
        // A form's one reading is its heading.
        if (g.plans.is_some() && !unfolds) || g.goal.form.is_some() {
            continue;
        }
        for (at, reading) in g.readings.iter().enumerate() {
            match reading {
                Reading::Plan {
                    goal,
                    entry,
                    nodes,
                    plan,
                    price,
                } => render_plan_row(
                    out,
                    nodes,
                    plan,
                    &[plan.goal],
                    1,
                    opts,
                    RowExtras {
                        ratio: None,
                        price: Some(price),
                        lead: Some(goal),
                        ctx: Some(&entry.price),
                        outside: &entry.outside,
                        forced: goal.forced,
                        subtrees: at == 0,
                        out_of_reach: false,
                    },
                ),
                Reading::Blocks { .. } => {
                    let _ = writeln!(out, "{}", blocks_row(reading, goals.ctx, opts));
                }
                Reading::Form { .. } => unreachable!("a form's reading is its heading"),
            }
        }
        if let Some(row) = truncation_row(g, opts) {
            let _ = writeln!(out, "{row}");
        }
        if g.goal.yaku.is_some() {
            continue;
        }
        // Upside last, and only for the hand as it stands. A
        // slack plan is not a reading competing for the top of
        // the list — it is a draw the readings above it all miss,
        // and what it would turn the hand into. It carries no
        // price for the same reason: it is not a hand you can
        // have yet.
        if let Some(entry) = g.plans {
            for (vi, plan) in upside_plans(&entry.per_view) {
                render_plan_row(
                    out,
                    &entry.views[vi].nodes,
                    plan,
                    &[plan.goal],
                    1,
                    opts,
                    RowExtras::none(),
                );
            }
        }
    }
}

/// The cells a restricted reading carries in front of its
/// tree's own: the tiles it discards, and the block it holds
/// back.
fn reading_lead(goal: &Goal, opts: RenderOpts) -> String {
    let mut lead = String::new();
    if !goal.cut.is_empty() {
        let _ = write!(
            lead,
            "{}  ",
            opts.color
                .neutral(format!("~{}", token_tiles(&goal.cut, true)))
        );
    }
    // The blocks the goal holds out of its tree, each said the
    // way an arrangement says one: what it holds, what it wants,
    // and what it still owes.
    for block in &goal.committed {
        let _ = write!(lead, "{}  ", block_cell(block, &[block.want]));
    }
    if let Some(form) = &goal.form {
        let count = form.acceptance.iter().map(|&t| goal.live[t as usize]).sum();
        let _ = write!(
            lead,
            "{}  {}  ",
            form_cells(form),
            format_acceptance("uke", &form.acceptance, count, opts.color)
        );
    }
    lead
}

/// What a kokushi or chiitoitsu reading keeps, as cells.
///
/// Chiitoitsu's pairs are pairs, `<55m>`, and its singles are
/// one cell committed to the pairs they still owe, the way a
/// group cell is: `25m159p17s2346z→6p:6` is six of them pairing,
/// whichever copies arrive first, and the rest going. When it
/// needs every one of them they are each a single pairing up,
/// `{7z}`, and a pair it must find from nothing is `{+pair}`.
/// Kokushi's pair is `<11z>`, and the terminals and honors it
/// holds beside it, one of each, are one bare cell: tiles kept
/// toward no block.
fn form_cells(form: &FormReading) -> String {
    let pair = |t: u8| format!("<{}>", token_tiles(&[t, t], false));
    let mut cells: Vec<String> = form.pairs.iter().map(|&t| pair(t)).collect();
    match form.form {
        Form::Kokushi => {
            if !form.singles.is_empty() {
                cells.push(token_tiles(&form.singles, false));
            }
        }
        Form::Chiitoitsu => {
            let all = usize::from(form.pairing) == form.singles.len() && !form.throws_single;
            if all {
                cells.extend(
                    form.singles
                        .iter()
                        .map(|&t| format!("{{{}}}", token_tiles(&[t], false))),
                );
            } else if !form.singles.is_empty() {
                let share = (0, form.pairing);
                cells.push(format!(
                    "{}→{}",
                    token_tiles(&form.singles, false),
                    format_share(share, form.pairing)
                ));
            }
            cells.extend((0..form.fresh).map(|_| "{+pair}".to_owned()));
        }
    }
    cells.join("  ")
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
        // The plan tree's flags have nothing to act on here.
        let ignored = given_flags(
            &matches,
            &[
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
                 the plan tree",
                ignored.join(", ")
            );
        }
        match riichi_cli_tools::discard_ev::run(&args.hand, &args.fractal, &args.facts) {
            Ok(report) => print!("{report}"),
            Err(error) => fail(&error),
        }
        return;
    }

    let tehai =
        hand(&args.hand).unwrap_or_else(|e| fail(&format!("invalid hand {:?}: {e}", args.hand)));
    let count: u8 = tehai.iter().sum();
    let (mg, pg) = hand_goal(&tehai, args.mg, args.pg).unwrap_or_else(|e| fail(&e.to_string()));
    let situation = args
        .facts
        .situation(&args.hand)
        .unwrap_or_else(|e| fail(&e));
    aka::hold(situation.red_held(), aka::fives(&tehai));

    let style = if args.flat {
        ViewStyle::Flat
    } else {
        ViewStyle::Refined
    };
    let slack = args.slack;
    let draws = situation.draws();
    // Value only means anything for a hand that could win.
    // A fragment has no yaku to reach and no points to name, so
    // it is ranked on speed alone whatever the value flags say.
    // Nor with no draws left: there are no odds to price, and
    // the hand's tree says so.
    let partial = count < FULL_HAND;
    let priced = args.value && !partial && draws.horizon > 0;
    let (score, no_draws) = Score::for_draws(
        if args.no_score {
            Score::default()
        } else {
            Score::from_kinds(&args.score)
        },
        draws.horizon,
        args.value,
        args.facts.no_draws(&situation),
    );
    // A priced hand's tree is its plain goal's, and its tree
    // options the goals'.
    let goals = priced.then(|| {
        Goals::new(
            &situation,
            mg,
            pg,
            &value_options(&args, style),
            args.all_views,
            slack,
        )
        .unwrap_or_else(|e| fail(&e.to_string()))
    });
    let opts = RenderOpts {
        tree: goals
            .as_ref()
            .map_or_else(|| TreeOpts::new(draws, args.all_views, slack), |g| g.tree),
        color: ColorStyle::detect(),
        mode: args.mode,
        score,
        inherited: 1.,
    };
    let plain_tree;
    let root = match &goals {
        Some(goals) => goals
            .plain()
            .root
            .as_ref()
            .expect("the plain goal has a tree"),
        None => {
            plain_tree = hand_tree(&tehai, (mg, pg), style, slack, draws);
            &plain_tree
        }
    };
    let mut out = String::new();
    let _ = writeln!(out, "Analyzing: {}", args.hand);
    let _ = writeln!(
        out,
        "Tiles: {}  Goal: {} mentsu + {} pair  ({}{}){}{}",
        count,
        mg,
        pg,
        format_shanten(root.stats.distance.into()),
        irregular_note(&tehai, count, (mg, pg), root.stats.distance),
        args.facts
            .wall(&situation)
            .map_or_else(String::new, |wall| format!("  {wall}")),
        no_draws
    );
    // The dora indicators are out of the wall whatever is asked,
    // and the line above says so; the rest only price.
    if !priced {
        let ignored: Vec<&str> = [
            ("--open", args.open),
            ("--seat", args.facts.seat.is_some()),
            ("--round", args.facts.round.is_some()),
            ("--yaku", !args.yaku.is_empty()),
        ]
        .into_iter()
        .filter_map(|(flag, given)| given.then_some(flag))
        .collect();
        if !ignored.is_empty() {
            let why = if partial {
                format!("{count} tiles is short of a full hand, which is what --value prices")
            } else if args.value {
                format!(
                    "with {} there is nothing for --value to price",
                    args.facts.no_draws(&situation)
                )
            } else {
                "pass --value to rank the hand's readings by what they are worth".to_owned()
            };
            eprintln!("Note: {} ignored: {why}", ignored.join(", "));
        }
    }
    let Some(goals) = goals else {
        render_group(
            &mut out,
            root,
            0,
            opts,
            None,
            None,
            None,
            &NO_OUTSIDE,
            &Attached::NONE,
        );
        print!("{out}");
        return;
    };
    if opts.mode == Mode::Shape {
        render_shape_readings(&mut out, &goals, &args, opts);
    } else {
        render_readings(&mut out, &goals, &args, opts);
    }
    print!("{out}");
}

/// The hand's tree as it is rendered unpriced: its
/// interchangeable lone tiles folded into one cell each, by
/// speed alone. A priced hand's is its plain goal's (see
/// [`Goals::new`]), folded by what the tiles are worth.
fn hand_tree(
    tehai: &[u8; 34],
    (mg, pg): (u8, u8),
    style: ViewStyle,
    slack: u8,
    draws: Draws,
) -> TileGroup {
    let root = analyze_hand_with_live(tehai, mg, pg, style, slack, &draws.live);
    fold_interchangeable(&root, draws, &plain_role)
}

/// What `--value` is asked about the hand, from the command line.
fn value_options(args: &Args, view_style: ViewStyle) -> Options {
    Options {
        closed: !args.open,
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

/// The yaku, riichi and dora that add up to an outcome's han,
/// written out so the number can be checked rather than taken
/// on trust.
fn credits(outcome: &Outcome, ctx: Context) -> String {
    // An open hand with no yaku cannot win, so its dora are not
    // worth listing as though they added up to something.
    if outcome.points == 0 {
        return "no yaku: an open hand needs one".to_owned();
    }
    // A wind that is both seat and round is two yakuhai, and
    // says so, so the credits add up to the han.
    let mut parts: Vec<String> = outcome
        .yaku
        .iter()
        .map(|y| match y.han(ctx) {
            n @ 2.. if matches!(y, Yaku::Yakuhai(_)) => format!("{}×{n}", y.name()),
            _ => y.name(),
        })
        .collect();
    // A yakuman is the whole price: riichi adds nothing to it.
    if ctx.closed && !yakuman(outcome) {
        parts.insert(0, "riichi".to_owned());
    }
    if outcome.dora > 0 {
        parts.push(format!("{} dora", outcome.dora));
    }
    if outcome.aka > 0 {
        parts.push(format!("{} aka", outcome.aka));
    }
    parts.join("+")
}

/// Whether an outcome is a yakuman, which is priced at the limit
/// rather than counted in han.
fn yakuman(outcome: &Outcome) -> bool {
    outcome.yaku.iter().any(|y| y.yakuman())
}

/// One outcome as a row reads it.
fn describe(outcome: &Outcome, ctx: Context) -> String {
    if outcome.points == 0 {
        return credits(outcome, ctx);
    }
    if yakuman(outcome) {
        return format!("{} yakuman {}", credits(outcome, ctx), outcome.points);
    }
    format!(
        "{} {} han {}",
        credits(outcome, ctx),
        outcome.han,
        outcome.points
    )
}

/// `ev=N`, starred when the number is a floor rather than a
/// measurement: past `MAX_EXACT_DISTANCE` the completion
/// recursion returns an honest zero instead of an estimate, and
/// a bare `ev=0` there reads as a verdict when it is only a
/// refusal to guess. A zero for a reading that cannot finish in
/// the draws left is a verdict, and is not starred.
fn format_ev(price: &Price) -> String {
    if price.floored {
        format!("ev={:.0}*", price.ev)
    } else {
        format!("ev={:.0}", price.ev)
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
        return describe(price.best(), ctx);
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
                return describe(o, ctx);
            }
            let tiles = if o.tiles.is_empty() {
                String::new()
            } else {
                format!("{}, ", format_tiles(&o.tiles))
            };
            format!("{} ({tiles}{:.0}%)", describe(o, ctx), o.share * 100.)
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

/// The parts of a plan row that come from outside the plan: what
/// the reading is worth, and any cells that belong to it but
/// live outside the tree that produced it.
struct RowExtras<'a> {
    /// This plan's completion odds over the group's denominator
    /// — the best plan shown, or under 'split' the total over
    /// the plans shown — when scores are being shown.
    ratio: Option<f64>,
    price: Option<&'a Price>,
    /// The goal whose cut and held blocks lead the row, for a
    /// reading of the list.
    lead: Option<&'a Goal>,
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
    /// The rest of the hand beyond the row, which its subtrees are
    /// scored beside.
    outside: &'a Outside,
    /// Whether the row is a reading of a goal asked for with
    /// `--yaku`, which is shown even when it cannot finish.
    forced: bool,
    /// Whether the row needs more tiles than there are draws
    /// left, so that it cannot complete: its percentage is `—`
    /// and its subtree quotes none.
    out_of_reach: bool,
}

/// A tree's root has nothing outside it.
static NO_OUTSIDE: Outside = Outside {
    cells: Vec::new(),
    wall: None,
};

impl RowExtras<'_> {
    /// A row with nothing to add: a nested plan, or one in a
    /// tree that is not being priced.
    fn none() -> Self {
        Self {
            forced: false,
            ratio: None,
            price: None,
            lead: None,
            ctx: None,
            outside: &NO_OUTSIDE,
            subtrees: true,
            out_of_reach: false,
        }
    }
}

/// `role` is what the enclosing view's plans agree the group is
/// for (see [`TreeOpts::roles`]), `None` where they disagree or
/// there is no enclosing view; it brackets a group that is one
/// block.
///
/// `outside` is the rest of the hand beyond the group, which its
/// plans are scored as completing beside (see [`scored_plans`]).
#[allow(clippy::too_many_arguments)]
fn render_group(
    out: &mut String,
    tg: &TileGroup,
    indent_level: usize,
    opts: RenderOpts,
    committed: Option<(u8, u8)>,
    role: Role,
    price: Option<&PriceCtx>,
    outside: &Outside,
    attach: &Attached,
) {
    let indent = DETAIL_LINE_INDENT.repeat(indent_level);
    // A group committed to cut contributes nothing; its
    // interior is irrelevant to the plan being rendered.
    if committed == Some((0, 0)) {
        aka::begin_line([0; 3]);
        let _ = writeln!(
            out,
            "{}{}",
            indent,
            opts.color
                .neutral(format!("~{}", token_tiles(&tg.tiles, true)))
        );
        return;
    }
    let views = opts.tree.shown_views(tg, committed);

    // A group whose sole visible reading is a single block is
    // that block: its token replaces the Group header and the
    // one-line body restating the same tiles. A committed
    // share lives in the token's brackets, leaving only stats
    // to append.
    if let [view] = views[..]
        && let [Node::Block(b)] = view.nodes.as_slice()
    {
        // An uncommitted group with a single goal — the root —
        // is read as committed to it, so a lone tile there wears
        // its target's brackets like any plan cell.
        let role = match (committed, &tg.goals[..]) {
            (Some(share), _) | (None, &[share]) => Some(share),
            (None, _) => role,
        };
        aka::begin_plain_line();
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
    aka::begin_plain_line();
    let _ = writeln!(
        out,
        "{}{}: {}  {}",
        indent,
        opts.color.emphasis("Group"),
        token_tiles(&tg.tiles, false),
        summary,
    );

    if opts.mode == Mode::Plan {
        let goals = match committed {
            Some(share) => vec![share],
            None => tg.goals.clone(),
        };
        let plan_views = opts.tree.plan_views(tg, committed);
        render_group_plans(
            out,
            &plan_views,
            &goals,
            indent_level + 1,
            opts,
            price,
            outside,
        );
        return;
    }

    let mut views = with_roles(&views, &tg.goals, opts);
    // The extra readings the hung goals bring: ways to
    // interpret these tiles that only make sense once the rest
    // of the hand is thrown away, so they belong beside the
    // group's own views rather than under a heading. Their
    // roles are read against the goal that brings them.
    for sub in attach.goals.iter().filter(|sg| sg.tiles == tg.tiles) {
        let Some(root) = sub.goal.root.as_ref() else {
            continue;
        };
        let theirs = with_roles(&opts.tree.goal_views(root), &root.goals, opts);
        for (view, roles) in theirs {
            if !views.iter().any(|(had, _)| had.nodes == view.nodes) {
                views.push((view, roles));
            }
        }
    }
    render_views(out, tg, &views, indent_level, opts, attach);
}

/// Each of `views` with what its nodes are for against `goals`
/// (see [`TreeOpts::roles`]).
fn with_roles<'a>(
    views: &[&'a View],
    goals: &[(u8, u8)],
    opts: RenderOpts,
) -> Vec<(&'a View, Vec<Role>)> {
    views
        .iter()
        .copied()
        .zip(opts.tree.roles(views, goals))
        .collect()
}

/// A group's visible views, uncommitted: the structural
/// complement to its plans. Each view's header names the shares
/// it serves, as the group's goals list writes them, since that
/// is what tells one reading of the tiles from another.
fn render_views(
    out: &mut String,
    tg: &TileGroup,
    views: &[(&View, Vec<Role>)],
    indent_level: usize,
    opts: RenderOpts,
    attach: &Attached,
) {
    let indent = DETAIL_LINE_INDENT.repeat(indent_level);
    if let [(view, roles)] = views {
        render_nodes(out, &view.nodes, roles, indent_level + 1, opts, attach);
        return;
    }
    let counts = counts_of(&tg.tiles);
    for (i, (view, roles)) in views.iter().enumerate() {
        let serves: Vec<String> = view
            .goals
            .iter()
            .map(|&(m, p)| format_share((m, p), shape_distance(&counts, m, p)))
            .chain(
                view.upgrade_goals
                    .iter()
                    .filter(|_| opts.tree.slack > 0)
                    .map(|&(m, p)| {
                        format!("«{}:{}»", format_goal(m, p), shape_distance(&counts, m, p))
                    }),
            )
            .collect();
        let _ = writeln!(
            out,
            "{}{}{} {} ({})  {}",
            indent,
            DETAIL_LINE_INDENT,
            opts.color.neutral("View"),
            i + 1,
            serves.join("|"),
            format_acceptance("uke", &view.acceptance, view.acceptance_count, opts.color),
        );
        render_nodes(out, &view.nodes, roles, indent_level + 2, opts, attach);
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
    outside: &Outside,
) {
    let (per_view, exact) = scored_plans(views, goals, opts.tree, outside, price);
    if per_view.iter().all(Vec::is_empty) {
        if let Some(v) = views.first() {
            let roles = vec![None; v.nodes.len()];
            render_nodes(out, &v.nodes, &roles, indent_level, opts, &Attached::NONE);
        }
        return;
    }
    // A plan needing more tiles than there are draws left
    // cannot complete — its odds are over the draws it owes, to
    // order it — so it is quoted as '—' and left out of the
    // denominator.
    let owed = price.map_or(0, PriceCtx::extra_draws);
    let reachable = |e: &ScoredPlan| {
        let plan = &per_view[e.view][e.plan];
        plan.dists.iter().sum::<u8>() + owed <= opts.tree.draws.horizon
    };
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
            let odds = exact.iter().filter(|e| reachable(e)).map(|e| e.odds);
            if opts.score.split {
                odds.sum()
            } else {
                odds.fold(0_f64, f64::max)
            }
        })
        .filter(|&b| b > 0.);
    for entry in &exact {
        let out_of_reach = !reachable(entry);
        let ratio = denom.filter(|_| !out_of_reach).map(|b| entry.odds / b);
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
                lead: None,
                ctx: price,
                outside,
                subtrees: true,
                forced: false,
                out_of_reach,
            },
        );
    }
    for (vi, plan) in upside_plans(&per_view) {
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
            RowExtras {
                outside,
                ..RowExtras::none()
            },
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
    let row = Row::new(nodes, plan, opts.tree);
    let child_opts = RenderOpts {
        tree: row.below,
        inherited: if opts.score.cumulative {
            opts.inherited * extras.ratio.unwrap_or(1.)
        } else {
            1.
        },
        score: Score {
            plans: opts.score.plans && !extras.out_of_reach,
            ..opts.score
        },
        ..opts
    };
    let goal_prefix = if goals.len() > 1 {
        let total: u8 = plan.dists.iter().sum();
        format!("{} = ", format_share(plan.goal, total))
    } else {
        String::new()
    };
    let cells = &row.cells;
    let (label, stat) = if plan.slack > 0 {
        (
            "Plan+:",
            format_acceptance("promo", &plan.promotions, plan.promotion_count, opts.color),
        )
    } else {
        // The row's acceptance is the reading's, not the tree's:
        // a block held outside the tree still wants tiles.
        let (tiles, count) = match price {
            Some(ctx) => ctx.acceptance(&plan.acceptance, plan.acceptance_count),
            None => {
                let mut tiles = plan.acceptance.clone();
                tiles.sort_unstable();
                (tiles, plan.acceptance_count)
            }
        };
        ("Plan:", format_acceptance("uke", &tiles, count, opts.color))
    };
    let odds = match extras.ratio {
        Some(r) => opts
            .color
            .neutral(format!("  {:.0}%", r * opts.inherited * 100.)),
        None if extras.out_of_reach && opts.score.plans => opts.color.neutral("  —"),
        None => String::new(),
    };
    let value = match (extras.price, price) {
        (Some(price), Some(ctx)) => format!(
            "  {}  {}",
            odds_cells(ctx.distance(plan), price, extras.forced, opts),
            opts.color.neutral(describe_outcomes(price, ctx.ctx())),
        ),
        _ => String::new(),
    };
    // The row's red fives go to what it keeps: its committed
    // cells and the blocks its goal holds back.
    let mut kept = [0_u8; 34];
    for cell in cells.iter().filter(|c| c.share != (0, 0)) {
        for (k, c) in kept.iter_mut().zip(cell.node.counts().iter()) {
            *k += c;
        }
    }
    for block in extras.lead.iter().flat_map(|g| &g.committed) {
        for (k, h) in kept.iter_mut().zip(block.held.iter()) {
            *k += h;
        }
    }
    aka::begin_line(aka::fives(&kept));
    let lead = extras
        .lead
        .map_or_else(String::new, |goal| reading_lead(goal, opts));
    let tokens = cells
        .iter()
        .map(|c| format_plan_cell(c.node, c.share, c.dist, child_opts))
        .collect::<Vec<_>>()
        .join("  ");
    let _ = writeln!(
        out,
        "{}{} {}{}{}  {}{}{}",
        indent,
        opts.color.neutral(label),
        opts.color.neutral(goal_prefix),
        lead,
        tokens,
        stat,
        odds,
        value,
    );
    if !extras.subtrees {
        return;
    }
    for sub in row.subtrees(extras.outside, price.zip(extras.price)) {
        let mut lines = String::new();
        render_group(
            &mut lines,
            sub.group,
            indent_level + 1,
            child_opts,
            Some(sub.share),
            None,
            sub.price.as_ref(),
            &sub.outside,
            &Attached::NONE,
        );
        // Under --all-views every group cell unfolds, but nothing
        // that would be a bare token prints — a cut group, or one
        // collapsing to a block with no stats to add: the row's
        // own cells already show each of those in the brackets
        // of its share, and a line of them below the row would
        // only repeat it.
        let token_only =
            opts.tree.all_views && lines.lines().count() == 1 && !lines.trim().contains(' ');
        if !token_only {
            out.push_str(&lines);
        }
    }
}

fn format_plan_cell(node: &Node, share: (u8, u8), dist: u8, opts: RenderOpts) -> String {
    let token = match node {
        Node::Block(b) => format_block_token(b, Some(share)),
        Node::Class(tiles) if share == (0, 0) => format!("~{}", format_tiles(tiles)),
        Node::Class(tiles) => format!("{}→{}", format_tiles(tiles), format_share(share, dist)),
        Node::Group(tg) => {
            if let Some(b) = committed_single_block(tg, share, opts.tree) {
                format_block_token(b, Some(share))
            } else {
                let tiles = token_tiles(&tg.tiles, share == (0, 0));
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
    let wait = node_wait_equivalent(node, share, &opts.tree.draws);
    let wait = format_wait(wait);
    if wait.is_empty() {
        return token;
    }
    format!("{token}{}", opts.color.neutral(wait))
}

/// A cell's wait-width as `≈N`: nothing when it cannot complete
/// at all, since a zero says less than its distance does, and
/// `≈<0.1` when it can but would round to nothing.
fn format_wait(wait: f64) -> String {
    if wait <= 0. {
        String::new()
    } else if wait < 0.05 {
        "≈<0.1".to_owned()
    } else {
        format!("≈{wait:.1}")
    }
}

/// Summary for a group committed to a single share: the share
/// with its distance, and stats recomputed against that share
/// alone (the uncommitted group stats span all its goals).
fn committed_summary(tg: &TileGroup, share: (u8, u8), opts: RenderOpts) -> String {
    let counts = counts_of(&tg.tiles);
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
    let counts = counts_of(&tg.tiles);
    format_stats(
        &shape_stats_with_live(&counts, &[share], &opts.tree.draws.live),
        opts.color,
    )
}

/// Renders a view's nodes, each bracketed by its role (see
/// [`TreeOpts::roles`]): consecutive blocks are coalesced onto
/// shared lines while nested groups recurse.
fn render_nodes(
    out: &mut String,
    nodes: &[Node],
    roles: &[Role],
    indent_level: usize,
    opts: RenderOpts,
    attach: &Attached,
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
    for (node, &role) in nodes.iter().zip(roles) {
        // A token is formatted knowing whether it starts a line,
        // which a finished block shares with its neighbours and
        // a block with stats has to itself.
        let cut = role == Some((0, 0));
        match node {
            Node::Block(b) => {
                let stats = if cut {
                    String::new()
                } else {
                    block_stats(b, opts)
                };
                if pending.is_empty() || !stats.is_empty() {
                    aka::begin_plain_line();
                }
                block(out, &mut pending, format_block_token(b, role), stats);
            }
            // Uncommitted, a class is just its lone tiles: cut
            // where every plan cuts it, and otherwise bare, since
            // a share of one of them says nothing of the rest.
            Node::Class(tiles) => pending.extend(
                tiles
                    .iter()
                    .map(|&t| format!("{}{}", if cut { "~" } else { "" }, format_tiles(&[t]))),
            ),
            // A group every plan cuts is its tiles, cut.
            Node::Group(sub) if cut => {
                if pending.is_empty() {
                    aka::begin_plain_line();
                }
                pending.push(format!("~{}", token_tiles(&sub.tiles, true)));
            }
            Node::Group(sub) => {
                if pending.is_empty() {
                    aka::begin_plain_line();
                }
                if let Some((token, stats)) = plain_block_token(sub, opts, attach) {
                    block(out, &mut pending, token, stats);
                    continue;
                }
                flush(out, &mut pending);
                render_group(
                    out,
                    sub,
                    indent_level,
                    opts,
                    None,
                    role,
                    None,
                    &NO_OUTSIDE,
                    attach,
                );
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
    let counts = counts_of(&block.tiles());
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
    attach: &Attached,
) -> Option<(String, String)> {
    let [view] = opts.tree.shown_views(tg, None)[..] else {
        return None;
    };
    let [Node::Block(b)] = view.nodes.as_slice() else {
        return None;
    };
    let [goal] = tg.goals[..] else {
        return None;
    };
    if goal == (0, 0) || attach.goals.iter().any(|sub| sub.tiles == tg.tiles) {
        return None;
    }
    let counts = counts_of(&tg.tiles);
    let finished = shape_distance(&counts, goal.0, goal.1) == 0;
    if opts.tree.slack > 0 && !finished && !tg.upgrade_goals.is_empty() {
        return None;
    }
    let stats = if finished {
        String::new()
    } else {
        format_stats(&tg.stats, opts.color)
    };
    Some((format_block_token(b, Some(goal)), stats))
}

fn group_summary(tg: &TileGroup, opts: RenderOpts, attach: &Attached) -> String {
    let style = opts.color;
    let counts = counts_of(&tg.tiles);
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
        let wait = cell_wait_equivalent(&counts, (m, p), &opts.tree.draws);
        format_wait(wait)
    };
    // Under --value each share the hand's readings commit
    // these tiles to says what those readings are worth, on the
    // scale of the header; a share none of them uses says nothing.
    let worth = |m: u8, p: u8| {
        attach
            .shares
            .and_then(|shares| shares.get(tg, (m, p)))
            .map_or_else(String::new, |share| {
                format!("={:.0}{}", share.ev, if share.floored { "*" } else { "" })
            })
    };
    let goals = tg
        .goals
        .iter()
        .map(|&(m, p)| {
            format!(
                "{}{}{}",
                format_share((m, p), shape_distance(&counts, m, p)),
                odds(m, p),
                worth(m, p)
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
                .goals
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

/// Which of the hand's fives print as red (`0m` `0p` `0s`).
///
/// The analysis reads a red five as a plain one — it is a five
/// for every purpose but its han — so a token only knows it holds
/// a five, not which. The rule that decides is per line: each
/// line that shows tiles says how many fives its kept cells hold
/// ([`aka::begin_line`]), and the hand's red fives go to those
/// first, in the order the line writes them, and only then to its
/// cut cells. So a reading that keeps one five of two shows it
/// red, as it is priced, and `uke=` and takame tiles, which name
/// tile types, never do.
mod aka {
    use std::cell::Cell;

    thread_local! {
        /// Red fives the hand holds, per suit.
        static HELD: Cell<[u8; 3]> = const { Cell::new([0; 3]) };
        /// Fives of each suit the hand holds, red or not.
        static HAND: Cell<[u8; 3]> = const { Cell::new([0; 3]) };
        /// Red fives this line has left to show, in kept cells
        /// and in cut ones.
        static LINE: Cell<([u8; 3], [u8; 3])> = const { Cell::new(([0; 3], [0; 3])) };
    }

    /// The red fives the hand holds, and all its fives, per suit.
    pub fn hold(red: [u8; 3], fives: [u8; 3]) {
        HELD.set(red);
        HAND.set(fives);
    }

    /// Starts a line reading the whole hand less `cut`.
    pub fn begin_line_cutting(cut: &[u8; 34]) {
        let (hand, cut) = (HAND.get(), self::fives(cut));
        begin_line(std::array::from_fn(|s| hand[s].saturating_sub(cut[s])));
    }

    /// Starts a line whose kept cells hold `kept` fives per suit.
    pub fn begin_line(kept: [u8; 3]) {
        let held = HELD.get();
        let mut keep = [0; 3];
        let mut cut = [0; 3];
        for suit in 0..3 {
            keep[suit] = held[suit].min(kept[suit]);
            cut[suit] = held[suit] - keep[suit];
        }
        LINE.set((keep, cut));
    }

    /// Starts a line that cuts nothing.
    pub fn begin_plain_line() {
        begin_line([u8::MAX; 3]);
    }

    /// Whether the next five of `suit` in a kept (or cut) cell of
    /// this line prints red.
    pub fn take(suit: usize, cut: bool) -> bool {
        let (mut keep, mut gone) = LINE.get();
        let left = if cut { &mut gone } else { &mut keep };
        let red = left[suit] > 0;
        if red {
            left[suit] -= 1;
            LINE.set((keep, gone));
        }
        red
    }

    /// Fives per suit among `counts`.
    pub fn fives(counts: &[u8; 34]) -> [u8; 3] {
        [counts[4], counts[13], counts[22]]
    }
}

/// Held tiles as a token prints them: as [`format_tiles`], with
/// the line's red fives shown as `0` ([`aka`]). `cut` says whether
/// the token is a cut cell's.
fn token_tiles(tiles: &[u8], cut: bool) -> String {
    let plain = format_tiles(tiles);
    if !tiles.iter().any(|&t| t < 27 && t % 9 == 4) {
        return plain;
    }
    let mut out = String::new();
    let mut last_suffix = "";
    for &t in tiles {
        let (num, suffix) = tile_to_info(t);
        if suffix != last_suffix && !out.is_empty() {
            out.push_str(last_suffix);
        }
        let red = t < 27 && t % 9 == 4 && aka::take(usize::from(t / 9), cut);
        out.push_str(&if red { 0 } else { num }.to_string());
        last_suffix = suffix;
    }
    out.push_str(last_suffix);
    out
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

/// A block committed to `role`, or with `None` one whose target
/// is open. Brackets name the target — square/round work toward
/// a mentsu, angle/curly toward a pair; straight brackets are
/// complete, curved ones still forming — so the share and its
/// distance are implied by the token alone. A cut block is
/// unbracketed behind '~'; an open block is bare, claiming no
/// target, unless it is a complete mentsu, which can be nothing
/// else.
fn format_block_token(block: &Block, role: Option<(u8, u8)>) -> String {
    let tiles = token_tiles(&block.tiles(), role == Some((0, 0)));
    match (block, role) {
        (_, Some((0, 0))) => format!("~{tiles}"),
        (Block::Shuntsu(_) | Block::Kotsu(_), _) => format!("[{tiles}]"),
        (_, None) => tiles,
        (Block::Pair(_), Some((0, 1))) => format!("<{tiles}>"),
        (_, Some((0, 1))) => format!("{{{tiles}}}"),
        (_, Some(_)) => format!("({tiles})"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use riichi::algo::structure::{DEFAULT_PLAN_HORIZON, draws_left};
    use riichi::algo::value::Split;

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
        tehai: &[u8; 34],
        all_views: bool,
        mode: Mode,
        slack: u8,
        score: Score,
    ) -> RenderOpts {
        RenderOpts {
            tree: TreeOpts::new(
                Draws::for_hand(tehai, DEFAULT_PLAN_HORIZON),
                all_views,
                slack,
            ),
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
        let situation = args.facts.situation(&args.hand).unwrap();
        aka::hold(situation.red_held(), aka::fives(&tehai));
        let options = value_options(&args, ViewStyle::Refined);
        let mut goals = Goals::new(&situation, 4, 1, &options, false, 0).unwrap();
        let mut opts = test_opts(&tehai, false, mode, 0, Score::default());
        opts.tree = goals.tree;
        if plain_only {
            goals.goals.retain(|g| g.yaku.is_none());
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

    /// The ev the hand as it stands is worth, from its heading.
    fn plain_ev(out: &str) -> f64 {
        let line = out
            .lines()
            .find(|l| l.starts_with("as it stands:"))
            .unwrap_or_else(|| panic!("{out}"));
        let at = line.find("ev=").unwrap() + 3;
        let rest = &line[at..];
        rest[..rest.find(' ').unwrap()].parse().unwrap()
    }

    /// The goal headings of a report, best first.
    fn headings(out: &str) -> Vec<&str> {
        out.lines()
            .skip(1)
            .filter(|l| !l.starts_with(' ') && !l.is_empty())
            .collect()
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
    fn each_goal_heads_its_readings_and_is_ranked_on_their_sum() {
        let out = value_report(&["345m3456p678s5577z"]);
        let heads = headings(&out);
        assert!(heads[0].starts_with("as it stands: tenpai"), "{out}");
        assert!(heads[1].starts_with("tanyao:"), "{out}");
        // The heading is the sum of the rows below it.
        let lines: Vec<&str> = out.lines().collect();
        let below: f64 = lines[2..]
            .iter()
            .take_while(|l| l.starts_with(' '))
            .filter(|l| l.starts_with("  Plan:"))
            .map(|l| ev_of(l))
            .sum();
        assert!((ev_of(heads[0]) - below).abs() <= 1., "{out}");
        // Every row keeps its own distance.
        assert!(readings(&out).iter().all(|r| r.contains("tenpai")), "{out}");
    }

    #[test]
    fn a_goal_listing_fewer_readings_than_it_kept_sums_the_rest() {
        let out = value_report(&["2345678p11z227s3m"]);
        let lines: Vec<&str> = out.lines().collect();
        let at = lines
            .iter()
            .position(|l| l.starts_with("pinfu:"))
            .unwrap_or_else(|| panic!("{out}"));
        let section: Vec<&str> = lines[at + 1..]
            .iter()
            .copied()
            .take_while(|l| l.starts_with(' '))
            .collect();
        let last = section.last().unwrap();
        assert!(last.trim_start().starts_with("… and "), "{out}");
        assert!(!last.contains("Plan:") && !last.contains("han"), "{out}");
        let sum: f64 = section
            .iter()
            .filter(|l| l.starts_with("  Plan:") || l.starts_with("  …"))
            .map(|l| ev_of(l))
            .sum();
        assert!((ev_of(lines[at]) - sum).abs() <= 6., "{out}");
        assert!(lines[at].contains("readings incomplete"), "{out}");
    }

    #[test]
    fn a_goal_is_one_row_over_a_group_of_its_own() {
        // chinitsu resolves fifteen ways, and listing all
        // fifteen at the top puts the ways of resolving one
        // decision beside the decision itself. The row is the
        // cut and the rest of the hand as one group; the
        // fifteen are that group's plans.
        let out = value_report(&["12345678m99m11p5s"]);
        let rows: Vec<&str> = headings(&out)
            .into_iter()
            .filter(|r| r.starts_with("chinitsu"))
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
    fn shape_mode_prices_the_shares_of_the_hand() {
        // The root's share is the hand as it stands: 177 with room
        // for all fourteen tiles, 176 once the hand throws one
        // before it draws.
        let out = shape_value_report(&["2345678p11z227s3m"]);
        assert!(
            out.lines()
                .any(|l| l.starts_with("Group: 3m2345678p227s11z  goals 4m+1p:3=176 ")),
            "{out}"
        );
        assert!(
            out.lines()
                .any(|l| l.contains("Group: 2345678p  goals 2m=") && l.contains("|3m:2=")),
            "{out}"
        );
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
        assert!(owner.contains("+chinitsu(m):4="), "{out}");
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
    fn a_hand_worth_nothing_is_one_line_saying_why() {
        // Open and tenpai with no yaku: the hand as it stands lists
        // no readings, and says what is missing rather than a
        // price; the goals left out for the same want are named.
        let out = value_report(&["234m456p789s1199m", "--open"]);
        let at = out
            .lines()
            .position(|l| {
                l == "as it stands: tenpai  p=34.0%  ev=0  no yaku: an open hand needs one"
            })
            .expect(&out);
        let next = out.lines().nth(at + 1).unwrap_or("");
        assert!(next.starts_with("  not shown — "), "{out}");
        assert!(!out.lines().any(|l| l.starts_with("  Plan: ~")), "{out}");
    }

    #[test]
    fn a_form_is_one_line_in_either_mode() {
        // Kokushi's kept kinds are one bare cell. What it cuts
        // leads, as any goal's does, and in shape mode it follows
        // the tree, a line of its own.
        let out = shape_value_report(&["13m24p579s1234567z"]);
        assert!(
            out.lines().any(
                |l| l.starts_with("kokushi: ~3m24p57s  1m9s1234567z  uke=19m19p19s1234567z×43")
            ),
            "{out}"
        );
        // Chiitoitsu's singles are one cell committed to the
        // pairs they still owe. Leading, its one reading is still
        // its heading: nothing is listed under it.
        let out = value_report(&["1133m5577p229s46z"]);
        let at = out
            .lines()
            .position(|l| {
                l.starts_with(
                    "chiitoitsu: <11m>  <33m>  <55p>  <77p>  <22s>  9s46z→2p:2  uke=9s46z×9  \
                     1-shanten",
                )
            })
            .expect(&out);
        assert!(
            !out.lines().nth(at + 1).unwrap_or("").starts_with(' '),
            "{out}"
        );
        // A tenpai with every single needed names each.
        let out = shape_value_report(&["1122m3344p5566s7z"]);
        assert!(
            out.lines().any(|l| l.starts_with(
                "chiitoitsu: <11m>  <22m>  <33p>  <44p>  <55s>  <66s>  {7z}  uke=7z×3  tenpai"
            )),
            "{out}"
        );
    }

    #[test]
    fn a_goal_is_shown_as_readings_or_not_at_all() {
        // Junchan is one draw off here and pays more than the
        // hand's own reading, and it still earns no line of its
        // own: holding out for it keeps the same thirteen tiles
        // while accepting fewer of them, which is furiten. What
        // it is worth is in the readings that take it when it
        // comes — including which tile brings it. Chinroutou is
        // a goal of its own: it gives up the 3m and the 7s, so
        // it is a different thirteen tiles.
        let out = value_report(&["1113999m1117999s"]);
        assert_eq!(
            headings(&out),
            out.lines()
                .filter(|l| l.starts_with("as it stands:") || l.starts_with("chinroutou: ~3m7s"))
                .collect::<Vec<_>>(),
            "junchan is no goal of its own: {out}"
        );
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
        let row = headings(&out)
            .into_iter()
            .find(|r| r.starts_with("ittsu(m)"))
            .unwrap_or_else(|| panic!("{out}"));
        assert!(
            row.contains("uke=9m\u{d7}4"),
            "and weighs it against the whole wall, which the              goal has already spent on the block itself: {out}",
        );
    }

    #[test]
    fn a_block_cell_says_what_it_holds_and_what_it_still_draws() {
        // Sanshoku pins the 3m to 234m and the 2s to 234s: held,
        // then the tiles still to draw. The arrow is gone from
        // block cells; the one left is the group's share.
        let out = value_report(&["2345678p11z227s3m"]);
        let head = headings(&out)
            .into_iter()
            .find(|l| l.starts_with("sanshoku(234):"))
            .unwrap_or_else(|| panic!("{out}"));
        assert!(
            head.contains("(3m+24m)  [234p]  (2s+34s)  5678p27s11z\u{2192}1m+1p "),
            "{out}"
        );
        assert_eq!(head.matches('\u{2192}').count(), 1, "{out}");
        // A pair from nothing that any legal pair would do is a
        // wildcard, not the lowest tile that happens to qualify;
        // a lone tile the yaku pins says what it draws, and one
        // whose target its tiles already name stays bare.
        let out = value_report(&["345m3456p678s5577z", "--yaku", "pinfu"]);
        assert!(out.contains("{+pair}  [345m]  (3p+12p)  [456p]"), "{out}");
        assert!(!out.contains("{11m}"), "{out}");
        assert!(out.contains("(34m+2m)  (5m)  {3p}"), "{out}");
        // A yakuhai triplet from nothing.
        let out = value_report(&["1234789m147p25s1z", "--yaku", "yakuhai(P)"]);
        assert!(out.contains("yakuhai(P): (+555z)  "), "{out}");
    }

    #[test]
    fn a_held_red_five_is_priced_and_shown_where_it_is_kept() {
        let out = value_report(&["234m406p678s22p45s1z"]);
        assert!(
            out.lines()
                .next()
                .unwrap()
                .contains("[no dora indicators given: priced with held red fives only]"),
            "{out}"
        );
        let row = readings(&out)[0];
        assert!(row.contains("[406p]"), "{out}");
        assert!(
            row.contains("riichi+tanyao+pinfu+1 aka 4 han 7700"),
            "{out}"
        );
        // Kept before cut: the reading that keeps the lone five
        // shows it red and is paid for it; the one that cuts it
        // shows the red cut and is not.
        let out = value_report(&["11m0p123456789s11z"]);
        let rows = readings(&out);
        assert!(
            rows.iter()
                .any(|r| r.contains("(0p)") && r.contains("+1 aka")),
            "{out}"
        );
        assert!(
            rows.iter().any(|r| r.contains("~0p") && !r.contains("aka")),
            "{out}"
        );
        // uke= names tile types, never the red.
        assert!(
            rows.iter()
                .all(|r| !r.contains("uke=0") && !r.contains("0p×")),
            "{out}"
        );
    }

    #[test]
    fn one_reading_is_not_listed_twice_at_two_prices() {
        // 123m 789m 123p 99p 3s 5s reads as junchan the same
        // way twice: the sanshoku goal holds 123m, 123p and a
        // 3s bound for 123s (3s+12s) out of its tree, and the junchan
        // goal arranges the identical five blocks. Same tiles,
        // same wait, two rows — and two prices, because an
        // arrangement takes its share of its own goal's odds
        // and a plan its share of the hand's.
        let out = value_report(&["123m789m123p99p35s"]);
        let rows = readings(&out);
        let same = rows
            .iter()
            .filter(|r| r.contains("uke=12s") && r.contains("(3s+12s)"))
            .count();
        assert_eq!(same, 1, "{out}");
    }

    #[test]
    fn the_readings_of_the_hand_sum_to_its_heading() {
        // The heading is the hand's own expected value, and the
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
        let header = plain_ev(&out);
        let total: f64 = readings(&out).iter().map(|r| ev_of(r)).sum();
        assert!(
            (total - header).abs() <= 2.,
            "rows sum to {total}, heading says {header}: {out}",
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
        let honitsu = headings(&out)
            .into_iter()
            .find(|l| l.starts_with("honitsu"))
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
        // 123m 789p 111s EE, a lone N and a lone 9s: the N
        // triplet is the fifth block and it owes two draws.
        let out = value_report(&["123m789p111s9sEEN", "--yaku", "chanta"]);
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
        let rows: Vec<&str> = headings(&forced)
            .into_iter()
            .filter(|r| r.starts_with("chinitsu(p)"))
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
        let mut out = String::new();
        let opts = test_opts(&tehai, all_views, mode, slack, Score::default());
        let root = hand_tree(&tehai, (mg, pg), ViewStyle::Refined, slack, opts.tree.draws);
        render_group(
            &mut out,
            &root,
            0,
            opts,
            None,
            None,
            None,
            &NO_OUTSIDE,
            &Attached::NONE,
        );
        out
    }

    fn render_scored(hand_str: &str, mg: u8, pg: u8, score: Score) -> String {
        let tehai = hand(hand_str).unwrap();
        let mut out = String::new();
        let opts = test_opts(&tehai, false, Mode::Plan, 0, score);
        let root = hand_tree(&tehai, (mg, pg), ViewStyle::Refined, 0, opts.tree.draws);
        render_group(
            &mut out,
            &root,
            0,
            opts,
            None,
            None,
            None,
            &NO_OUTSIDE,
            &Attached::NONE,
        );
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
        // The root's rows only: their subtrees divide their own.
        let root_rows = |out: String| -> String {
            out.lines()
                .filter(|l| l.starts_with("  Plan"))
                .collect::<Vec<_>>()
                .join("\n")
        };
        let leader = plan_percentages(&root_rows(render_scored(
            "44578m",
            2,
            0,
            kinds(&[ScoreKind::Plans]),
        )));
        assert_eq!(leader.len(), 2, "{leader:?}");
        assert_eq!(leader.iter().copied().max(), Some(100), "{leader:?}");
        let split = plan_percentages(&root_rows(render_scored(
            "44578m",
            2,
            0,
            kinds(&[ScoreKind::Split]),
        )));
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

    /// The facts a command line gives, beside its hand.
    fn facts_of(argv: &[&str]) -> Facts {
        Args::parse_from(
            ["analyze_hand", "1m"]
                .into_iter()
                .chain(argv.iter().copied()),
        )
        .facts
    }

    /// The plan tree of `hand_str` against the wall `argv` gives.
    fn render_in(hand_str: &str, argv: &[&str]) -> String {
        let tehai = hand(hand_str).unwrap();
        let situation = facts_of(argv).situation(hand_str).unwrap();
        let mut opts = test_opts(&tehai, false, Mode::Plan, 0, Score::default());
        opts.tree = TreeOpts::new(situation.draws(), false, 0);
        let root = hand_tree(&tehai, (4, 1), ViewStyle::Refined, 0, opts.tree.draws);
        let mut out = String::new();
        render_group(
            &mut out,
            &root,
            0,
            opts,
            None,
            None,
            None,
            &NO_OUTSIDE,
            &Attached::NONE,
        );
        out
    }

    #[test]
    fn every_mode_draws_from_the_wall_the_facts_leave() {
        // The 2m indicator is one of the hand's seven waits.
        let hand_str = "123m456p789s11z34m";
        assert!(render_in(hand_str, &[]).contains("uke=25m×7"));
        assert!(render_in(hand_str, &["--dora", "2m"]).contains("uke=25m×6"));
        assert!(render_in(hand_str, &["--visible", "5m5m"]).contains("uke=25m×5"));
        assert!(render_in(hand_str, &["--pool", "2m5m1z"]).contains("uke=25m×2"));
        let out = value_report(&[hand_str, "--dora", "2m"]);
        assert!(out.contains("uke=25m×6"), "{out}");
        let facts = facts_of(&["--dora", "2m", "--visible", "6s9s"]);
        let situation = facts.situation(hand_str).unwrap();
        assert_eq!(
            facts.wall(&situation).as_deref(),
            Some("120 unseen (dora 2m, visible 6s9s)")
        );
        assert_eq!(facts_of(&[]).wall(&situation), None);
    }

    #[test]
    fn the_value_header_says_whose_ron_it_prices() {
        let hand_str = "234m456p678s22p45s";
        let east = value_report(&[hand_str, "--seat", "E"]);
        assert!(
            east.starts_with("Readings (closed, riichi, dealer ron, seat E), "),
            "{east}"
        );
        assert!(east.contains("riichi+tanyao+pinfu 3 han 5800"), "{east}");
        let south = value_report(&[hand_str, "--seat", "S", "--open"]);
        assert!(
            south.starts_with("Readings (open, ron, seat S), "),
            "{south}"
        );
    }

    #[test]
    fn a_refused_fact_reads_the_same_in_every_mode() {
        let refusal = |argv: &[&str], hand_str: &str| {
            let facts = facts_of(argv);
            let tree = facts.situation(hand_str).unwrap_err();
            // The discard search checks a hand one tile longer.
            let fractal = riichi_cli_tools::discard_ev::run(
                &format!("{hand_str}9p"),
                &riichi_cli_tools::discard_ev::Options {
                    fractal: true,
                    horizon: Some(1),
                    branches: None,
                    json: false,
                    max_work: 1_000_000,
                    max_nodes: 1,
                },
                &facts,
            )
            .unwrap_err();
            assert_eq!(tree, fractal);
            tree
        };
        assert_eq!(
            refusal(&["--visible", "1111m"], "123m456p789s11z45m"),
            "too many 1m: hand 1 + --visible 4 = 5, but only 4 exist"
        );
        // An indicator is a seen tile.
        assert_eq!(
            refusal(&["--dora", "1m"], "1111m23p456s789s1z"),
            "too many 1m: hand 4 + --dora 1 = 5, but only 4 exist"
        );
        // Four plain fives, with a red one in play: the red five
        // written as a plain one.
        assert_eq!(
            refusal(&[], "5555m23p456s789s1z"),
            "too many 5m: hand 4, but only 3 plain 5m exist beside 1 red; write the \
             red one as 0m, or pass --no-red-fives"
        );
        assert!(
            facts_of(&["--no-red-fives"])
                .situation("5555m23p456s789s1z")
                .is_ok()
        );
        assert_eq!(
            refusal(&["--no-red-fives", "--visible", "0p"], "123m456p789s11z45m"),
            "too many 0p (red 5p): --visible 1, but --no-red-fives says there are none"
        );
        assert!(refusal(&["--pool", "1x"], "123m456p789s11z45m").starts_with("invalid --pool: "));
        // The hint is for the slip it fixes, and only that: not when
        // there is no red five to write, nor five plain fives, nor
        // when the red one is already written.
        assert_eq!(
            refusal(&["--no-red-fives", "--visible", "5m"], "5555m23p456s789s1z"),
            "too many 5m: hand 4 + --visible 1 = 5, but only 4 exist"
        );
        assert_eq!(
            refusal(&["--visible", "55m"], "555m23p456s789s11z"),
            "too many 5m: hand 3 + --visible 2 = 5, but only 3 plain 5m exist beside 1 red"
        );
        assert_eq!(
            refusal(&["--visible", "5m0m"], "555m23p456s789s11z"),
            "too many 5m: hand 3 + --visible 1 = 4, but only 3 plain 5m exist beside 1 red"
        );
        // One red five per suit is in play, so two are refused, and
        // the flag that cannot help is not named.
        assert_eq!(
            refusal(&[], "123m456p789s11z00m"),
            "too many 0m (red 5m): hand 2, but only 1 red 5m is in play"
        );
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
            aka: 0,
            share,
            tiles: Vec::new(),
        };
        let east = Context {
            closed: true,
            seat: Some(27),
            round: Some(27),
        };
        let double = outcome(vec![Yaku::Yakuhai(27)], 3, 3900, 1.);
        assert_eq!(describe(&double, east), "riichi+yakuhai(E)×2 3 han 3900");
        let open = Context {
            closed: false,
            seat: None,
            round: None,
        };
        let nothing = outcome(vec![], 0, 0, 1.);
        assert_eq!(describe(&nothing, open), "no yaku: an open hand needs one");
        let price = |share: f64, n: usize| Price {
            outcomes: (0..n)
                .map(|i| outcome(vec![], 1, 1000 - i as i32, share))
                .collect(),
            odds: share,
            ev: 0.,
            floored: share == 0.,
            split: Split::Odds,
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
            stray(&["--open", "--json", "--max-work", "9"]).as_deref(),
            Some("--json, --max-work need --fractal")
        );
        assert_eq!(stray(&["--fractal", "--json"]), None);
        assert_eq!(stray(&["--value"]), None);
        // The facts of the table are every mode's.
        assert_eq!(
            stray(&["--visible", "1z", "--pool", "2z", "--no-red-fives"]),
            None
        );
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
            collapsed.contains("77p goals cut|1p|1m:1"),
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
        assert!(!out.contains("~3m ~4m"), "output:\n{out}");
        assert!(!out.contains("~7p ~7p"), "output:\n{out}");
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
        // A view serving only the cut cuts every tile.
        assert!(all.contains("~3m ~4m"), "output:\n{all}");
        assert!(all.contains("~7p ~7p"), "output:\n{all}");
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
        assert!(!out.contains("Group: 5779s  2m"), "output:\n{out}");
        // ...while a group with several committed plans still
        // gets its subtree.
        assert!(out.contains("Group: 55779s"), "output:\n{out}");
    }

    #[test]
    fn a_one_away_group_with_a_choice_unfolds() {
        // 779s toward one mentsu is (79s) ~7s or (77s) ~9s: which
        // tile goes is the decision, so the cell shows it.
        let out = render_slack("2355779s123m456p1z", 4, 1, false, Mode::Plan, 0);
        assert!(out.contains("    Group: 779s  1m:1"), "{out}");
        assert!(out.contains("      Plan: (79s)  ~7s  uke=8s×4"), "{out}");
        assert!(out.contains("      Plan: (77s)  ~9s  uke=7s×2"), "{out}");
    }

    #[test]
    fn a_plan_needing_more_draws_than_are_left_reads_as_a_dash() {
        let render = |turn: u8| {
            let tehai = hand("135m79p").unwrap();
            let mut opts = test_opts(
                &tehai,
                false,
                Mode::Plan,
                0,
                Score::from_kinds(&[ScoreKind::Plans]),
            );
            opts.tree.draws = Draws::for_hand(&tehai, draws_left(turn));
            let root = hand_tree(&tehai, (1, 1), ViewStyle::Refined, 0, opts.tree.draws);
            let mut out = String::new();
            render_group(
                &mut out,
                &root,
                0,
                opts,
                None,
                None,
                None,
                &NO_OUTSIDE,
                &Attached::NONE,
            );
            out
        };
        // Two draws left: every plan needs two tiles, and can.
        let out = render(16);
        assert!(out.contains('%') && !out.contains('—'), "{out}");
        // One left: none can, whatever its cells' odds multiply
        // to, and nothing below them is quoted either.
        let out = render(17);
        let rows: Vec<&str> = out.lines().filter(|l| l.starts_with("  Plan:")).collect();
        assert!(!rows.is_empty());
        assert!(rows.iter().all(|r| r.ends_with('—')), "{out}");
        assert!(!out.contains('%'), "{out}");
        // None left: one note instead of every score.
        let plans = Score::from_kinds(&[ScoreKind::Plans]);
        let why = "no draws left";
        assert_eq!(
            plans.for_draws(draws_left(17), false, why),
            (plans, String::new())
        );
        let (shown, note) = plans.for_draws(draws_left(18), false, why);
        assert_eq!(shown, Score::default());
        assert_eq!(note, "  — no draws left: no odds to show");
        assert_eq!(
            Score::default().for_draws(draws_left(18), false, why),
            (Score::default(), String::new())
        );
        // Nor any prices: --value says so too, rather than
        // pricing a draw that is not there.
        assert_eq!(
            Score::default().for_draws(draws_left(17), true, why),
            (Score::default(), String::new())
        );
        let (_, note) = Score::default().for_draws(draws_left(18), true, why);
        assert!(note.contains("no draws left"));
        // An empty pool is another reason to have none.
        let facts = facts_of(&["--pool", ""]);
        let situation = facts.situation("123m456p789s11z34m").unwrap();
        assert_eq!(facts.no_draws(&situation), "the pool is empty");
        assert_eq!(
            facts.wall(&situation).as_deref(),
            Some("0 unseen (an empty pool)")
        );
    }

    #[test]
    fn a_wait_too_small_to_round_still_shows() {
        assert_eq!(format_wait(0.), "");
        assert_eq!(format_wait(0.01), "≈<0.1");
        assert_eq!(format_wait(0.3), "≈0.3");
    }

    #[test]
    fn shape_mode_views_name_the_shares_they_serve() {
        let out = render_slack("2355779s123m456p1z", 4, 1, false, Mode::Shape, 0);
        assert!(out.contains("View 1 (1m:1)  uke=8s×4"), "{out}");
        assert!(out.contains("View 2 (1p|1m:1)  uke=7s×2"), "{out}");
    }

    #[test]
    fn shape_mode_brackets_only_the_role_every_plan_agrees_on() {
        let out = render_slack("2355779s123m456p1z", 4, 1, false, Mode::Shape, 0);
        let collapsed = collapse(&out);
        // 23s is a mentsu seed whenever it is kept; 55s is the
        // pair in one plan and a mentsu seed in another; every
        // plan throws 1z.
        assert!(collapsed.contains("\n(23s) uke=14s×8"), "{out}");
        assert!(collapsed.contains("\n55s\n"), "{out}");
        assert!(collapsed.ends_with("\n~1z"), "{out}");
        // Within 779s: View 1 keeps 79s for a mentsu and throws
        // 7s; View 2 keeps 77s as the pair or a mentsu seed.
        assert!(
            collapsed.contains("(79s) uke=8s×4 imp=5679s×11\n~7s"),
            "{out}"
        );
        assert!(collapsed.contains("\n77s ~9s"), "{out}");
    }

    #[test]
    fn interchangeable_tiles_render_as_one_cell_that_never_unfolds() {
        let out = render_slack("13m24p579s1234567z", 4, 1, false, Mode::Plan, 0);
        let rows: Vec<&str> = out.lines().filter(|l| l.starts_with("  Plan:")).collect();
        assert_eq!(rows.len(), 3, "{out}");
        assert!(rows.iter().any(|r| r.contains("1234567z→1p:1")), "{out}");
        assert!(!out.contains("Group: 1234567z"), "{out}");
        // Shape mode follows the shapes: the class is its tiles.
        let out = render_slack("13m24p579s1234567z", 4, 1, false, Mode::Shape, 0);
        assert!(out.contains("1z 2z 3z 4z 5z 6z 7z"), "{out}");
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
        // So does shape mode's: its one goal is its tile's role.
        let out = render_opts("5m", 0, 1, false, Mode::Shape);
        assert!(out.starts_with("{5m}  goals 1p:1"), "output:\n{out}");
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
    fn the_heading_counts_only_the_readings_the_list_keeps() {
        // Some plain readings are dropped as narrower than
        // another holding the same tiles; the heading must not
        // count them.
        let out = plain_report(&["113557m2468p11z22z"]);
        let header = plain_ev(&out);
        let rows = readings(&out);
        let total: f64 = rows.iter().map(|r| ev_of(r)).sum();
        let rounding = 0.5 * rows.len() as f64 + 1.;
        assert!(
            (total - header).abs() <= rounding,
            "rows sum to {total}, heading says {header}: {out}",
        );
        // Both modes quote the same figure, even where a goal's
        // row is what drops a plain reading from the list: the
        // heading in one, the root's share in the other.
        let plan = value_report(&["113557m2468p11z22z"]);
        let shape = shape_value_report(&["113557m2468p11z22z"]);
        let root = shape.lines().find(|l| l.starts_with("Group:")).unwrap();
        assert!(
            root.contains(&format!("4m+1p:4={:.0} ", plain_ev(&plan))),
            "{plan}\n{shape}"
        );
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
        let out = value_report(&["2345678p11z22s79s"]);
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
        assert!(
            out.lines()
                .any(|l| l.ends_with("ev=0  cannot complete in 1 draw")),
            "{out}"
        );
        // A goal asked for that cannot finish says so, rather
        // than quoting odds it does not have.
        let out = value_report(&[
            "2345678p11z227s3m",
            "--turn",
            "15",
            "--yaku",
            "sanshoku(234)",
        ]);
        let head = headings(&out)
            .into_iter()
            .find(|l| l.starts_with("sanshoku(234):"))
            .unwrap_or_else(|| panic!("{out}"));
        assert!(
            head.contains("3-shanten  cannot finish in 3 draws"),
            "{out}"
        );
        assert!(!head.contains("p="), "{out}");
        // Further out than the odds are scored, with draws to
        // spare, is still a floor.
        let out = value_report(&["1234789m147p25s1z"]);
        assert!(out.contains("ev=0*"), "{out}");
    }
}
