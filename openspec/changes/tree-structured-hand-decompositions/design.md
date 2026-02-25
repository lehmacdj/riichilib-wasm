## Context

The current `analyze_hand` implementation returns a flat list of `Decomposition`s. This design fails to capture the recursive nature of Mahjong hands, where a suit might be splittable into independent components in multiple different ways depending on the chosen interpretation.

## Goals / Non-Goals

**Goals:**
- Unify 'hand' and 'group' into a single recursive `TileGroup` structure.
- Represent ambiguity as multiple `views` of a `TileGroup`.
- Each `view` is a collection of `Node`s, which are either sub-groups or primitive `Block`s.
- Maintain synergistic grouping by only splitting tiles into sub-groups if an interpretation deems them independent.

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
    1. Find all sets of `Block`s that achieve the goal with optimal shanten.
        - QUESTION: is there a top down way to form the groups or is a bottom up approach the best?
    2. For each set of blocks, partition them into **Connected Components**. Two blocks are connected if they share a tile index or have tiles within distance 2.
        - COMMENT: I'd rather avoid relying on a hard heuristic like being connected if they are connected by distance 2.
        - COMMENT: Maybe we can determine that blocks are connected by identifying that they overlap or share tiles in a way that gives the combined tile group better acceptance than the acceptance of the individual blocks (or in the recursive case groups) that make it up?
    3. Each connected component of blocks forms a `Node`.
        - If a component has only one block, it's a `Node::Block`.
        - If it has multiple blocks, it's a `Node::Group` containing those tiles.
    4. Group interpretations that result in the same partitioning of tiles into `Node`s to minimize redundancy.
- **Output**: A `TileGroup` representing the entire hand.

### 3. Merging Logic
The top-level call to `analyze_hand` will return a `TileGroup` for the whole hand. Its first `view` will typically be the split into suits (Man, Pin, Sou, Z). Each suit `TileGroup` will then show how it can be further split.

COMMENT: I think there are scenarios where we would want the TileGroup for the whole hand to be split on something other than the suits. For example if we have a shape like 45666p77z this can be interpreted with either 77z as the pair or 66p as the pair and thus makes sense to regard as a single group, at least once the hand is in tenpai.

## Risks / Trade-offs

- **[Risk] Tree Depth** → Mitigation: Naturally limited by Mahjong rules (max 14 tiles).
- **[Risk] Redundancy** → Mitigation: We will 'lift' common sub-structures. If multiple views of a Suit split the tiles in the same way but interpret the sub-groups differently, the recursion naturally handles this by having multiple views *inside* the child `TileGroup`.
    - COMMENT: I don't completely understand how "multiple views inside" prevent redundancy
