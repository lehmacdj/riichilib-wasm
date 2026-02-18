## 1. Metric Alignment And Data Preparation

- [ ] 1.1 Replace current header metric naming/usages with `yuukouda` semantics (count of discards preserving best achievable shanten).
- [ ] 1.2 Ensure interpretation header data includes `I#`, `N-shanten`, `yuukouda=<n>`, and per-suit goals `M=a/b P=c/d S=e/f Z=g/h`.
- [ ] 1.3 Add/adjust helper logic to identify complete blocks in an interpretation so zero ukeire annotations can be omitted.
- [ ] 1.4 Add/adjust helper logic to compute per-block progress ordering inputs (shape shanten / tie-break values).

## 2. Interpretation Rendering Refactor

- [ ] 2.1 Refactor interpretation rendering to one compact header line plus wrapped block-token detail lines.
- [ ] 2.2 Implement width-aware wrapping that never splits a single block token across lines.
- [ ] 2.3 Remove suit section headings from detail lines and rely on suit suffixes in block tokens.
- [ ] 2.4 Render block annotations as `{n}` only for non-complete/nonzero local ukeire blocks, omitting `{0}` for complete blocks.
- [ ] 2.5 Sort block tokens by per-shape progress, then higher ukeire, then stable canonical order.
- [ ] 2.6 Remove deprecated per-interpretation `Block-local ukeire total` summary line.

## 3. Color And Help Legend

- [ ] 3.1 Add semantic ANSI color styling for interpretation id/shanten emphasis, positive indicators, and neutral structure markers.
- [ ] 3.2 Implement robust no-color fallback for non-TTY/disabled-color contexts with identical information content.
- [ ] 3.3 Expand `analyze_hand --help` output with a compact legend for token format (`I#`, `N-shanten`, `yuukouda`, goals, `{n}`).
- [ ] 3.4 Document color meaning and local-vs-hand-level metric distinction in help legend text.

## 4. Verification And Regression Checks

- [ ] 4.1 Validate output layout on representative hands, including multi-interpretation case (`2344556m123p789s1z`).
- [ ] 4.2 Validate output layout on single-interpretation case (`234456m123p789s11z`).
- [ ] 4.3 Verify narrow terminal behavior to confirm atomic block-token wrapping.
- [ ] 4.4 Verify non-TTY output contains no ANSI-dependent semantics loss.
- [ ] 4.5 Run project quality gates (`cargo check` at minimum) and fix any formatting/output regressions introduced by the refactor.
