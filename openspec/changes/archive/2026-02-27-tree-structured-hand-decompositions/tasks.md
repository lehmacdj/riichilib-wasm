## 1. Data Structure Refactoring

- [x] 1.1 Define `TileGroup` and `Node` structs in `libriichi/src/algo/structure.rs` with `PartialEq + Eq + Hash`
- [x] 1.2 Replace legacy `Group` and `Decomposition` usages with the recursive `TileGroup`
- [x] 1.3 Update `analyze_hand` signature to return a single `TileGroup` tree

## 2. Core Logic Implementation

- [x] 2.1 Implement Goal Dependency Analysis:
    - Identify all `(mg_i, pg_i)` goal tuples for each suit that achieve the global optimal shanten.
    - Cluster suits that have multiple valid tuples which are interdependent (e.g., if Suit A taking the pair forces Suit B to take a mentsu).
- [x] 2.2 Implement Recursive Decomposition Function:
    - Cluster shanten-optimal interpretations by their partition shape.
    - Termination condition: a group cannot be partitioned into independent sub-sets consistently across its interpretations.
- [x] 2.3 Integration: Merge the dependency analysis and recursive decomposition into the `analyze_hand` flow

## 3. CLI and Formatting Update

- [x] 3.1 Implement recursive rendering in `riichi-cli-tools/src/bin/analyze_hand.rs`
- [x] 3.2 Add indentation and tree visual indicators (e.g., `├─`, `└─`) for depth
- [x] 3.3 Verify rendering of branching complex joints (`23456m`) and cross-suit dependencies (`45666p77z`)

## 4. Testing and Validation

- [x] 4.1 Update API tests: ensure `analyze_hand` returns a tree that flattens to the same shanten-optimal results as before
- [x] 4.2 Cross-Suit Test: Verify `45666p77z` with `mg=1, pg=1` produces a root group with two views partitioning the same suit nodes but with different sub-goals
- [x] 4.3 Structural Split Test: Verify `123789m` produces a root view with two nodes at the root level (splitting the suit)
- [x] 4.4 Depth Test: Verify a hand with depth > 2 (if possible) or multiple nested splits
- [x] 4.5 Edge Case Test: Verify behavior for empty suits and complete hands (agari)
