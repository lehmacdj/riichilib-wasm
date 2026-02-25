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

### 2. The Decomposition Algorithm
- **Input**: A set of tiles and a structural goal (mg, pg).
- **Process**:
    1. **Bottom-Up Discovery**: Find all sets of `Block`s that achieve the goal with optimal shanten.
    2. **Dependency Analysis**: Identify "Independent Components". Two sets of tiles are dependent if:
        - **Overlap**: An interpretation uses a block that spans both sets (e.g., `23456m`).
        - **Goal Interaction**: The optimal shanten requires a specific distribution of the (mg, pg) goals between the sets that varies across interpretations (e.g., `45666p77z` where the pair can be in either suit).
    3. **Recursive Partitioning**:
        - Partition the tiles into the largest possible independent components.
        - If all interpretations agree on a partition, the `TileGroup` has a single `view`.
        - If interpretations disagree on how to partition (e.g., `234+56` vs `23+456`), the `TileGroup` branches into multiple `views`.
    4. **Node Construction**:
        - Each component in a view forms a `Node`.
        - If a component has only one possible interpretation and it's a single block, it's a `Node::Block`.
        - Otherwise, it's a `Node::Group` containing the subset of tiles and its local goals.
- **Output**: A `TileGroup` representing the entire hand.

### 3. Global Decomposition Logic
The root `TileGroup` partitions the hand into its "Goal-Independent Synergistic Clusters". 
- This prevents the "interpretation explosion" where a hand with many ambiguous suits creates a massive flat list. 
- Instead, each suit/cluster contains its own ambiguity locally.

## Risks / Trade-offs

- **[Risk] Redundancy** → Mitigation: By partitioning into *maximal* independent components, we ensure that ambiguity is contained at the lowest possible level in the tree.
