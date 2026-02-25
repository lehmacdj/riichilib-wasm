## 1. Data Structure Refactoring

- [ ] 1.1 Define `TileGroup` and `Node` structs in `libriichi/src/algo/structure.rs`
- [ ] 1.2 Replace `Group` and `Decomposition` with the recursive `TileGroup`
- [ ] 1.3 Update `analyze_hand` return type to `TileGroup`

## 2. Core Logic Implementation

- [ ] 2.1 Implement Goal Distribution Analysis: identify coordinated distributions of (mg, pg) across disjoint tile sets
<!-- RESOLVED: The algorithm reuses the existing 4-way loop
  output. After `analyze_hand` collects all optimal
  (mg_m, pg_m, mg_p, pg_p, mg_s, pg_s, mg_z, pg_z) tuples
  (structure.rs lines 396-436), goal dependency detection
  is:
  1. Collect the set of optimal suit-goal tuples.
  2. For each pair of suits (i, j), project the tuples
     onto (goal_i, goal_j). If the projection contains
     entries where goal_i varies while goal_j compensates,
     suits i and j are goal-dependent.
  3. DSU-union goal-dependent suit pairs.
  This is an equivalence-class analysis on the optimal
  goal distributions, bounded by the number of optimal
  tuples (typically small). Consider adding a sub-task
  "2.1a: Design and unit-test goal-dependency DSU" to
  isolate this logic. -->
- [ ] 2.2 Refactor grouping logic into a recursive function that builds the `TileGroup` tree by identifying maximal independent components (structural + goal)
<!-- RESOLVED: The recursion has two base cases:
  1. Single block: The component has exactly one
     interpretation consisting of one Block. Return
     Node::Block.
  2. Irreducible component: The component has one or more
     interpretations, but ALL interpretations agree that
     every tile is in the same connected component (the
     DSU produces a single group). This means no further
     splitting is possible. Return Node::Group with a
     TileGroup whose views list the distinct block-sets.
  The `2234m` example is case 2: with (mg=0, pg=1, t=1),
  it could be Pair(1)+Ryanmen(2,3) or Pair(2)+Kanchan(1,3)
  etc., but in all interpretations the tiles are entangled
  (overlapping tile usage), so no split is possible. The
  recursion terminates because each level either produces
  a leaf or strictly reduces the tile count per
  component. -->
- [ ] 2.3 Merge suit decomposition and hand analysis into the unified recursive flow
<!-- RESOLVED: 2.3 is the integration step. The dependency
  chain is: 2.1 (goal dependency analysis) and 2.2
  (recursive structural partitioning) are independent
  building blocks. 2.3 combines them: it replaces the
  current `analyze_hand` function body (structure.rs lines
  386-445) with a flow that first runs the 4-way loop,
  then applies goal-dependency grouping (from 2.1) to
  cluster suits, then recursively partitions each cluster
  (from 2.2). Dependencies: 2.3 depends on 2.1 and 2.2.
  Updated task list below reflects this. -->

## 3. CLI and Formatting Update

- [ ] 3.1 Update recursive rendering in `riichi-cli-tools/src/bin/analyze_hand.rs`
- [ ] 3.2 Add indentation or visual indicators for tree depth in CLI output
- [ ] 3.3 Verify rendering of branching complex joints and cross-suit dependencies (e.g., pair switching)

## 4. Testing and Validation

- [ ] 4.1 Update existing tests in `libriichi/src/algo/structure.rs` to match the new tree API
- [ ] 4.2 Add test case for cross-suit pair selection dependency (e.g., `45666p77z`)
<!-- RESOLVED: Use mg=1, pg=1 with hand `45666p77z` (8 tiles,
  so target = 9 tiles, mg = 9/3 = 3, pg = 0 for a full
  hand — but as a fragment test, use mg=1, pg=1). Expected
  tree: a single root TileGroup containing both 45666p and
  77z (goal-dependent because the pair can be 66p or 77z).
  Two views:
  - View 1: 456p (mg=1) + 66p (pg=1) + 77z (isolated)
  - View 2: 456p (mg=1) + 66p (taatsu) + 77z (pg=1)
  The key assertion is that pinzu and honors tiles appear
  in the SAME TileGroup (not split apart). -->
- [ ] 4.3 Verify synergistic grouping behavior for `123789m` (root level split)
<!-- RESOLVED: For 4.3, use hand `123789m456p123s11z`
  (mg=4, pg=1). Expected: 123m and 789m are structurally
  independent (no shared tiles, no overlapping blocks), so
  they split into separate Node::Block children at the
  manzu level.

  Additional test cases to add:
  - [ ] 4.4 Depth > 2 tree: `12345678m456p11z`
    (mg=4, pg=1). Manzu splits into {123,456,78} or
    {12,345,678} etc. — components at depth 1 may
    further split at depth 2. Assert tree depth >= 3.
  - [ ] 4.5 3+ independent components in one suit:
    `123456789m11z` (mg=3, pg=1). Manzu has three
    disjoint shuntsu: 123, 456, 789. Assert 3 separate
    Node::Block children.
  - [ ] 4.6 Complete hand (maximally flat):
    `123m456p789s11122z` (mg=4, pg=1, tenpai). Every
    block is determined. Assert all nodes are
    Node::Block with single interpretations.
  - [ ] 4.7 Empty suits: `1112345678999m1z`
    (mg=4, pg=1). Only manzu and honors have tiles.
    Assert pinzu and souzu contribute no nodes. -->
