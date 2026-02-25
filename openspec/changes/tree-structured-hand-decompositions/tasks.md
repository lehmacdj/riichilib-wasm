## 1. Data Structure Refactoring

- [ ] 1.1 Define `TileGroup` struct in `libriichi/src/algo/structure.rs`
- [ ] 1.2 Replace `Group` and `Decomposition` with `TileGroup`
- [ ] 1.3 Update `analyze_hand` return type to `TileGroup`

## 2. Core Logic Implementation

- [ ] 2.1 Refactor grouping logic into a recursive function that builds the `TileGroup` tree
- [ ] 2.2 Implement the splitting logic that identifies consistent independence boundaries across interpretations
- [ ] 2.3 Merge suit decomposition and hand analysis into the recursive flow
    - COMMENT: I'm not sure this makes sense as a separate step

## 3. CLI and Formatting Update

- [ ] 3.1 Update recursive rendering in `riichi-cli-tools/src/bin/analyze_hand.rs`
- [ ] 3.2 Add indentation or visual indicators for tree depth in CLI output
- [ ] 3.3 Verify rendering of complex joints and alternative splits

## 4. Testing and Validation

- [ ] 4.1 Update existing tests in `libriichi/src/algo/structure.rs` to match the new tree API
- [ ] 4.2 Add test case for multiple branching decompositions at the suit level
- [ ] 4.3 Verify synergistic grouping behavior for `23456m` in the new structure
