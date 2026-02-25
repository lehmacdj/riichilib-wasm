## 1. Data Structure Refactoring

- [ ] 1.1 Define `TileGroup` and `Node` structs in `libriichi/src/algo/structure.rs`
- [ ] 1.2 Replace `Group` and `Decomposition` with the recursive `TileGroup`
- [ ] 1.3 Update `analyze_hand` return type to `TileGroup`

## 2. Core Logic Implementation

- [ ] 2.1 Implement Goal Distribution Analysis: identify coordinated distributions of (mg, pg) across disjoint tile sets
<!-- QUESTION: This is the hardest task and it's under-specified.
  What is the concrete algorithm? The current code does a brute
  force 4-way join. For cross-suit goal dependency, you'd need
  to check whether multiple (mg_i, pg_i) allocations per suit
  all yield optimal shanten. Is this an equivalence-class
  analysis on the set of optimal goal distributions? Needs a
  clearer description or a sub-task for designing the
  algorithm. -->
- [ ] 2.2 Refactor grouping logic into a recursive function that builds the `TileGroup` tree by identifying maximal independent components (structural + goal)
<!-- QUESTION: What's the recursion's base case beyond "single
  block"? A component with multiple block-level interpretations
  but no further splittable sub-components would also be a base
  case, right? E.g., `234m` has only one interpretation
  (Shuntsu) but `2234m` has two (Pair+Ryanmen vs different
  splits). Clarify the termination condition. -->
- [ ] 2.3 Merge suit decomposition and hand analysis into the unified recursive flow
<!-- COMMENT: This task's relationship to 2.1 and 2.2 is unclear.
  Are 2.1 and 2.2 building blocks consumed by 2.3, or is 2.3
  describing the same work differently? If sequential, mark
  dependencies. If 2.3 is the integration step, say so
  explicitly. -->

## 3. CLI and Formatting Update

- [ ] 3.1 Update recursive rendering in `riichi-cli-tools/src/bin/analyze_hand.rs`
- [ ] 3.2 Add indentation or visual indicators for tree depth in CLI output
- [ ] 3.3 Verify rendering of branching complex joints and cross-suit dependencies (e.g., pair switching)

## 4. Testing and Validation

- [ ] 4.1 Update existing tests in `libriichi/src/algo/structure.rs` to match the new tree API
- [ ] 4.2 Add test case for cross-suit pair selection dependency (e.g., `45666p77z`)
<!-- COMMENT: Specify the (mg, pg) goal and expected tree shape
  for this test case. The tiles alone are sufficient but the
  goal context determines which decompositions are optimal. -->
- [ ] 4.3 Verify synergistic grouping behavior for `123789m` (root level split)
<!-- COMMENT: Same — specify full hand and expected output. Also
  consider adding test cases for:
  - A hand where the tree has depth > 2 (if possible)
  - A hand where a suit splits into 3+ independent components
  - The degenerate case: a complete hand (tenpai/agari) where
    every block is determined and the tree is maximally flat
  - Edge case: a hand with 0 tiles in some suits -->
