# Synergistic Grouping

## Purpose
The system SHALL group tiles into synergistic units based on structural interaction and goal dependency to represent hand potential accurately and reduce interpretation explosion.

## Requirements

### Requirement: Structural Interaction Partitioning
Within a single `view`, the system SHALL partition the set of `Block`s into maximal connected components based on structural interaction. Two blocks interact if any optimal partition places them in the same connected component via shared tile instances.

#### Scenario: Disjoint suit components
- **WHEN** a suit has `123m` and `789m`
- **THEN** they are placed into separate `Node`s because they do not interact structurally

#### Scenario: Cross-suit structural independence
- **WHEN** a hand contains `123m` and `456p` (different suits, no shared tile indices)
- **THEN** they are placed into separate `Node`s because tiles in different suits never share tile-type indices and thus cannot structurally interact

#### Scenario: Same-suit tiles kept together by overlap
- **WHEN** a suit has `23456m` under goal (mg=1, pg=1)
- **THEN** all five tiles are kept in the same `Node` (not split) because the two optimal partitions ({Shuntsu(1), Ryanmen(4,5)} and {Ryanmen(1,2), Shuntsu(3)}) share tile instances across components — the DSU unions them into one group

### Requirement: Goal Dependency Partitioning
The system SHALL keep disjoint sets of tiles in the same `TileGroup` if they are goal-dependent. Disjoint sets are goal-dependent if multiple distributions of the global (mg, pg) goal across these sets achieve the optimal shanten.

#### Scenario: Cross-suit pair selection
- **WHEN** a hand has `45666p` and `77z` with global goal (mg=1, pg=1)
- **THEN** the tree structure SHALL produce a single `TileGroup` containing both suits with two views:
    - View 1: `[Node for 456p+66p(pair)] + [Node for 77z]`
    - View 2: `[Node for 456p+66p(taatsu)] + [Node for 77z(pair)]`
- **THEN** this collapses two Decompositions into one TileGroup with the pair-assignment ambiguity captured locally.
