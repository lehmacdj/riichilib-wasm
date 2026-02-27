## MODIFIED Requirements

### Requirement: Recursive TileGroup with Views
The system SHALL represent hand analysis as a recursive `TileGroup` structure. To prevent redundancy, a `TileGroup` SHALL only exist if it contains multiple alternative `views`. If a set of tiles has only a single shanten-optimal interpretation (partitioning into blocks), its constituent `Node`s SHALL be returned directly to the parent's `view`.

#### Scenario: Redundancy avoidance
- **WHEN** a group like `123789m` is analyzed
- **THEN** it does NOT produce a `Node::Group` for the suit, but instead returns two `Node::Block`s (`123m` and `789m`) directly to the root view
