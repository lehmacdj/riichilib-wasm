## ADDED Requirements

### Requirement: Recursive TileGroup with Views
The system SHALL represent hand analysis as a `TileGroup` containing one or more `views`. Each `view` SHALL be a collection of `Node`s that collectively cover all tiles in the group.

#### Scenario: Hand as root
- **WHEN** `analyze_hand` is called
- **THEN** it returns a `TileGroup` where the first level of views typically partitions the hand into suits

COMMENT: we should be careful that make sure that partitioning into suits isn't a requirement. Additionally, I think the first level of views should partition into smaller groups than suits if there are shapes that don't interact e.g. a hand containing 123789m would just have 123m + 789m at the root level I think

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
