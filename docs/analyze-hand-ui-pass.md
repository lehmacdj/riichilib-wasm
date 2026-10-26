# analyze_hand UI consistency pass (2026-10)

A pass over `riichi-cli-tools/src/bin/analyze_hand.rs` (all output modes, including `--fractal`) to make the UI consistent, in service of the project goal: break a hand down the way a human reads it — independent shapes, value vs speed, shapes committed to goals.

Review rule: small fixes go straight in. Medium changes to existing behaviour need a spec reviewed by Opus 5.5 (xhigh) and Fable 5.1, with one in favour and the other neutral or better. Large changes need both in favour. Changes that didn't clear review are listed under "Needs a decision".

## Decisions made with the user

- Vocabulary: standard riichi terms at the hand level. The header and value rows say `tenpai` / `N-shanten`; per-share distances (`2m+1p:1`) stay tile counts, because shares add up to the goal and shanten numbers don't. `--help` explains this; the output doesn't need to.
- `acc=` is renamed `uke=` (ukeire), matching the `--fractal` table. `imp=` stays.
- Move non-display functionality out of the `analyze_hand` binary into `libriichi` (extends `openspec/changes/move-hand-value-into-libriichi`). The move keeps output byte-identical; any of that spec's defect fixes that change output go through review like any other behaviour change.
- The web demos under `libriichi-wasm/examples/web-demo` are out of scope; the web UI's future home is `shape-visualizer`.

## Improvements

- **Hand-level shanten and `uke=`.** The `Tiles:` header and `--value` rows now say `complete` / `tenpai` / `N-shanten` instead of `N tile(s) away` / `N away`. `acc=` is now `uke=`. When chiitoitsu or kokushi is strictly closer than standard form, the header says so (`(3-shanten; chiitoitsu: complete)`), so a seven-pairs hand doesn't read as 3-shanten. The help's `LEGEND:` became `Reading the output:` and explains that share `:N` values are tile counts. Open point: the chiitoitsu note appears on roughly 1 in 6 random poor hands (e.g. `5-shanten; chiitoitsu: 4-shanten`). It's accurate and matches `--fractal`'s shanten column, but could be limited to cases where the gap matters.

## Bug fixes that change behaviour

## Needs a decision
