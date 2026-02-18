## Why

The current `analyze_hand` CLI output is verbose and hard to scan across many interpretations, which makes it less useful for rapid debugging and tile-efficiency review. Improving readability, signal-to-noise ratio, and discoverability of output semantics will make the tool faster to use without reducing interpretability for experienced riichi players.

## What Changes

- Replace per-shape ukeire tile lists with compact per-shape ukeire counts.
- Redesign `analyze_hand` output layout to be denser and easier to scan across multiple interpretations.
- Add semantic colorization so high-value information (e.g., shanten context, useful indicators) stands out at a glance.
- Add a `--help` legend that explains output structure and color meanings.
- Preserve domain legibility so experienced riichi users can still infer shape meaning quickly from concise output.

## Capabilities

### New Capabilities
- `analyze-hand-cli-readable-output`: Define compact, scan-first formatting for interpretation/shape output, including per-shape ukeire counts.
- `analyze-hand-cli-color-legend`: Define color semantics and help/legend behavior for `analyze_hand --help`.

### Modified Capabilities
- None.

## Impact

- Affected code:
  - `riichi-cli-tools/src/bin/analyze_hand.rs`
  - Potential shared formatting/helpers if extracted from CLI binary.
- CLI behavior:
  - Output format changes (human-facing presentation).
  - `--help` content expands to include legend semantics.
- Dependencies/APIs:
  - May introduce or expand terminal-color handling dependency usage.
  - No protocol/API surface changes outside CLI UX.
