## Why

The current hand interpretation logic uses a flat structure that separates 'hand interpretations' (global combinations) from 'group interpretations' (local synergistic blocks). This creates redundancy and makes it difficult to reason about hands that can be decomposed in multiple fundamentally different ways (e.g., different ways to split a suit into independent connected components). A tree-structured approach will allow for a more natural and comprehensive representation of hand synergies.

<!-- QUESTION: Can you quantify the redundancy problem? For instance,
  how many Decompositions does the current code produce for a
  hand like 23456m23456p23456s1z vs how many the tree approach
  would produce? A concrete before/after would make the
  motivation more compelling. -->

<!-- QUESTION: The "Why" focuses on representational elegance, but
  what is the *downstream consumer* of this richer structure?
  Is it the CLI display? An AI evaluation? Knowing the consumer
  helps judge whether the added complexity pays for itself. -->

## What Changes

- **Refactor `Decomposition`**: Change from a flat list of groups to a recursive, tree-structured decomposition where a hand (or a subset of tiles) is treated as a group that can be further divided into independent sub-groups.
- **Multiple Decompositions**: Support multiple ways of splitting a group of tiles into sub-groups at any level of the tree.
- **Unified Interpretation Logic**: Merge the concepts of hand and group interpretations into a single recursive structure.
<!-- COMMENT: "Unified Interpretation Logic" is vague. In the current
  code, `Decomposition` already bundles groups with their
  interpretations. Clarify what *specifically* is being unified
  — is it eliminating the separate `Group.interpretations`
  field in favor of recursive `views`? That would be clearer. -->
- **BREAKING**: Change the public API of `analyze_hand` and related data structures to return the new tree-based `Decomposition`.

## Capabilities

### New Capabilities
- `recursive-hand-decomposition`: The ability to recursively decompose a set of tiles into independent sub-groups, supporting multiple branching paths at each level.

### Modified Capabilities
- `synergistic-grouping`: Update the requirements for grouping to support the recursive structure.

## Impact

- `libriichi/src/algo/structure.rs`: Core data structures and `analyze_hand` logic will be fundamentally refactored.
- `riichi-cli-tools/src/bin/analyze_hand.rs`: Formatting and display logic will need to be updated to handle and render the tree structure.

<!-- QUESTION: Is `libriichi-wasm` also impacted? The CLAUDE.md
  mentions it exposes a WASM fragment of libriichi. If
  `analyze_hand` or `Decomposition` are part of the WASM API,
  that's another breaking surface. -->
