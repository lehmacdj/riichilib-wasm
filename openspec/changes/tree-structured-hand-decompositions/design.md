## Context

The current `analyze_hand` implementation returns a flat list of `Decomposition`s. This design fails to capture the recursive nature of Mahjong hands, where a suit might be splittable into independent components in multiple different ways depending on the chosen interpretation.

## Goals / Non-Goals

**Goals:**
- Unify 'hand' and 'group' into a single recursive `TileGroup` structure.
- Represent ambiguity as multiple `views` of a `TileGroup`.
- Each `view` is a collection of `Node`s, which are either sub-groups or primitive `Block`s.
- Maintain synergistic grouping by only splitting tiles into sub-groups if they are both structurally and goal-independent.

## Decisions

### 1. Data Structure: The Recursive Tree
We will use a recursive structure where a `TileGroup` represents a set of tiles and their possible interpretations.

```rust
pub struct TileGroup {
    pub tiles: Vec<u8>,        // Global indices
    pub views: Vec<Vec<Node>>, // Multiple optimal ways to interpret these tiles
}

pub enum Node {
    Group(Box<TileGroup>), // A sub-problem that can be further decomposed
    Block(Block),          // A leaf-level Mahjong block
}
```

<!-- QUESTION: `tiles: Vec<u8>` — are these global tile indices
  (0..34 tile types) or instance indices (accounting for
  duplicates)? The current `Group.tiles` uses global indices
  with repetition (e.g., [10, 10] for two 2p). Clarify which
  convention this follows. -->

<!-- COMMENT: Consider whether `TileGroup` needs to carry its
  (mg, pg) sub-goal. The current `Decomposition` stores
  `suit_goals` and the design's step 2.4 mentions "local
  goals", but the struct doesn't have a field for them. Without
  it, a consumer can't tell *why* two components were kept
  together (goal dependency) vs split apart. -->

<!-- QUESTION: Should `Node` derive `PartialEq + Eq + Hash`?
  The current code deduplicates via `HashSet<Decomposition>`.
  If `TileGroup`/`Node` aren't hashable, dedup strategy needs
  to change — worth noting explicitly. -->

### 2. The Decomposition Algorithm
- **Input**: A set of tiles and a structural goal (mg, pg).
- **Process**:
    1. **Bottom-Up Discovery**: Find all sets of `Block`s that achieve the goal with optimal shanten.
    2. **Dependency Analysis**: Identify "Independent Components". Two sets of tiles are dependent if:
        - **Overlap**: An interpretation uses a block that spans both sets (e.g., `23456m`).
        - **Goal Interaction**: The optimal shanten requires a specific distribution of the (mg, pg) goals between the sets that varies across interpretations (e.g., `45666p77z` where the pair can be in either suit).
    <!-- QUESTION: Step 2 currently runs *within* a single suit
      (the existing DSU-based `group_partitions`). But "Goal
      Interaction" is cross-suit — the 45666p/77z example spans
      pinzu and honors. How do you propose to detect cross-suit
      goal dependency in practice? The current code enumerates
      all (mg,pg) tuples per suit independently and only
      combines them at the `analyze_hand` level via the 4-way
      nested loop. The design needs to spell out the concrete
      algorithm for cross-suit dependency detection. -->
    3. **Recursive Partitioning**:
        - Partition the tiles into the largest possible independent components.
        - If all interpretations agree on a partition, the `TileGroup` has a single `view`.
        - If interpretations disagree on how to partition (e.g., `234+56` vs `23+456`), the `TileGroup` branches into multiple `views`.
    <!-- COMMENT: "Largest possible independent components" is the
      right instinct, but the algorithm for computing them when
      interpretations *disagree* on the partition isn't
      described. Currently the DSU unions across all
      interpretations — which gives a single partition (the
      coarsest one consistent with all interpretations). If you
      want multiple views with *different* partitions, you'd
      need to cluster interpretations by partition shape first,
      then present each cluster as a separate view. Worth making
      this two-phase approach explicit. -->
    4. **Node Construction**:
        - Each component in a view forms a `Node`.
        - If a component has only one possible interpretation and it's a single block, it's a `Node::Block`.
        - Otherwise, it's a `Node::Group` containing the subset of tiles and its local goals.
    <!-- COMMENT: What about the case where a component has
      multiple interpretations but they all consist of the same
      blocks in different orders? E.g., a partition that yields
      [Shuntsu(0), Shuntsu(3)] in two orderings. Is that one
      view or two? The current code sorts blocks to canonicalize
      — confirm the tree approach does likewise. -->
- **Output**: A `TileGroup` representing the entire hand.

### 3. Global Decomposition Logic
The root `TileGroup` partitions the hand into its "Goal-Independent Synergistic Clusters". 
- This prevents the "interpretation explosion" where a hand with many ambiguous suits creates a massive flat list. 
- Instead, each suit/cluster contains its own ambiguity locally.

## Risks / Trade-offs

- **[Risk] Redundancy** → Mitigation: By partitioning into *maximal* independent components, we ensure that ambiguity is contained at the lowest possible level in the tree.

<!-- COMMENT: Missing risk — **Complexity/Performance**. The
  current 4-way nested loop in `analyze_hand` is already O(n^4)
  over suit decompositions. Adding cross-suit dependency
  detection and recursive partitioning on top could blow up.
  Consider adding a performance risk with mitigation (e.g.,
  "in practice, cross-suit goal dependencies are rare and
  limited to pair assignment"). -->

<!-- COMMENT: Missing risk — **Testability / Debuggability**. A
  recursive tree is harder to assert against in tests than a
  flat list. The current tests use simple pattern matching on
  `groups` and `tiles`. Consider describing how tests will
  assert structural properties of the tree (e.g., a helper that
  flattens the tree for comparison). -->
