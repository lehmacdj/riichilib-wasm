## ADDED Requirements

### Requirement: Structural Interaction Partitioning
Within a single `view`, the system SHALL partition the set of `Block`s into maximal connected components based on structural interaction. Two blocks interact if they share a tile index or if choosing one changes the optimal shanten contribution of the other.

<!-- RESOLVED: In the current code (structure.rs,
  `group_partitions` lines 294-384), structural interaction
  is defined purely by tile-instance overlap via the DSU:
  tiles within the same block are unioned, and the DSU is
  run across ALL optimal partitions. Two blocks that share
  no tile instances are never unioned and thus never
  co-grouped.

  No example exists in standard mahjong where two blocks
  share zero tiles but are structurally dependent. The
  "choosing one changes contribution" phrasing was
  aspirational but has no concrete realization. Simplify
  the requirement to: "Two blocks interact if any
  optimal partition places them in the same connected
  component via shared tile instances." This matches
  the existing DSU-based implementation exactly. -->

#### Scenario: Disjoint suit components
- **WHEN** a suit has `123m` and `789m`
- **THEN** they are placed into separate `Node`s because they do not interact structurally

#### Scenario: Cross-suit structural independence
- **WHEN** a hand contains `123m` and `456p` (different
  suits, no shared tile indices)
- **THEN** they are placed into separate `Node`s because
  tiles in different suits never share tile-type indices
  and thus cannot structurally interact

#### Scenario: Same-suit tiles kept together by overlap
- **WHEN** a suit has `23456m` under goal (mg=1, pg=1)
- **THEN** all five tiles are kept in the same `Node`
  (not split) because the two optimal partitions
  ({Shuntsu(1), Ryanmen(4,5)} and {Ryanmen(1,2),
  Shuntsu(3)}) share tile instances across components —
  the DSU unions them into one group

### Requirement: Goal Dependency Partitioning
The system SHALL keep disjoint sets of tiles in the same `TileGroup` if they are goal-dependent. Two sets are goal-dependent if the optimal shanten for the whole group is only achieved by coordinated distributions of the (mg, pg) goal that vary across interpretations.

<!-- RESOLVED: Yes, that reading is correct. `analyze_hand`
  still takes a fixed global (mg, pg). Goal dependency
  detection works as follows:

  1. The existing 4-way loop (structure.rs lines 396-436)
     collects all optimal suit-goal distributions:
     {(mg_m, pg_m, mg_p, pg_p, mg_s, pg_s, mg_z, pg_z)}
     where each achieves global optimal shanten.
  2. If there exist two tuples that differ in suit i's
     goal AND suit j's goal (while achieving the same
     total), suits i and j are goal-dependent.
  3. Instead of producing separate Decompositions for
     each optimal distribution, goal-dependent suits are
     grouped into a single TileGroup. Each distinct
     goal distribution for that group becomes a separate
     view within the TileGroup.

  The architectural change is: the 4-way loop's output
  is no longer the final result but an intermediate step.
  Its role shifts from "enumerate all flat decompositions"
  to "discover goal dependencies and feed the recursive
  tree builder". -->

#### Scenario: Cross-suit pair selection
- **WHEN** a hand has `45666p` and `77z` and needs 1 pair
- **THEN** they are kept in the same `TileGroup` because the pair can be assigned to either the Pinzu or the Honors, and splitting them would lose this dependency

<!-- RESOLVED: Updated scenario with explicit goal and
  before/after comparison. The scenario should read:

  "WHEN a hand has 45666p and 77z with global goal
  (mg=1, pg=1)..."

  Before (current code): Two Decompositions:
  - D1: suit_goals pinzu=(1,1) honors=(0,0):
    Groups: {456p Shuntsu + 66p Pair} + {7z Isolated,
    7z Isolated}
  - D2: suit_goals pinzu=(1,0) honors=(0,1):
    Groups: {456p Shuntsu + 6p Isolated + 6p Isolated}
    + {77z Pair}

  After (tree design): One root TileGroup containing
  both 45666p and 77z tiles. Two views:
  - View 1: [Node for 456p+66p(pair)] + [Node for 77z]
  - View 2: [Node for 456p+66p(taatsu)] + [Node for
    77z(pair)]
  This collapses two Decompositions into one TileGroup
  with the pair-assignment ambiguity captured locally. -->

<!-- RESOLVED: Yes, mg dependencies do exist. Consider a
  hand like `12345m 12345p 111z` with global goal
  (mg=3, pg=1). Manzu could contribute mg=2 (two shuntsu)
  or mg=1 (one shuntsu + taatsu), with pinzu compensating
  inversely. Both distributions can achieve the same
  optimal shanten, making manzu and pinzu mg-dependent.

  However, mg dependencies are rarer than pg dependencies
  because:
  1. Each suit's mg contribution is more constrained by
     its tile count (you can't form more mentsu than
     tiles allow).
  2. The pair goal (pg) is binary (0 or 1), so it's
     more frequently "traded" between suits.

  For practical purposes, goal dependency is dominated
  by pair assignment, but the implementation should
  handle mg dependencies correctly using the general
  algorithm (DSU over suits with varying goal
  allocations). -->
