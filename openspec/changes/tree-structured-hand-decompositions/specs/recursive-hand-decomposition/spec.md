## ADDED Requirements

### Requirement: Recursive TileGroup with Views
The system SHALL represent hand analysis as a `TileGroup` containing one or more `views`. Each `view` SHALL be a collection of `Node`s that collectively cover all tiles in the group.

<!-- RESOLVED: Yes, this means a strict partition. The
  requirement should be strengthened to: "Each view SHALL
  be a partition of the TileGroup's tiles — the union of
  all Node tile-type multisets in a view SHALL equal the
  TileGroup's tile-type multiset, and they SHALL be
  pairwise disjoint (no tile instance appears in more
  than one Node)." This matches the current behavior of
  `group_partitions()` (structure.rs), where the DSU
  assigns each tile instance to exactly one group. -->

#### Scenario: Hand as root
- **WHEN** `analyze_hand` is called
- **THEN** it returns a `TileGroup` where the first level of views partitions the hand into its largest independent components, regardless of suit boundaries

<!-- RESOLVED: The API should still take (mg, pg) as input.
  The current signature `analyze_hand(tiles: &[u8; 34],
  mg: u8, pg: u8) -> Vec<Decomposition>` becomes
  `analyze_hand(tiles: &[u8; 34], mg: u8, pg: u8)
  -> TileGroup`. The caller specifies the global goal;
  the tree internally represents how that global goal is
  distributed across sub-components (via the recommended
  `goal: Option<(u8, u8)>` field on TileGroup). The
  function still needs (mg, pg) to compute optimal
  shanten and filter decompositions, just as the current
  code does (structure.rs line 387). -->

### Requirement: Branching through alternative views
A `TileGroup` SHALL support multiple alternative `views` when the tiles can be partitioned or interpreted in different shanten-optimal ways.

#### Scenario: Overlapping splits in complex joints
- **WHEN** a group like `23456m` can be seen as `(234)+(56)` or `(23)+(456)`
- **THEN** the `TileGroup` contains two views, each partitioning the tiles into different sub-groups

<!-- RESOLVED: The scenario should specify (mg=1, pg=1) as
  the sub-goal for this suit component. Under this goal,
  the existing test `test_23456m_combined` (structure.rs
  line 453) uses `analyze_hand(&hand("23456m"), 1, 1)` and
  confirms the tiles are a combined group. The two
  interpretations are: {Shuntsu(1), Ryanmen(4,5)} and
  {Ryanmen(1,2), Shuntsu(3)}. With mg=1 pg=1, both
  achieve optimal shanten. The scenario should read:
  "WHEN 23456m has sub-goal (mg=1, pg=1)..." -->

<!-- RESOLVED: These are NOT semantically equivalent, and
  that's actually the point. In the current code, 23456m
  with (mg=1, pg=1) produces one Group with two
  interpretations: {[234m]+(56m)} and {(23m)+[456m]}. The
  tiles are marked as entangled (single group). In the
  tree design, this becomes a TileGroup with two views:
  view 1 has [Node::Block(Shuntsu(1)), Node::Block(
  Ryanmen(4,5))], view 2 has [Node::Block(Ryanmen(1,2)),
  Node::Block(Shuntsu(3))]. The gain is that within each
  view, the Nodes are independent — a consumer can
  reason about each Node separately. The current flat
  approach conflates "these tiles are sometimes entangled"
  with "these tiles are always entangled". However, for
  cases where ALL interpretations keep tiles entangled
  (e.g., 2234m), the TileGroup would have a single view
  with one Node::Group — preserving the entanglement
  information. -->

### Requirement: Node types
A `Node` SHALL be either a `Group` (recursion) or a `Block` (base case).

#### Scenario: Stable block as leaf
- **WHEN** an interpretation identifies a single independent block (e.g., `123m`)
- **THEN** it is represented as a `Node::Block`

#### Scenario: Irreducible multi-interpretation component
- **WHEN** a component like `111m` has multiple optimal
  interpretations (e.g., Kotsu(0) vs Pair(0)+Isolated(0)
  under a goal like mg=0, pg=1) but all interpretations
  keep all tiles entangled (the DSU produces one group)
- **THEN** it is represented as a `Node::Group` containing
  a `TileGroup` with tiles=[0,0,0] and two views:
  view 1 = [Node::Block(Kotsu(0))],
  view 2 = [Node::Block(Pair(0)), Node::Block(Isolated(0))]

<!-- NOTE: This scenario was added per the review comment
  to cover the intermediate case between a single-block
  leaf and a multi-node structural split. It confirms
  that Node::Group is used whenever multiple
  interpretations exist, even at the leaf level. -->
