## Context

The current `analyze_hand` implementation returns a flat list of `Decomposition`s. This design fails to capture the recursive nature of Mahjong hands, where a suit might be splittable into independent components in multiple different ways depending on the chosen interpretation.

## Goals / Non-Goals

**Goals:**
- Unify 'hand' and 'group' into a single recursive `TileGroup` structure.
- Represent ambiguity as multiple `views` of a `TileGroup`.
- Each `view` is a collection of `Node`s, which are either sub-groups or primitive `Block`s.
- Maintain synergistic grouping by only splitting tiles into sub-groups if they are structurally independent.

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
    2. **Synergistic Partitioning**: For each shanten-optimal set of blocks, partition them into **Maximal Independent Components**.
        - Two blocks are connected if choosing one affects the validity, count, or cost of the other (e.g., they overlap or share a tile index).
        - If multiple interpretations disagree on the partitioning boundaries (e.g., `234+56` vs `23+456`), they are kept together in a single `TileGroup` that branches into different `views`.
    3. **Node Construction**:
        - Each independent component of blocks forms a `Node`.
        - If a component has only one block, it's a `Node::Block`.
        - If it has multiple blocks, it's a `Node::Group` containing those tiles.
    4. **Structural Canonicalization**: Group interpretations that result in the same partitioning of tiles into `Node`s. This allows the parent `view` to be stable while the child `TileGroup` contains the interpretation-specific ambiguity.
- **Output**: A `TileGroup` representing the entire hand.

### 3. Global Decomposition Logic
The top-level `TileGroup` represents the entire hand. It is decomposed into its largest possible independent components.
- Usually, this corresponds to suits, but if an interpretation creates a dependency across suits (e.g., `45666p77z` where either `66p` or `77z` could be the pair), they are kept in the same `Node::Group` to represent that synergy.
- Conversely, a single suit like `123789m` will be split into two `Node::Block`s (`123m` and `789m`) at the root level because they are structurally disjoint.

## Risks / Trade-offs

- **[Risk] Tree Depth** → Mitigation: Naturally limited by Mahjong rules (max 14 tiles).
- **[Risk] Redundancy** → Mitigation: The recursive structure prevents "explosion" of global interpretations. If a hand splits into $\{A, B\}$, and $A$ has 3 interpretations while $B$ has 2, a flat structure would show $3 \times 2 = 6$ interpretations. The tree structure shows 1 view with two nodes, where node $A$ contains 3 views and node $B$ contains 2.
