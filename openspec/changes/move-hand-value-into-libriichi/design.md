## Context

`analyze_hand.rs` is 4,951 lines, of which ~1,540 are the value layer. That
layer is not a filter over `libriichi` — it is a second algorithm that happens
to live in a binary:

| In the binary today | What it does |
| --- | --- |
| `ValueGoal`, `value_goals`, `forced_yaku`, `cut_tiles` | Enumerating the goals worth pricing and reducing the hand for each |
| `goal_odds` | Whole-hand completion odds under a `GoalShape` |
| `Price`, `Outcome`, `outcomes_of`, `odds_landing`, `winning_tiles`, `merge_outcomes`, `combined_price` | What a reading pays and how its completions divide between the yaku they land |
| `Valuer`, `PriceCtx`, `Pricing` | The `ConstrainedShape` cache and the context that lets a nested row be priced on the same scale as a root one |
| `GoalPlans`, `scored_goals`, `scored_plans` | Scoring and pricing a goal's plan tree |
| `BlockReading`, `priced_arrangements`, `merge_readings` | Readings of a block-constrained yaku |
| `reading_bar`, `goal_ev`, `certain_yaku`, `suppressed`, `declinable`, `drop_undeclinable`, `row_shape`, `plan_shape` | Which goals are worth offering at all |

`libriichi` supplies shapes, distances, acceptance, legal blocks,
`Pricer::yaku_of` and `points()`. Everything above is built on those and is
unreachable from `libriichi-wasm`.

## Goals / Non-Goals

**Goals:**
- A `libriichi::algo::value` that answers "what are this hand's readings worth,
  best first" without knowing anything about terminals, colour or trees.
- Fix the defects listed under *Known defects* rather than porting them.
- `libriichi-wasm` exposes the same answer the CLI shows.

**Non-Goals:**
- No change to decomposition, shanten, or the block grammar.
- The token grammar (`[345m]`, `(46m)`, `{5m}`, `~7m`, `→`, `«»`) and the tree
  layout stay in the CLI. They are presentation, and the spec for them lives in
  `improve-analyze-hand-cli-output`.

## The seam

The library should return **readings, priced and ranked**; the CLI should turn
each into cells. Concretely, a reading is one of three things today, and the
library type has to keep the distinction because the renderings differ:

1. a plan of the plain hand's tree (`Row::Plan`),
2. a reading of a block-constrained yaku — chanta, junchan, pinfu, toitoi —
   which has no tree because the ordinary decomposition would plan blocks it
   forbids (`Row::Blocks`),
3. a goal that throws tiles away, as its cut plus the rest of the hand
   committed to one share, with its own readings a level down (`Row::Reduced`).

Each carries: cells or a subtree handle, distance, its own odds, ev, and the
outcomes it can land. `Row` is the type to lift; `RowExtras`, `ColorStyle` and
`format_*` are not.

**Split policy from pricing.** The bar, the furiten rule, the family filter and
`supersedes` are opinions about what is worth showing, not facts about the
hand. Expose the priced goals *and* a `ranked()` that applies the default
policy, so a client can substitute its own filter without reimplementing
pricing. Everything in the last row of the table above is policy.

## Known defects — fix these during the move

### 1. A reading's odds depend on how many other readings survived a cap

`priced_arrangements` computes each arrangement's independent odds, sums them,
and gives each a `share = own / total` of the goal's exact odds. The
arrangement list is capped (`HAND_ARRANGEMENTS = 8` readings). So dropping a
reading redistributes probability onto the survivors: **the same reading prices
differently depending on what else was kept.** Fixing the cap to count readings
rather than block namings moved pinfu's `(7s)` row on `2345678p11z227s3m` from
`p=3.5% ev=266` to `p=0.7% ev=57` — nothing about that reading changed.

The goal's total is exact (`goal_odds` is one whole-hand recursion); only the
apportionment is arbitrary. Apportion by something cap-independent, or state
plainly that a reading's `p=` is a share of its goal rather than a probability.
`scored_plans` normalises tree plans the same way and has the same problem.

### 2. Cell independence

`Arrangement::odds` and `PlanScorer::completion` multiply per-cell odds,
treating cells as independent draws from one wall — two cells wanting the same
tile are both paid in full. This is documented and deliberate (the error is
common to plans being compared), but it is *not* safe across goals, which is
why `goal_odds` exists. Any new API that lets a client compare a cell figure
with a goal figure has to say which is which.

### 3. `odds == 0` means "not scored", not "impossible"

`completion_prob` returns an honest zero past `MAX_EXACT_DISTANCE = 4` rather
than an optimistic estimate. The CLI marks those `ev=0*` and sorts them last.
The library must expose the distinction as data (a flag or an
`Option`), not leave clients to infer it from a zero.

### 4. The `ConstrainedShape` cache is load-bearing

Building one per row without caching by yaku set caused two separate
regressions on `19m19p19s1234567z` (3.9s, later 87s; ~0.2s cached). Today
`Valuer` owns that cache and the caller must thread it through. **The library
type should own it**, so it cannot be forgotten by the next caller.

### 5. Unbounded output

`19m19p19s1234567z --value` prints 3,614 readings in ~46s. The plain goal's
readings are deliberately uncapped ("those readings are the choice in front of
you"), which is right for a 13-tile hand and wrong for that one. Any cap must
say it truncated — `PER_GOAL = 3` and `HAND_ARRANGEMENTS = 8` were both silent,
and both hid things the user was looking for.

### 6. Two regimes for outcome splitting

One draw from home, `winning_tiles` knows exactly which tile lands which yaku
and `Outcome.tiles` carries it (`riichi+junchan 4 han 7700 (2m, 57%)`). Further
out the shares come from `odds_landing` ratios and no tile attribution exists.
Keep `Outcome.tiles` empty rather than approximate, and keep the two regimes
visible in the API — takame/yasume is a tenpai concept.

### 7. Furiten is a domain rule living in a renderer

`drop_undeclinable` deletes a reading that holds the same tiles as another
while accepting a subset: you cannot narrow your own wait to chase a yaku,
because passing your winning tile is furiten. That is `libriichi`'s business.
Note that it depends on `plan_shape`, which must resolve a plan's *rendered*
cells (`flatten_plan_cells`) — counting a committed group whole includes tiles
the row visibly discards, and two rows holding the same thirteen tiles then
look like different hands. This was a live bug until recently.

### 8. `--yaku` semantics are per-argument

`Yaku::parse` expands bare `iipeiko` to 21 runs, bare `yakuhai` to three
dragons. An argument is an error only when *no* member of it both scores and is
reachable; individual dead members are dropped quietly. Keep that in the
library so the wasm client gets the same errors.

## API sketch

```rust
// libriichi::algo::value
pub struct Situation { closed: bool, seat: Option<u8>, round: Option<u8>,
                       dora_indicators: Vec<u8>, live: [u8; 34], unseen: u16,
                       horizon: u8 }

pub struct Valued { goals: Vec<Goal>, hand_ev: f64 }   // every goal, priced
pub fn value(tiles: &[u8; 34], mg: u8, pg: u8, s: &Situation) -> Valued;

impl Valued {
    pub fn ranked(&self, policy: &Policy) -> Vec<Reading<'_>>; // bar, furiten, families
}
```

`Policy` carries the bar rule, the per-goal cap and whether a named yaku is
forced. `Reading` is the lifted `Row`.

## Tests to carry across

`analyze_hand.rs` has 48 tests, most of which are about value rather than
rendering and should move with the code. The ones that encode a rule rather
than a format:

- `a_reachable_yaku_is_not_a_certain_one` — a yaku costing no extra draw is
  reachable, not certain; pricing a row at its best outcome doubled it.
- `a_wait_you_cannot_narrow_is_not_a_second_reading`,
  `one_reading_is_not_listed_twice_at_two_prices` — furiten and restatement.
- `the_readings_of_the_hand_sum_to_what_the_header_says` — the hand's own
  readings divide its ev exactly.
- `a_goal_that_holds_blocks_back_still_says_what_it_wants` — a held block's
  wants are weighed against the whole wall, not the goal's spent live count.
- `only_the_closest_member_of_a_family_earns_a_row`, `pinfu_will_not_pair_a_dragon`,
  `a_hand_that_doubles_a_run_is_credited_with_the_iipeiko`.
- `interchangeable_completions_are_one_reading`, `a_goal_is_one_row_over_a_group_of_its_own`,
  `an_expensive_goal_further_out_beats_the_weakest_reading` — the recent work.
- `a_reading_arrives_with_every_completion_of_its_cells` (in `yaku.rs`) — the
  arrangement cap counts readings, not names.
