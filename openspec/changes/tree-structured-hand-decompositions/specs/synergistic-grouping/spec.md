## ADDED Requirements

### Requirement: Structural Interaction Partitioning
Within a single `view`, the system SHALL partition the set of `Block`s into maximal connected components based on structural interaction. Two blocks interact if they share a tile index or if choosing one changes the optimal shanten contribution of the other.

#### Scenario: Disjoint suit components
- **WHEN** a suit has `123m` and `789m`
- **THEN** they are placed into separate `Node`s because they do not interact structurally

### Requirement: Goal Dependency Partitioning
The system SHALL keep disjoint sets of tiles in the same `TileGroup` if they are goal-dependent. Two sets are goal-dependent if the optimal shanten for the whole group is only achieved by coordinated distributions of the (mg, pg) goal that vary across interpretations.

#### Scenario: Cross-suit pair selection
- **WHEN** a hand has `45666p` and `77z` and needs 1 pair
- **THEN** they are kept in the same `TileGroup` because the pair can be assigned to either the Pinzu or the Honors, and splitting them would lose this dependency
