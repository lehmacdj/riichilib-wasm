# Recursive Hand Decomposition

## Purpose
The system SHALL represent hand analysis as a recursive `TileGroup` structure to capture hierarchical and branching shanten-optimal interpretations efficiently.

## Requirements

### Requirement: Recursive TileGroup with Views
The system SHALL represent hand analysis as a `TileGroup` containing one or more `views`. Each `view` SHALL be a partition of the TileGroup's tiles — the union of all Node tile-type multisets in a view SHALL equal the TileGroup's tile-type multiset, and they SHALL be pairwise disjoint (no tile instance appears in more than one Node).

#### Scenario: Hand as root
- **WHEN** `analyze_hand(tiles, mg, pg)` is called
- **THEN** it returns a `TileGroup` where the first level of views partitions the hand into its largest independent components, regardless of suit boundaries

### Requirement: Branching through alternative views
A `TileGroup` SHALL support multiple alternative `views` when the tiles can be partitioned or interpreted in different shanten-optimal ways.

#### Scenario: Overlapping splits in complex joints
- **WHEN** 23456m has sub-goal (mg=1, pg=1)
- **THEN** the parent `TileGroup` contains two views:
    - View 1: `[Node::Block(Shuntsu(1)), Node::Block(Ryanmen(4,5))]`
    - View 2: `[Node::Block(Ryanmen(1,2)), Node::Block(Shuntsu(3))]`

### Requirement: Node types
A `Node` SHALL be either a `Group` (recursion) or a `Block` (base case).

#### Scenario: Stable block as leaf
- **WHEN** an interpretation identifies a single independent block (e.g., `123m`)
- **THEN** it is represented as a `Node::Block`

#### Scenario: Irreducible multi-interpretation component
- **WHEN** a component like `111m` has multiple optimal interpretations (e.g., Kotsu(0) vs Pair(0)+Isolated(0) under a goal like mg=0, pg=1) but all interpretations keep all tiles entangled (the DSU produces one group)
- **THEN** it is represented as a `Node::Group` containing a `TileGroup` with tiles=[0,0,0] and two views:
  view 1 = [Node::Block(Kotsu(0))],
  view 2 = [Node::Block(Pair(0)), Node::Block(Isolated(0))]
