## ADDED Requirements

### Requirement: Recursive TileGroup with Views
The system SHALL represent hand analysis as a `TileGroup` containing one or more `views`. Each `view` SHALL be a collection of `Node`s that collectively cover all tiles in the group.

#### Scenario: Hand as root
- **WHEN** `analyze_hand` is called
- **THEN** it returns a `TileGroup` where the first level of views partitions the hand into its largest independent components, regardless of suit boundaries

### Requirement: Branching through alternative views
A `TileGroup` SHALL support multiple alternative `views` when the tiles can be partitioned or interpreted in different shanten-optimal ways.

#### Scenario: Overlapping splits in complex joints
- **WHEN** a group like `23456m` can be seen as `(234)+(56)` or `(23)+(456)`
- **THEN** the `TileGroup` contains two views, each partitioning the tiles into different sub-groups

### Requirement: Node types
A `Node` SHALL be either a `Group` (recursion) or a `Block` (base case).

#### Scenario: Stable block as leaf
- **WHEN** an interpretation identifies a single independent block (e.g., `123m`)
- **THEN** it is represented as a `Node::Block`
