## ADDED Requirements

### Requirement: Interpretation header SHALL expose compact distinguishing metadata
The `analyze_hand` CLI SHALL print one compact header line per interpretation that includes interpretation index, hand shanten as `N-shanten`, `yuukouda=<n>`, and per-suit goal assignments as `M=a/b P=c/d S=e/f Z=g/h`.

#### Scenario: Header includes required metadata fields
- **WHEN** `analyze_hand` prints an interpretation
- **THEN** the header line includes `I#`, `N-shanten`, `yuukouda=<n>`, and suit goal assignments for M/P/S/Z

#### Scenario: Shanten uses explicit riichi-style label
- **WHEN** a hand has shanten value `k`
- **THEN** the interpretation header renders it as `<k>-shanten`

#### Scenario: Yuukouda is discard-preservation count
- **WHEN** the CLI reports `yuukouda=<n>`
- **THEN** `n` is the number of discard choices that preserve the best achievable shanten for the current hand state

### Requirement: Interpretation detail lines SHALL be compact and wrap-safe
The CLI SHALL print interpretation detail lines as block tokens and SHALL wrap by terminal width without splitting a single block token.

#### Scenario: Block tokens remain atomic across wrapping
- **WHEN** detail content exceeds terminal width
- **THEN** line wrapping occurs only between block tokens and no token is split across lines

#### Scenario: Detail lines do not include suit section headings
- **WHEN** block tokens are printed
- **THEN** suit section prefixes (such as `Man`, `Pin`, `Sou`, `Jihai` or `M(...)`, `P(...)`) are omitted from detail lines

### Requirement: Block token annotation SHALL prioritize signal over noise
Each block token SHALL use compact ukeire count annotations, sorted for scanability, and complete shapes SHALL omit zero-value noise.

#### Scenario: Local ukeire is count-only
- **WHEN** a block has nonzero local ukeire in the interpretation
- **THEN** the block token includes `{n}` where `n` is the local ukeire count

#### Scenario: Complete blocks omit zero annotation
- **WHEN** a block is treated as complete in the interpretation
- **THEN** the block token is printed without `{0}` annotation

#### Scenario: Block ordering follows progress-first sorting
- **WHEN** detail lines are generated for an interpretation
- **THEN** blocks are sorted by per-shape progress (lower shape shanten first), then by higher ukeire count, then by stable canonical order

### Requirement: Deprecated noisy summary fields SHALL be removed
The CLI SHALL not print the old standalone per-interpretation block-local ukeire total summary line.

#### Scenario: Local ukeire total line removed
- **WHEN** an interpretation is printed
- **THEN** no standalone line such as `Block-local ukeire total: ...` is present
