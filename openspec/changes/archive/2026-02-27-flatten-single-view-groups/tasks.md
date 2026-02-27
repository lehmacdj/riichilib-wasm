## 1. Core Logic Refactoring

- [x] 1.1 Refactor `build_tile_group` to return `Vec<Node>` and implement flattening logic
- [x] 1.2 Update `analyze_hand` to handle flattened cluster nodes
- [x] 1.3 Fix the cluster goal assignment logic (ensure it captures the sum of sub-goals)

## 2. Verification

- [x] 2.1 Verify `123789m` case (should be two root blocks)
- [x] 2.2 Verify `23456m` case (should still have one group with two views)
- [x] 2.3 Run all existing structure tests
