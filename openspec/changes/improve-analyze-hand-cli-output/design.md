## Context

Current output (observed from `cargo run -q -p riichi-cli-tools --bin analyze_hand -- 2344556m123p789s1z`) is verbose per interpretation:

```text
--- Interpretation #1 ---
  Block-local ukeire total: 5 [1m 2m 3m 4m 1z]
  Man [Goal M=2, P=0] : (2) ukeire=[1m 2m 3m 4m], [345m] ukeire=[-], [456m] ukeire=[-]
  Pin [Goal M=1, P=0] : [123p] ukeire=[-]
  Sou [Goal M=1, P=0] : [789s] ukeire=[-]
  Jihai [Goal M=0, P=1] : (1) ukeire=[1z]
```

For multi-interpretation hands (`Found 5 optimal interpretation(s)`), this creates too many low-signal tokens and slows scanning.

## Goals / Non-Goals

**Goals:**
- Replace per-block ukeire tile lists with per-block ukeire counts.
- Reduce per-interpretation vertical footprint.
- Add color for visual priority while retaining readable no-color output.
- Make `--help` include a concise legend for layout and colors.

**Non-Goals:**
- No algorithmic changes to decomposition/shanten.
- No bridge output revival.

## Decisions

1. Compact interpretation format (before/after)
- Before:
```text
--- Interpretation #4 ---
  Block-local ukeire total: 2 [5m 1z]
  Man [Goal M=2, P=1] : (46m) ukeire=[5m], [55m] ukeire=[5m], [234m] ukeire=[-]
```
- After (proposed):
```text
I4[M=2/1 P=1/0 S=1/0 Z=0/0] 1-shanten yuukouda=3
  (46m){1} [55m]{1} (1z){1} [234m] [123p] [789s]
```

2. Output layout
- Keep one global header block (hand shanten and `yuukouda` summary).
- Per interpretation use one header line plus wrapped detail lines.
- Wrap detail lines to terminal width.
- Treat each block token as atomic so a single block never wraps across lines.
- Include per-suit `mg/pg` assignments in the interpretation header as compact goals metadata (this is the key interpretation distinguisher).
- Do not include suit-section headings in detail lines; suit is inferred from each block token (`m/p/s/z`).
- Keep `mg/pg` out of per-block detail lines to reduce noise.
- Show block local ukeire as compact count-only braces: `{n}`.
- Sort block tokens by per-shape progress in this interpretation (lower shape-shanten first), then by tie-breakers (higher ukeire count, then stable canonical order).
- Omit ukeire braces for blocks that are complete in this interpretation (no `{0}` noise).
- Do not show separate per-interpretation local ukeire total.
- `yuukouda` is defined here as count of discards that preserve the best achievable shanten for the current hand state.

3. Color mapping (TTY only, auto-detect)
- Shanten / interpretation id: bold.
- Positive values (`u>0`, `yuukouda`): green.
- Neutral structure labels and separators: dim/cyan.
- Caution indicators (if introduced): yellow/red.
- Non-TTY or disabled color keeps identical text without ANSI sequences.

4. `--help` legend
- Add a “Legend” section explaining:
  - `I#`, `N-shanten`, `yuukouda=<n>`, `goals[M=a/b P=c/d S=e/f Z=g/h]`, block token, `{n}`
  - mg/pg are mentsu goal and pair goal
  - local vs hand-level metrics
  - color semantics

## Risks / Trade-offs

- [Risk] Narrow terminals still force frequent line wraps. -> Mitigation: width-aware wrapping with indentation and atomic block tokens.
- [Risk] Shape-shanten ordering may differ from suit-grouped intuition. -> Mitigation: document the ordering rule in `--help` legend.
- [Risk] Removing suit headers/goals may hide some decomposition context. -> Mitigation: keep global context in header; consider optional verbose mode for goals later.
- [Risk] Users may confuse local `{u=n}` with full hand ukeire. -> Mitigation: explicit legend language.
- [Risk] Color can be unavailable in logs/pipes. -> Mitigation: auto no-color fallback.

## Migration Plan

- Update formatter in `riichi-cli-tools/src/bin/analyze_hand.rs`.
- Validate with at least:
  - `234456m123p789s11z` (single interpretation)
  - `2344556m123p789s1z` (multiple interpretations)
- Verify both TTY color and no-color behavior.
