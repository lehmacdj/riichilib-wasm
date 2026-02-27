## Why

The current tree-structured decomposition often produces redundant `TileGroup` nodes that contain only a single `view`. This happens because every suit or connected cluster is wrapped in a `Group` node even if it has a unique interpretation. To improve clarity and reduce nesting, groups with only one view should be "flattened" so that their constituent blocks or sub-groups appear directly in the parent's view.

## What Changes

- **Modify `build_tile_group`**: Change the signature to return `Vec<Node>` instead of a single `Node`.
- **Implement Flattening**: If a group of tiles has only one shanten-optimal interpretation, return the nodes of that interpretation directly. Only wrap in a `Node::Group` if there are multiple alternative `views`.
- **Update `analyze_hand`**: Collect the vectors of nodes from each independent cluster into the final root view.

## Capabilities

### Modified Capabilities
- `recursive-hand-decomposition`: Update the requirement to forbid redundant single-view groups.

## Impact

- `libriichi/src/algo/structure.rs`: Refactor recursive building logic.
- `riichi-cli-tools/src/bin/analyze_hand.rs`: CLI output will be flatter and more readable.
