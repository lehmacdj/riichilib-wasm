## Why

The current hand interpretation logic uses a flat structure that separates 'hand interpretations' (global combinations) from 'group interpretations' (local synergistic blocks). This creates redundancy and makes it difficult to reason about hands that can be decomposed in multiple fundamentally different ways (e.g., different ways to split a suit into independent connected components). A tree-structured approach will allow for a more natural and comprehensive representation of hand synergies.

<!-- RESOLVED: The current code produces one Decomposition per
  distinct (suit_goals, groups) combination. For a hand like
  23456m23456p23456s1z (mg=3, pg=1), each of the three suits
  independently produces two group interpretations
  ((234)+(56) vs (23)+(456)), which are already captured
  within each Group's `interpretations` field. However, the
  suit-goal distribution itself can vary — each suit could
  independently take (mg=1,pg=0) or (mg=1,pg=1) as long as
  totals match — producing separate Decompositions that
  duplicate the same within-suit ambiguity. The tree approach
  would produce a single root TileGroup with one view
  containing three independent suit-level TileGroups, each
  carrying its own two views locally. This collapses the
  cross-product of suit-goal assignments into a single
  structure when the suits are goal-independent. -->

<!-- RESOLVED: The primary downstream consumer is the CLI
  display in `riichi-cli-tools/src/bin/analyze_hand.rs`, which
  renders interpretations for human review. The current flat
  rendering already shows groups and their interpretations;
  the tree structure would enable indented/hierarchical
  display that makes independent components visually obvious.
  A secondary consumer could be AI evaluation or hand-reading
  tools that benefit from knowing which parts of a hand are
  independent vs entangled. -->

## What Changes

- **Refactor `Decomposition`**: Change from a flat list of groups to a recursive, tree-structured decomposition where a hand (or a subset of tiles) is treated as a group that can be further divided into independent sub-groups.
- **Multiple Decompositions**: Support multiple ways of splitting a group of tiles into sub-groups at any level of the tree.
- **Unified Interpretation Logic**: Merge the concepts of hand and group interpretations into a single recursive structure.
<!-- RESOLVED: Specifically, this eliminates the two-level
  structure where `Decomposition` contains `Vec<Group>` and
  each `Group` contains `Vec<Vec<Block>>` (interpretations).
  In the new design, a single recursive `TileGroup` with
  `views: Vec<Vec<Node>>` replaces both levels. The current
  `Group.interpretations` field becomes the `views` of a
  leaf-level `TileGroup`, and the current `Decomposition`
  (which varies by suit_goals) becomes different `views` at
  the root level. This unifies the "how to partition across
  suits" and "how to interpret within a suit" into one
  recursive mechanism. -->
- **BREAKING**: Change the public API of `analyze_hand` and related data structures to return the new tree-based `Decomposition`.

## Capabilities

### New Capabilities
- `recursive-hand-decomposition`: The ability to recursively decompose a set of tiles into independent sub-groups, supporting multiple branching paths at each level.

### Modified Capabilities
- `synergistic-grouping`: Update the requirements for grouping to support the recursive structure.

## Impact

- `libriichi/src/algo/structure.rs`: Core data structures and `analyze_hand` logic will be fundamentally refactored.
- `riichi-cli-tools/src/bin/analyze_hand.rs`: Formatting and display logic will need to be updated to handle and render the tree structure.

<!-- RESOLVED: `libriichi-wasm` is NOT impacted. Inspecting
  `libriichi-wasm/src/lib.rs`, it does not reference
  `analyze_hand`, `Decomposition`, `Group`, or any types from
  `algo::structure`. The WASM API exposes a different subset
  of libriichi's functionality. -->
