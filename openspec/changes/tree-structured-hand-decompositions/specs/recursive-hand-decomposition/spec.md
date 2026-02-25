## ADDED Requirements

### Requirement: Recursive TileGroup with Views
The system SHALL represent hand analysis as a `TileGroup` containing one or more `views`. Each `view` SHALL be a collection of `Node`s that collectively cover all tiles in the group.

<!-- QUESTION: "collectively cover all tiles" — does this mean
  the nodes' tiles are a *partition* (disjoint + exhaustive) of
  the TileGroup's tiles? Or can nodes overlap? The design says
  "independent components" which implies partition, but state it
  as a formal invariant: the union of all Node tile sets in a
  view SHALL equal the TileGroup's tile set, and they SHALL be
  pairwise disjoint. -->

#### Scenario: Hand as root
- **WHEN** `analyze_hand` is called
- **THEN** it returns a `TileGroup` where the first level of views partitions the hand into its largest independent components, regardless of suit boundaries

<!-- QUESTION: What are the new parameters for `analyze_hand`?
  The current signature is `analyze_hand(tiles: &[u8; 34],
  mg: u8, pg: u8) -> Vec<Decomposition>`. The new return type
  is `TileGroup`, but the function takes (mg, pg) as input.
  Since the tree now contains sub-goals internally, does the
  API still take (mg, pg)? Or does it return all possible
  (mg, pg) assignments? Specify the new function signature. -->

### Requirement: Branching through alternative views
A `TileGroup` SHALL support multiple alternative `views` when the tiles can be partitioned or interpreted in different shanten-optimal ways.

#### Scenario: Overlapping splits in complex joints
- **WHEN** a group like `23456m` can be seen as `(234)+(56)` or `(23)+(456)`
- **THEN** the `TileGroup` contains two views, each partitioning the tiles into different sub-groups

<!-- COMMENT: This scenario is under-specified. 23456m in
  isolation isn't a valid hand — what (mg, pg) goal is assumed?
  With (mg=1, pg=0, t=1): (234)+(56) costs 1 and (23)+(456)
  costs 1, both optimal. But with (mg=1, pg=1): (234)+(56) is
  not split the same way. Spell out the full context (goal,
  expected shanten) to make this unambiguous. -->

<!-- QUESTION: In the current code, `23456m` with
  (mg=1, pg=0, t=1) produces a *single* Group with two
  interpretations. The new design would produce a TileGroup
  with two *views*, each containing two Nodes. This is
  structurally different — the current approach says "these
  tiles are entangled, here are two readings"; the new approach
  says "here are two ways to *separate* these tiles". Are these
  semantically equivalent for downstream consumers? The current
  representation seems more compact — what do we gain from
  splitting into separate Nodes? -->

### Requirement: Node types
A `Node` SHALL be either a `Group` (recursion) or a `Block` (base case).

#### Scenario: Stable block as leaf
- **WHEN** an interpretation identifies a single independent block (e.g., `123m`)
- **THEN** it is represented as a `Node::Block`

<!-- COMMENT: Add a scenario for the intermediate case: a
  component with multiple block-level interpretations that
  cannot be further split. E.g., `111m` could be
  Kotsu(0) or Pair(0)+Isolated(0). This would be a
  Node::Group with a single-level TileGroup containing two
  views, each with one or more Block nodes. Without this
  scenario, the spec only covers the two extremes (single
  block leaf vs multi-node split). -->
