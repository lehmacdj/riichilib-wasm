## Context

Currently, every independent cluster of tiles (e.g., each suit) is wrapped in a `Node::Group` even if it only has one shanten-optimal interpretation. This leads to redundant nesting in the tree.

## Goals

- Eliminate single-view `TileGroup` nodes.
- Flatten unique interpretations into the parent view.

## Decisions

### 1. Refactor `build_tile_group`
The internal recursive function will now return `Vec<Node>`.
- If there is only one `view` (unique partition shape and unique blocks):
    - Return the nodes of that single view directly.
- If there are multiple `views`:
    - Return `vec![Node::Group(TileGroup { views, ... })]`.

### 2. Update `analyze_hand`
Instead of pushing a single node per cluster, it will extend the root view with the vectors returned by the cluster processing.

## Risks

- **Goal Info Loss** → Mitigation: `Block` nodes don't need goal info. `Group` nodes will still carry them when branching occurs.
