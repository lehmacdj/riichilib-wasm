## Why

Everything that turns "which yaku can this hand reach" into "what is that
worth" lives in `riichi-cli-tools/src/bin/analyze_hand.rs` — roughly 1,500 of
its 5,000 lines. `libriichi` stops at `Pricer::yaku_of` and `points()`, so
`libriichi-wasm` can expose shapes and acceptance but cannot answer the
question the CLI exists to answer. The planned web app would have to
reimplement goal enumeration, completion odds, outcome splitting and the whole
admission policy, and the two would drift.

The layer is also carrying bugs that are hard to see from inside a renderer,
because they only show up as numbers that do not add up. Several are listed
below and should be fixed as part of the move rather than carried across.

## What Changes

- Add `libriichi::algo::value`: goals, prices, outcomes, and the ranked
  reading list. See `design.md` for the boundary and the known defects.
- Reduce `analyze_hand.rs` to clap, colour, the token grammar and tree
  rendering.
- Expose the new layer through `libriichi-wasm` alongside `analyzeHand`.

## Capabilities

### New Capabilities
- `hand-value`: pricing a hand's readings and ranking them by expected value,
  independent of how they are displayed.

### Modified Capabilities
- `recursive-hand-decomposition`: unchanged in behaviour; `value` is layered
  on top of it.

## Impact

- Affected code:
  - `libriichi/src/algo/value.rs` (new), `libriichi/src/algo/yaku.rs`,
    `libriichi/src/algo/structure.rs`
  - `riichi-cli-tools/src/bin/analyze_hand.rs`
  - `libriichi-wasm/src/lib.rs`
