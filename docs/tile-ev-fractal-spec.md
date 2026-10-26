# Tile EV fractal

Status: agreed design, written before implementation (2026-09-22).

## Purpose

Compare the value and speed of each legal initial discard from a closed,
14-tile Riichi hand. Each candidate has a 3D probability/value/time diagram,
plus expected points, shanten, live-copy ukeire, and win probability by draw.
Hover or focus a discard to preview it; pin candidates for comparison.

## Probability and policy contract

The model is self-draw only. Draw uniformly without replacement from the
specified unseen pool. Exclude the initial hand, visible tiles, and dora
indicators; never return discarded tiles to the pool. Preserve red-five
identity. Explicit pool input supports known walls and small exact fixtures.
Hidden opponents and dead-wall locations are not modeled; there are no calls,
ron, deal-ins, opponent wins, riichi declarations, deposits, or honba. A
no-win result is not a loss of points. Seat and round winds affect scoring.

Use the existing full-hand shanten and agari implementations, including
seven pairs and thirteen orphans. Price actual completed hands, including
the winning tile's dora and closed-tsumo han, using total tsumo receipts.
Do not assign probabilities by normalizing overlapping structural plans.

After the initial discard, select actions using maximum expected points over
the remaining horizon. Actions see only the current hand and remaining pool,
never future draws. A legal tsumo is an available terminal action. Break EV
ties by win probability, then earlier expected wins, then stable tile order.
Every initial discard uses the same initial unseen pool and horizon.

The initial implementation performs exact finite-horizon search with memoized
whole-hand states, admissible shanten pruning, and a configurable work budget.
Without a requested horizon, the search takes s+1 own draws, s being the
lowest shanten any discard leaves (the fewest draws that can win), plus one
to spare when that search fits the budget; the report states the horizon
and why. Work is a deterministic count, so the choice is reproducible. A
requested horizon is searched exactly as asked; an exceeded budget is an
error, never an invented zero or a silently shortened horizon. Browser computation runs in a cancellable worker.

## Geometry and semantics

For each branch store its unconditional path probability p, conditional win
probability q, and conditional expected payoff e. Its winning mass is p*q;
its mean payoff given a win is e/q (zero when q is zero). Thus winning width
times mean-win height equals p*e. Children partition parent probability and
winning mass. Display siblings in descending winning mass with stable ties.

At depth zero, the front face has width P(win by horizon) and height
EV/P(win). Later slices subdivide within each parent's interval, following
draws and selected actions. Branches still developing are amber, completed
wins green, and no-win outcomes slate/red with a zero-height footprint.
An absorbed win extends through later slices. Tooltips identify draw,
discard, actual path probability, winning mass, payoff, and status.
Grouping for display must preserve all probability and EV; it must not
change the policy or numeric analysis. Collapsed nodes say they are grouped.

The default combined width view divides all winning widths by the best
candidate's win probability. Aligned rulers show absolute win probability
and percent of the widest candidate simultaneously. Always accompany this
with a full 0-100% probability strip for wins versus no win. Also provide an
absolute-width mode with a fixed 0-100% main ruler, and a win-detail mode
that hides no-win floor marks but retains the numeric no-win probability.
Handle all-zero win probabilities without division by zero.

Value scaling is linear and shared by all compared candidates. Compare:

- guaranteed mangan: reference 8,000 nondealer / 12,000 dealer;
- guaranteed yakuman: reference 32,000 nondealer / 48,000 dealer;
- automatic: shared maximum terminal payoff, with a nonzero fallback.

Heights may exceed one for fixed reference scales; do not clip tall hands.
Camera/plot framing must accommodate them. Front-face normalized area is
EV / (probability_reference * value_reference), with both references exposed.
Logarithmic heights and independent per-candidate autoscaling are excluded
because they break the area interpretation or cross-candidate comparison.
Provide side-by-side scale previews and an evidence-based recommendation.

## Architecture and deliverables

- A WASM-safe library owns validation, scoring, state search, policy,
  diagnostics, versioned serializable reports, and probability geometry.
- The existing analyze_hand CLI gets a new exact-discard report mode using
  this library, including JSON output. Existing structural/heuristic modes
  keep their separate meaning and compatibility.
- The WASM adapter exports the same request/report contract; no domain policy
  or pricing resides in JavaScript or the CLI.
- A standalone repository demo uses the actual WASM engine, supports inputs,
  horizon, cancellation, hover/focus, pinned comparisons, depth inspection,
  color/status legend, dual rulers, and normalization comparison.
- Document build/run instructions and the integration seam for the future
  shape-analyzer UI (that sibling checkout is absent on this machine).

The old value-layer extraction proposal remains separate: its plan shares
cannot become exact event probabilities by mechanical relocation. Reuse
validated game primitives and introduce the new complete analysis API in the
library; do not expose heuristic plan allocations under the new EV contract.

## Acceptance checks

- Independent tiny-wall enumeration agrees with Bellman values and actions.
- One-draw probabilities equal live winning copies divided by pool size.
- Probability, winning mass, EV, and geometric area are conserved by every
  materialized subdivision, including grouped nodes and all-zero cases.
- Depletion, known tiles, red-five distinctions, dora on the winning tile,
  special hands, dealer scoring, and invalid inputs have regression coverage.
- Search exhaustion is explicit and does not publish partial rankings.
- CLI and browser WASM agree on representative identical inputs.
- Build the browser demo and inspect the actual UI at desktop and narrow
  widths; verify hover/pinning, scales, horizon, errors, and cancellation.
- Compare normalization choices on low-value, mixed-value, and yakuman cases.
