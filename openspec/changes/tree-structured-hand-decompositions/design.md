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

<!-- RESOLVED: These are global tile-type indices (0..34),
  with repetition for duplicates — the same convention as
  the current `Group.tiles`. In structure.rs,
  `group_partitions()` builds `tiles_list` by repeating
  each tile-type index according to its count (lines
  370-372). The comment "Global indices" on the struct
  field is correct but should say "Global tile-type indices
  (0..34), repeated per copy". -->

<!-- RESOLVED: Yes, `TileGroup` should carry its (mg, pg)
  sub-goal. The current `Decomposition.suit_goals` stores
  `[(u8, u8); 4]` — one (mg, pg) per suit. In the tree
  design, each non-leaf `TileGroup` should store the
  (mg, pg) that its children must collectively achieve.
  Without this, a consumer cannot reconstruct why two
  components are goal-dependent (they share a variable
  pg allocation) vs goal-independent (each has a fixed
  allocation). Recommend adding `goal: Option<(u8, u8)>`
  to `TileGroup`, where `None` means the goal is implicit
  from the blocks (leaf level). -->

<!-- RESOLVED: Yes, `Node` and `TileGroup` should derive
  `PartialEq + Eq + Hash`. The current code derives these
  on `Block`, `Partition`, `Group`, and `Decomposition`
  (structure.rs lines 5, 53, 65, 119) and uses
  `HashSet<Decomposition>` for dedup (line 394) and
  `HashSet<Partition>` (line 168). The tree approach should
  follow the same pattern. Since `Vec` implements `Hash`
  when its elements do, and `Box<T>` implements `Hash` when
  `T` does, deriving these traits on `TileGroup` and `Node`
  is straightforward as long as `Block` retains its
  existing derives. -->

### 2. The Decomposition Algorithm
- **Input**: A set of tiles and a structural goal (mg, pg).
- **Process**:
    1. **Bottom-Up Discovery**: Find all sets of `Block`s that achieve the goal with optimal shanten.
    2. **Dependency Analysis**: Identify "Independent Components". Two sets of tiles are dependent if:
        - **Overlap**: An interpretation uses a block that spans both sets (e.g., `23456m`).
        - **Goal Interaction**: The optimal shanten requires a specific distribution of the (mg, pg) goals between the sets that varies across interpretations (e.g., `45666p77z` where the pair can be in either suit).
    <!-- RESOLVED: Cross-suit goal dependency detection can
      reuse the existing 4-way loop's results. The current
      `analyze_hand` (structure.rs lines 386-445) iterates
      all (mg_i, pg_i) combinations across 4 suits and
      collects those achieving optimal shanten. Goal
      dependency between two suits exists when their
      (mg_i, pg_i) allocations are not independently
      determined — i.e., there exist two optimal
      decompositions where suit A has different (mg, pg)
      values while suit B compensates. Concretely:
      1. Collect all optimal suit-goal tuples from the
         4-way loop.
      2. For each pair of suits, check if the set of
         their (mg_i, pg_i) values varies while the
         other suits' values are held fixed. If so,
         the pair is goal-dependent.
      3. Use a DSU to union goal-dependent suits.
      In practice, this is almost always limited to
      pair (pg) assignment since mg distributions are
      more constrained by tile counts. -->
    3. **Recursive Partitioning**:
        - Partition the tiles into the largest possible independent components.
        - If all interpretations agree on a partition, the `TileGroup` has a single `view`.
        - If interpretations disagree on how to partition (e.g., `234+56` vs `23+456`), the `TileGroup` branches into multiple `views`.
    <!-- RESOLVED: The algorithm should be two-phase:
      Phase 1 — Cluster interpretations by partition
      shape. Two interpretations have the same "partition
      shape" if, when you run the DSU on each individually,
      they produce the same connected components. Group
      interpretations into clusters sharing a partition
      shape.
      Phase 2 — If all clusters agree (single partition
      shape), the TileGroup has one view with the shared
      partition. If clusters disagree, each distinct
      partition shape becomes a separate view. Within each
      view, the sub-components are recursed into as
      TileGroups carrying only the interpretations from
      that cluster. This is analogous to the current DSU
      approach (structure.rs `group_partitions`, lines
      294-384) but run per-cluster rather than globally. -->
    4. **Node Construction**:
        - Each component in a view forms a `Node`.
        - If a component has only one possible interpretation and it's a single block, it's a `Node::Block`.
        - Otherwise, it's a `Node::Group` containing the subset of tiles and its local goals.
    <!-- RESOLVED: This is one view, not two. The current code
      canonicalizes by sorting blocks — `backtrack()` inserts
      sorted blocks into `Partition` (structure.rs line 207:
      `blocks.sort()`), and `group_partitions()` also sorts
      each group's blocks (line 365: `group_blocks.sort()`).
      The tree approach must do likewise: before comparing
      or deduplicating interpretations, sort the blocks
      within each interpretation. This ensures that
      [Shuntsu(0), Shuntsu(3)] and [Shuntsu(3), Shuntsu(0)]
      are treated as identical. -->
- **Output**: A `TileGroup` representing the entire hand.

### 3. Global Decomposition Logic
The root `TileGroup` partitions the hand into its "Goal-Independent Synergistic Clusters". 
- This prevents the "interpretation explosion" where a hand with many ambiguous suits creates a massive flat list. 
- Instead, each suit/cluster contains its own ambiguity locally.

## Risks / Trade-offs

- **[Risk] Redundancy** → Mitigation: By partitioning into *maximal* independent components, we ensure that ambiguity is contained at the lowest possible level in the tree.

- **[Risk] Complexity/Performance** → The current 4-way
  nested loop in `analyze_hand` is already O(n^4) over suit
  decompositions. Cross-suit dependency detection adds a
  post-processing pass over the collected optimal
  decompositions, and recursive partitioning adds per-cluster
  DSU passes. Mitigation: cross-suit goal dependencies are
  rare in practice and almost exclusively involve pair (pg)
  assignment. The recursion depth is bounded by the number of
  independent components (at most ~4 suits x a few components
  each). The DSU operations are near-linear. The main cost
  remains the existing backtracking enumeration, which is
  unchanged.

- **[Risk] Testability / Debuggability** → A recursive tree
  is harder to assert against in tests than a flat list. The
  current tests (structure.rs lines 448-494) use simple
  pattern matching on `groups` and `tiles`. Mitigation:
  provide a `flatten()` helper on `TileGroup` that collects
  all leaf-level `Block` lists (one per complete
  interpretation path through the tree), enabling existing
  test patterns to work with minimal changes. Additionally,
  implement `Debug` on `TileGroup`/`Node` for readable
  recursive output.
