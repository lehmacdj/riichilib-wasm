# Tile EV fractal demo

The demo computes actual Rust/WASM results in a cancellable worker. No server
performs analysis and no hand data leaves the browser.

From this directory, with Node, Rust >=1.88, the `wasm32-unknown-unknown`
target, and `wasm-pack` installed:

```sh
npm ci
npm run build:wasm
npm run dev -- --host 127.0.0.1
```

Open the printed URL with `/fractal.html`. `npm run build` produces both the
fractal and existing structural demos in `dist/`. Generated WASM and build
outputs are ignored. The build helper uses rustup's compiler when available,
avoiding an older Homebrew compiler shadowing it on PATH.

## Use

- Enter a closed 14-tile hand; `0m`, `0p`, `0s` are red fives.
- Hover or keyboard-focus a discard to preview. Click to pin up to three.
- Width defaults to combined absolute/relative probability rulers; switch to
  absolute to reserve the full width for 100% probability.
- Green means a completed win, amber a developing or grouped future. Red
  floor crosses mark zero-payoff no-win branches. The bar below every plot
  always shows the complete win/no-win partition on an absolute 0-100% scale.
- The time control reveals successive own draws. Dashed branches are grouped
  subtrees with exact totals. The plot includes the root at draw zero.
- Compare mangan, yakuman, and automatic value references. Framing expands
  for large payoffs without clipping; all candidates share the same framing.
  Front view makes area comparison easier than the 3D projection.
- Table context accepts winds, indicators, other visible tiles, and an
  optional explicit unseen pool. These three known-tile lists must not
  duplicate each other. Red-five inventory defaults to one per suit.
- Errors return no partial ranking. Cancel terminates the worker. Try a
  shorter horizon, or leave it empty, if an exact search exceeds the
  work/memory budget.

## Shared API and integration

The Rust entry point is `riichi::algo::discard_ev::analyze(&Request)`. The
WASM entry point is `analyzeDiscardEv(requestJson): string`, returning a JSON
report with `schema_version: 3`. Example:

```js
import init, { analyzeDiscardEv } from './ev-pkg/libriichi_wasm.js';
await init();
const report = JSON.parse(analyzeDiscardEv(JSON.stringify({
  hand: '123m123p123s11z45s9m',
  horizon: 2,
  seat: 'S',
  round: 'E',
  dora_indicators: '',
  visible: '',
  red_fives: [1, 1, 1],
  max_work: 5000000,
  max_nodes: 512,
})));
```

`pool` optionally gives an already-filtered unseen tile string. The allowed
horizon is 1-6 own draws. Without one (`null` or absent), the analysis takes
the fewest draws the nearest discard needs to win, plus one to spare when
that search fits `max_work`; the report's `horizon` and `horizon_choice`
say what was searched and why. Exact search is exponential,
with memoization and safe lower-bound pruning. The work limit is 1-10 million
solver calls and the internal cache limit is 150,000 states. Limits are
explicit errors, never zero-valued estimates. `max_nodes` (1-4096 per discard)
only groups the display and cannot alter EV, win probability, or policy.

The report supplies:

- candidates ranked by EV, each with a physical discard ID (0-36), shanten,
  live ukeire tiles, EV, win/no-win probability, conditional mean payoff and
  win draw, and cumulative win probability by draw;
- a flat array of branches, with child indices, depth, draw, chosen discard,
  status, absolute path probability, winning mass, EV contribution, x, and
  (except for a win) the shanten after the chosen discard with its live
  ukeire tiles;
- shared scale references, search diagnostics, and model assumptions.

For a branch, width is `winning_mass / probabilityReference`, height is
`mean_win_points / valueReference`, and left edge is `x / probabilityReference`.
The probability reference is 1 for absolute mode, or the report's best win
probability for combined mode (use 1 when all probabilities are zero). Thus
front area is `ev_contribution / (probabilityReference * valueReference)`.
No future is counted twice. Node IDs index their own candidate's node array.

The worker and rendering code are small, separate adapters. A future
shape-analyzer integration can consume this report without copying any
mahjong rules, policy, scoring, or probability calculations into JavaScript.
The anticipated sibling checkout was not present during implementation.

## CLI

From the repository root:

```sh
cargo run --release -p riichi-cli-tools --bin analyze_hand -- \
  '123m123p123s11z45s9m' --fractal --horizon 2

cargo run --release -p riichi-cli-tools --bin analyze_hand -- \
  '123m123p123s11z45s9m' --fractal --horizon 2 --json
```

Additional options: `--visible`, `--pool`, `--dora`, `--seat`, `--round`,
`--no-red-fives`, `--max-work`, and `--max-nodes`. `--fractal` is distinct
from the existing heuristic `--value` plan report. Legacy value extraction
remains a separate proposal; the new exact model does not inherit its
overlapping plan allocations or assumed 30-fu ron values.

## Validation

```sh
cargo test --release -p libriichi -p riichi-cli-tools
cargo build --release -p riichi-cli-tools --bin analyze_hand
node libriichi-wasm/examples/test_discard_ev.mjs
```

Run these from the repository root after building the WASM package. The last
command compares complete native and WASM reports, including geometry and
actions, on ordinary, red-dora, yakuman, multiple-yakuman, and no-win fixtures.

See `docs/tile-ev-fractal-spec.md` for the design and
`docs/tile-ev-fractal-validation.md` for scale comparisons and verification.
