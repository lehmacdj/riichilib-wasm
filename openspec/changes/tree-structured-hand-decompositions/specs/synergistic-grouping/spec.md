## ADDED Requirements

### Requirement: Structural Interaction Partitioning
Within a single `view`, the system SHALL partition the set of `Block`s into maximal connected components based on structural interaction. Two blocks interact if they share a tile index or if choosing one changes the optimal shanten contribution of the other.

<!-- QUESTION: "choosing one changes the optimal shanten
  contribution of the other" — this is the crux but it's
  vague. In the current code, structural interaction is defined
  purely by tile overlap (the DSU unions tiles within a block).
  The "choosing one changes contribution" criterion is new and
  much harder to check. Can you give a concrete example of two
  blocks that don't share tiles but are still structurally
  dependent by this definition? If no such case exists in
  standard mahjong, simplify the definition to just tile
  overlap. -->

#### Scenario: Disjoint suit components
- **WHEN** a suit has `123m` and `789m`
- **THEN** they are placed into separate `Node`s because they do not interact structurally

<!-- COMMENT: This scenario only tests within-suit splitting.
  Add a scenario for cross-suit independence, which is the more
  common case (e.g., `123m` and `456p` are trivially
  independent). Also add a negative scenario showing tiles that
  *look* disjoint by value but are kept together (if such a
  case exists under the new definition). -->

### Requirement: Goal Dependency Partitioning
The system SHALL keep disjoint sets of tiles in the same `TileGroup` if they are goal-dependent. Two sets are goal-dependent if the optimal shanten for the whole group is only achieved by coordinated distributions of the (mg, pg) goal that vary across interpretations.

<!-- QUESTION: This is the most architecturally significant
  requirement and it fundamentally changes how `analyze_hand`
  works. Currently, `analyze_hand` takes a *fixed* (mg, pg) and
  returns Decompositions where each suit's sub-goals are
  already determined. Goal dependency means some suits' (mg_i,
  pg_i) can't be determined independently.

  In the new design, does `analyze_hand` still take a fixed
  global (mg, pg)? If so, goal dependency detection amounts to:
  "for this global (mg, pg), are there multiple ways to
  distribute sub-goals across suits that all achieve optimal
  shanten?" If yes, the suits involved in the varying
  distributions are goal-dependent.

  This is actually what the current code's 4-way loop already
  discovers — it finds all valid (mg_i, pg_i) distributions.
  The change is that instead of producing separate
  Decompositions for each distribution, you'd group the
  involved suits into a single TileGroup. Is that the right
  reading? If so, state it more concretely. -->

#### Scenario: Cross-suit pair selection
- **WHEN** a hand has `45666p` and `77z` and needs 1 pair
- **THEN** they are kept in the same `TileGroup` because the pair can be assigned to either the Pinzu or the Honors, and splitting them would lose this dependency

<!-- COMMENT: "needs 1 pair" — specify the (mg, pg) goal
  explicitly (e.g., mg=1, pg=1) so the scenario is
  unambiguous.

  Also worth spelling out the before/after: currently this
  would produce TWO Decompositions (one where pinzu gets pg=1
  and honors gets pg=0, and vice versa). In the new design,
  this becomes ONE TileGroup containing both 45666p and 77z
  with two views. Making this concrete would clarify the
  improvement. -->

<!-- QUESTION: Goal dependency seems limited to pair assignment
  (pg distribution). Are there cases where mentsu-goal (mg)
  distribution creates dependencies? E.g., a hand where one
  suit could contribute 2 mentsu or 1 mentsu, forcing another
  suit to compensate. If mg dependencies exist, add a scenario.
  If not, note that goal dependency is effectively "pair
  dependency" to simplify reasoning. -->
