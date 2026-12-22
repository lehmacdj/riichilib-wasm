# Plan

Open work, exported from the beads issue tracker. IDs are the old issue IDs.

## oj0: Implement analyze_hand

I want to implement analysis that breaks down a Mahjong hand into the groups that contribute towards the ukeire/shanten of the hand even if it isn't agari to visualize which tiles are more/less useful for tile efficiency. For example 3334 is a 0-shanten shape that with one extra tile can become a pair + a mentsu.

This introduces a bunch of complexities that don't exist when breaking down a hand just for agari:
- we need to consider whether the shape has the tile to discard when the shape completes or excludes that tile
  - e.g. 23m => 123m or 234m, both adding 1 tile to the group
  - but 135m => 123m or 345m, discarding one tile from the group
- we need to consider how many mentsu + pairs the tile group is targeting
  - e.g. 3334 targets 1 mentsu + 1 pair
  - but 23456 targets 2 mentsu
- we need something akin to 5-block vs 6-block analysis
  - e.g. sometimes it is better to look at 3346 as a 33 + 46 if the shapes are otherwise bad
  - we can perhaps get this mostly for free by only considering blocks whose value makes it possible to produce the current shanten

## mrd: Review output of current CLI tool

Part of: oj0.

After lrw-h87 (ukeire annotations), lrw-3aw (bridge removal), and lrw-oj0.1 (suit suffix fix) are done, review the CLI output with several test hands and annotate:
- Which interpretations are useful vs redundant
- Whether the output format is readable
- Whether the number of interpretations is manageable or needs filtering/ranking
- Ideas for summarizing across interpretations (e.g. "tiles X,Y appear in ukeire of all interpretations")

## oj0.5: Potential combinatorial explosion in analyze_hand

Part of: oj0.

analyze_hand iterates over the cartesian product of all suit decompositions (4 nested loops at structure.rs:271-274). For hands with many tiles spread across suits, each decompose_suit could return many partitions. The product could get very large.

Consider: should this be bounded or pruned? In practice mahjong hands are 13-14 tiles so it may be fine, but worth profiling with worst-case inputs (e.g. many isolated tiles across all suits).
