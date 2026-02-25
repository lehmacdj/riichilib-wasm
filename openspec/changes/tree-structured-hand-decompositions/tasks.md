## 1. Data Structure Refactoring

- [ ] 1.1 Define `TileGroup` and `Node` structs in `libriichi/src/algo/structure.rs`
- [ ] 1.2 Replace `Group` and `Decomposition` with the recursive `TileGroup`
- [ ] 1.3 Update `analyze_hand` return type to `TileGroup`

## 2. Core Logic Implementation

- [ ] 2.1 Implement Goal Distribution Analysis: identify coordinated distributions of (mg, pg) across disjoint tile sets
- [ ] 2.2 Refactor grouping logic into a recursive function that builds the `TileGroup` tree by identifying maximal independent components (structural + goal)
- [ ] 2.3 Merge suit decomposition and hand analysis into the unified recursive flow

## 3. CLI and Formatting Update

- [ ] 3.1 Update recursive rendering in `riichi-cli-tools/src/bin/analyze_hand.rs`
- [ ] 3.2 Add indentation or visual indicators for tree depth in CLI output
- [ ] 3.3 Verify rendering of branching complex joints and cross-suit dependencies (e.g., pair switching)

## 4. Testing and Validation

- [ ] 4.1 Update existing tests in `libriichi/src/algo/structure.rs` to match the new tree API
- [ ] 4.2 Add test case for cross-suit pair selection dependency (e.g., `45666p77z`)
- [ ] 4.3 Verify synergistic grouping behavior for `123789m` (root level split)
