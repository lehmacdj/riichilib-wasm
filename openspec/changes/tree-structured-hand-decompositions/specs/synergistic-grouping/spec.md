## ADDED Requirements

### Requirement: Independent component partitioning
Within a single `view`, the system SHALL partition the set of `Block`s into maximal connected components. Two blocks are connected if choosing one affects the validity, count, or cost of the other (e.g., they overlap or share a tile index).

#### Scenario: Disjoint suit components
- **WHEN** a suit has `123m` and `789m`
- **THEN** they are placed into separate `Node`s because they do not structurally interact

### Requirement: Branching at disagreement points
The system SHALL create alternative `views` at the highest possible level where interpretations disagree on the partitioning of tiles into connected components.

#### Scenario: Disagreeing partition points
- **WHEN** one interpretation sees `234+56` and another sees `23+456`
- **THEN** the parent `TileGroup` creates two views because the connected components (`{2,3,4}` vs `{4,5,6}`) overlap and thus disagree on the independent boundaries
