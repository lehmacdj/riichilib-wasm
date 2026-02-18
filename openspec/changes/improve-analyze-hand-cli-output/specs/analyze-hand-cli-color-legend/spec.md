## ADDED Requirements

### Requirement: CLI output SHALL support semantic colorization with safe fallback
The `analyze_hand` CLI SHALL apply semantic color styling in interactive terminal contexts and SHALL preserve equivalent readable output when color is unavailable or disabled.

#### Scenario: TTY output uses semantic color mapping
- **WHEN** output is rendered in a color-capable interactive terminal
- **THEN** interpretation IDs and shanten emphasis are highlighted, positive indicators (`yuukouda`, nonzero block ukeire) use positive coloring, and structural separators/labels use neutral styling

#### Scenario: Non-TTY output stays readable without ANSI dependence
- **WHEN** output is redirected or color is otherwise unavailable
- **THEN** output preserves the same information and ordering without requiring ANSI color codes to interpret meaning

### Requirement: Help output SHALL include a legend for layout and colors
The `analyze_hand --help` output SHALL include a concise legend that documents the compact interpretation format and color semantics.

#### Scenario: Help explains compact token syntax
- **WHEN** a user runs `analyze_hand --help`
- **THEN** help text explains `I#`, `N-shanten`, `yuukouda=<n>`, goal assignment format (`M=a/b P=c/d S=e/f Z=g/h`), and block token annotation `{n}`

#### Scenario: Help explains color meaning
- **WHEN** a user runs `analyze_hand --help`
- **THEN** help text includes the meaning of emphasis/positive/neutral color groups used by default output

#### Scenario: Help clarifies local vs hand-level semantics
- **WHEN** a user reads the legend
- **THEN** the legend distinguishes block-local ukeire annotations from hand-level metrics (such as shanten and yuukouda)
