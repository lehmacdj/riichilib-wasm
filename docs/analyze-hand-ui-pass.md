# analyze_hand UI consistency pass (2026-10)

A pass over `riichi-cli-tools/src/bin/analyze_hand.rs` (all output modes, including `--fractal`) to make the UI consistent, in service of the project goal: break a hand down the way a human reads it — independent shapes, value vs speed, shapes committed to goals.

Review rule: small fixes go straight in. Medium changes to existing behaviour need a spec reviewed by Opus 5.5 (xhigh) and Fable 5.1, with one in favour and the other neutral or better. Large changes need both in favour. Changes that didn't clear review are listed under "Needs a decision".

## Decisions made with the user

- Vocabulary: standard riichi terms at the hand level. The header and value rows say `tenpai` / `N-shanten`; per-share distances (`2m+1p:1`) stay tile counts, because shares add up to the goal and shanten numbers don't. `--help` explains this; the output doesn't need to.
- `acc=` is renamed `uke=` (ukeire), matching the `--fractal` table. `imp=` stays.
- Move non-display functionality out of the `analyze_hand` binary into `libriichi` (extends `openspec/changes/move-hand-value-into-libriichi`). The move keeps output byte-identical; any of that spec's defect fixes that change output go through review like any other behaviour change.
- The web demos under `libriichi-wasm/examples/web-demo` are out of scope; the web UI's future home is `shape-visualizer`.
- Shape mode brackets a block only by the role its view's plans agree on (Opus's variant of the shape-bracket rule).
- No default per-goal cap; long lists on poor hands are handled by pricing kokushi/chiitoitsu and collapsing hopeless forms to one line.
- Slack keeps regrouping the hand (no two-analysis layout, Rule B dropped); the `--slack` help says it can regroup.
- Price kokushi and chiitoitsu as goals, and print one line for a goal with nothing worth a point instead of its readings (spec `V-irregular-forms` with both reviewers' conditions). Chiitoitsu is offered under the same rules as any yaku, yakuman get no discount, and the header figure stays a standard-form figure (its bracket is dropped as redundant).
- Fold interchangeable tiles inside yaku-goal trees too.
- `--fractal` ignores winds it isn't given.
- Exact plan odds within the draws left: spec it, and implement if Opus and Fable broadly agree.
- Kept as recommended (the user was unsure and accepted the recommendation): the irregular-form header note shows whenever the form is strictly closer; `--fractal` keeps the 5M `--max-work` default and the shanten-based horizon (also for JSON requests that omit it); long `--branches` output is acceptable.
- The implementers' calls made inside approved specs (the bar after the furiten merge, a shared reading listed once, heading `p=` as the sum of shown readings, `=N` share spelling, regrouping in 3k+2 hands, longer unfolded output, `×123` under slack) stand.

## Improvements

- **Hand-level shanten and `uke=`.** The `Tiles:` header and `--value` rows now say `complete` / `tenpai` / `N-shanten` instead of `N tile(s) away` / `N away`. `acc=` is now `uke=`. When chiitoitsu or kokushi is strictly closer than standard form, the header says so (`(3-shanten; chiitoitsu: complete)`), so a seven-pairs hand doesn't read as 3-shanten. The help's `LEGEND:` became `Reading the output:` and explains that share `:N` values are tile counts. Open point: the chiitoitsu note appears on roughly 1 in 6 random poor hands (e.g. `5-shanten; chiitoitsu: 4-shanten`). It's accurate and matches `--fractal`'s shanten column, but could be limited to cases where the gap matters.
- **Shape mode shows each unfinished block's acceptance.** Taatsu now carry `uke=`/`imp=` whether they're a plain block or a single-block group (`(23s)  uke=14s×8  imp=23s×6`). Before, only the group form did. Complete blocks show nothing extra. The goal list appears only when a block has more than one share, so `[789s]  goals 1m|«1p:1»|«1m+1p:2»` under `--slack 1` is now just `[789s]`. Lone tiles stay bare, since they have no single target to measure against.
- **Shape-mode yaku goal headings** print the goal's merged outcome split, as plan mode does, instead of one outcome. For example, `pinfu: … riichi+pinfu+ittsu(p) 4 han 7700 (13%) · riichi+tanyao+pinfu 3 han 3900 (29%) · riichi+pinfu 2 han 2000 (58%)`.
- **The `ev=` legend lists what prices leave out**: fu above 30, tsumo, ippatsu, ura and the other situational yaku, chiitoitsu, kokushi, all yakuman, sanankou, sankantsu, shousangen, honroutou, and ryanpeiko, which is credited as two iipeiko.
- **The `--fractal` table reads like the rest of the tool.**
  - It starts with `Analyzing: <hand>` and a context line in the value header's style: seat, round, dora, red fives, `--visible`/`--pool`, and which winds were assumed.
  - The columns are `hand` (`tenpai`/`N-shanten`), `win`, `EV`, `payoff` (`—` when no draw wins) and `uke` (`369s×11`).
  - The legend gained a `--fractal` entry.
  - A complete hand says it is already complete and what a tsumo pays. The JSON report gains `tsumo_points`.
  - A table where nothing can win says why in one line.
  - Ties sort by shanten, then ukeire.
- **`--help` is organised.** Flags have real defaults and ranges (`--horizon` 1–6, `--turn` 1–18, `--max-work`/`--max-nodes` documented). The fractal flags come last under their own heading. `-h` is short; the legend is only in `--help`. `--flat`'s help says it flattens within each group.
- **Value wording.**
  - `no yaku: an open hand needs one` (it used to blame dora even when none was given).
  - Double wind reads `yakuhai(E)×2`, so the han add up.
  - `1 cheaper way` is now singular.
  - Floor rows don't print `(0%)` shares.
  - An unknown `--yaku` lists the valid names.
  - The takame example in the help quotes the real output.
  - Held red fives are priced (see below); the note saying they weren't is gone.
- **`≈0.0` is omitted from goal lists.**
- **`--fractal` picks its horizon from the hand.** With no `--horizon`, it searches the largest of s+1 to min(s+2, 6) draws that fits `--max-work`, where s+1 is the fewest draws that can win. The header says what it chose and why. Before, every hand at 2-shanten or worse got an all-zero table at the default of 2 draws. An explicit `--horizon` behaves as before. Win% and EV keep two significant figures below 0.1, so a nonzero row never prints `0.00%`. The rule lives in libriichi: the JSON request's `horizon` is optional, and the report is schema v2 with `horizon` and `horizon_choice`. The web demo is updated to match.
- **`--max-work` default raised from 2M to 5M**, so 95% of 2-shanten hands get the spare draw (24% at 2M). A failed attempt costs about 0.37s.
- **`--fractal --branches[=K]`** lists the first draws after the top K discards (default 3): each draw, the cut it leads to, the resulting `tenpai`/`N-shanten` and `uke=`, and that draw's absolute share of the row's win% and EV. Draws are merged only when their outcome is identical, so red-five upgrades stay on their own line. Branch nodes in the JSON gain `shanten`, `ukeire` and `improving_tiles`.

- **Analysis moved out of the binary into libriichi** (output byte-identical across a 529-case parity corpus, colour included). `libriichi::algo::plan_view` holds the tree's visibility, commitment and splicing rules. `libriichi::algo::value` holds goal enumeration (`Goals::new`, `Situation`, `YakuArgError` for `--yaku`), pricing (`Price`, `Outcome`, `PriceCtx`, `scored_plans`), and the ranked reading list with its policy (`Valued::ranked(&Policy)`, `ranked_goals`, the furiten rule). The library now owns the price cache, keyed by context, dora and live counts, which made `--value` about 1.8× faster. Unscored odds and how outcomes were split are now data. `analyze_hand.rs` went from 5,566 to 3,534 lines and keeps clap, colour, the token grammar and tree layout. WASM bindings for the value layer are not done yet: `Valued` borrows `Goals`, so a WASM handle needs an owned design.

- **The value list ranks goals, not readings.** Plan mode under `--value` ranks goals (the hand as it stands is one, `as it stands:`) by their total ev, each a heading over its readings; a heading's ev is the sum of its readings plus a closing `… and N more readings` line when it lists fewer than it kept. Every reading keeps its own distance. This revisits "no summary rows": every rank key is now a goal total, and readings are compared only within their goal.
- **One goal selection for both modes.** `Valued::ranked` is the only selection; shape mode shows what it returns. Within a goal a furiten-narrower reading's share folds into the wider one (its outcomes then name what it paid); between goals nothing moves, and the hand as it stands never gives a reading up. The same tiles with the same wait is listed once, even under `--yaku`. A yaku family is represented by its best member after selection (ev, then acceptance, then order); past the scored distance the old han-then-order pick stands.
- **`p=` divides a goal among every reading found**, not those under the display cap; the cap only decides what is listed. `GROUP_ALTERNATIVES`/`RAW_ARRANGEMENTS` truncation is flagged `readings incomplete`.
- **Shape mode prices plain shares** (`goals 2m=69|2m+1p:1=7|3m:2=87`; hung yaku shares now spell `=N` too). The root share equals the header.
- **The bar is the weakest plain reading that pays**, and readings that cannot finish in the draws left (held blocks included) are dropped, or say `cannot finish in N draws` when asked for; the header says when the hand itself cannot complete. `ev=0*` comes only from `Price::floored`; `Goal::floored` is gone.
- **Sanankou, suuankou and ryanpeiko are credited**, counting only triplets complete in hand; pinfu needs a two-sided wait at tenpai.
- **Block cells say what they hold and what they still draw** (`(3m+24m)`, `(+555z)`, `{+pair}`), and only group cells carry arrows.
- **Held red fives are priced** (`min(reds held, fives kept)` per suit, `1 aka`) and shown in every mode, kept cells first.

- **A spare taatsu can be the pair, and reads whole.** `block_tally_cost` lets a spare taatsu serve as the pair at a cost of 1, and `Block::upgrades` gains taatsu→pair. `334455m2367p789s` went from `23p→1p:1  (67p)` to `{23p}  (67p)  uke=2358p×14`. Split views (the taatsu read as two lone tiles) are hidden when they serve no extra share and accept no extra tile, and an exact row dominated by a taatsu-as-pair row is dropped (`3467m` loses `{3m}  467m→1m:1`). In a 3k+2 hand (a discard owed) a row that pairs a taatsu and cuts nothing is dropped, and the split view hides the whole taatsu instead. This revises the 2026-08-17 decision to keep `(4m)(5m)` views, for the pair share only. 3k+2 hands regroup: `123m456m789m23p` now shows a `23p→1p:1` group with the two tanki rows nested one level deeper, where it had two flat rows.
- **Interchangeable lone tiles are one cell** (`Node::Class`). Lone tiles with the same live copies, the same pair and mentsu distances, `uke=`, `imp=` and odds, the same role (the value role under `--value`), and no reach shared with another tile fold into one cell, `1234567z→1p:1`. `13m24p579s1234567z` went from 101 to 15 lines, and `19m19p19s1234567z` from 6,438 to 13. In a 3k+2 hand the cell's acceptance is the union of its members', which overstates by the member thrown; the legend says so. Yaku-goal trees are not folded.
- **A group cell is a block token or it unfolds.** One-away group cells that hid a keep/cut choice now expand: `2355779s123m456p1z` shows `Group: 779s  1m:1` with `(79s)  ~7s` and `(77s)  ~9s`. Some output gets longer: the tcorpus cases that changed went from 9,293 to 15,660 lines, the worst being `2566m159p17s2346z` (942 → 1,536), whose root has 415 permutation rows of lone tiles that aren't interchangeable. That is a separate problem.
- **Scores respect the draws left** (reduced spec). A plan that needs more tiles than there are draws left prints `—` and is left out of the denominator: `135m79p --score --turn 17` went from 100/75/0% to —/—/—. On turn 18 the header says `no draws left: no odds to show` and the score columns are dropped. Tiny nonzero odds print `≈<0.1`, and plans scoring zero are tie-broken widest first.
- **Shape-mode views name the shares they serve**, e.g. `View 1 (1m:1)  uke=8s×4`.
- **Shape mode brackets only the role the plans agree on** (Opus's variant, chosen by the user). A block wears a target bracket when every plan in its view that keeps it gives it the same target, `~` when every plan cuts it, and is bare when the plans disagree; complete mentsu stay `[ ]`. On `--mode=shape 2355779s123m456p1z`, `<55s>` (which one plan uses as a mentsu seed) is now bare `55s`, and the tiles every plan throws read `~7s`, `~9s`, `~1z`. Plan mode is unchanged (0 of 742 runs differ); 211 of 260 shape-mode corpus runs changed. A lone root tile under one goal now wears its target in both modes (`--mode=shape 5m` shows `{5m}`).
- **Library API cleanup** (output unchanged; corpus parity 0/529 and 0/473 after each commit): `Goals::new` is the one checked entry point (returns `GoalsError` for bad hands, goals or `--yaku`), `TreeOpts::new` hides the slack budget, `Block::from_tiles` returns `None` for tiles that form no block, `Pricing.hand_odds` is renamed `odds_to_divide`, the nested pricing walk moved from the CLI into `value::Row`, and library docs lost their CLI wording and now say what `Outcome.han` and forced goals include.
- **Kokushi and chiitoitsu are priced as goals** (spec `V-irregular-forms`, approved with both reviewers' conditions). Each is one line in the existing grammar: chiitoitsu keeps its pairs `<66m>` and commits its singles as one cell (`25m159p17s2346z→6p:6`, `{+pair}` for a missing pair); kokushi keeps its kinds as one cell plus its pair. Odds come from `completion_prob` with two new shapes, measured at any distance (never `ev=0*`). Kokushi is a single yakuman, as `AgariCalculator` and `--fractal` pay; chiitoitsu is 25 fu and credits tanyao, a flush or honroutou only when it reaches them with no extra draw. `19m19p19s1234567z --value` went from 277 lines to 6, led by `kokushi: … tenpai  p=99.0%  ev=31671  kokushi yakuman 32000`. On ordinary hands a chiitoitsu line can appear at the bottom (`2345678p11z227s3m`: chiitoitsu 4-shanten ev=10). The ev legend now says the odds count only the hand's own draws: no ron, nobody else wins.
- **A goal worth nothing says why, in one line.** The bar is now at least `Policy::least_ev` (0.5): goals below it aren't listed, and the plain goal prints one line naming its cause — `cannot complete in N draws`, `no yaku: an open hand needs one`, `not measured: more than 4 tiles from complete`, or `nothing worth a point in N draws` — followed by `not shown — …` naming the dropped goals. `--yaku` goals still list their rows. This reverses the 2026-08 decision that a zero bar admits everything, with the user's agreement.
- **The readings header no longer repeats the hand's ev**; the `as it stands:` heading carries it (shape mode: the root share).
- **Plan odds score a plan's cells together** (spec `T-exact-plan-odds`, approved with both reviewers' conditions). A plan's `%` was the product of its cells' odds, as if each cell drew from its own wall; two cells waiting on the same tiles were both counted as getting them. Now cells whose wanted tiles overlap are scored by one joint recursion, and independent groups of cells share the draws by a hypergeometric split. `%` is still a ratio against the best plan; the help says it is the chance of completing in the draws left if every tile that helps is kept at once. The same scorer prices `--value` readings (`Arrangement::odds`, a yaku goal's held blocks, and the odds a reading lands each yaku). Known limitation, in the help: the model doesn't enforce the 13-tile hand, so plans that keep spare tiles read high. A yaku goal's held blocks are still scored apart from the rest of its hand (a product), because joining them would cost the hand's states times the blocks'; that reads slightly high late in the hand. Against one joint recursion over every cell the split is never lower and at most 1.3% higher (a permanent test over 13 hands). Total corpus CPU is 7% lower; the slowest case, `13m24p579s1234567z --value`, went 0.46s → 0.68s.

## Bug fixes that change behaviour
- **Shared waits are no longer double-counted.** `22m6688p79s --score`: under `6688p 2m:2`, `(66p)(88p)` went 30% → 69% (a hindsight-play simulation says 66%). `2335577778899m --value`: `(57m)(57m)`, two cells on the same four 6m, went `p=7.5%` → `p=4.1%`; `iipeiko(345m)`, two `(35m)` on the same four 4m, is no longer offered; the `23355m→2m:2` reading went `p=15.1%` → `p=20.0%`. `679m35678p99s235z --score`: the two-cell plan now leads the four-cell one. Of 1002 corpus runs, 274 changed: mostly plan order (142 plain runs reordered) and figures, with 18 runs showing different rows.
- **The wall shrinks with every draw**, in every odds figure, and `≈` is inverted to match, so a four-copy wait reads `≈4.0`. Goal `p=` rises by a median ×1.12 (more for goals needing more tiles); kokushi tenpai on `19m19p19s1234567z` is now `p=99.2%  ev=31749`. 234 corpus runs changed, almost all in figures.
- **A plan that can't finish in the draws left is scored over the draws it owes**, not clamped to the turn: `--turn 17`/`--turn 18` now keep the plans' turn-6 order (6 of 60 plain hands reordered at those turns). It still reads `—` and stays out of the `%` denominator.

- **Honroutou is credited** (2 han, with toitoi), except where the reading could as freely be chinroutou or tsuuiisou (both still unmodelled). `111m999p11s22z33z4z --value`: `riichi+toitoi 3 han 3900` → `riichi+toitoi+honroutou 5 han 8000`.
- **One dominance rule for duplicate readings**, within and across goals: a reading is dropped when another keeps the same tiles, is no further away, and accepts everything it does. The old rule ignored distance, so a kokushi tenpai (×39) would have been dropped as narrower than a 9-shanten standard reading (×93). No corpus output changed.
- **No impossible yaku credits.** An all-honours reading was credited honitsu in all three suits at once, and chanta/junchan were credited to readings with no run (so `chanta+toitoi`). Honitsu now needs a suited tile (an all-honours hand is tsuuiisou, not modelled, so it gets no flush credit), and chanta/junchan need a run, as `AgariCalculator` scores them. `19m19p19s1234567z --value` as it stands: `…honitsu(m)+honitsu(p)+honitsu(s)+…+chanta+toitoi 17 han` → `riichi+honitsu(s)+yakuhai(P)+yakuhai(F)+toitoi 8 han 16000`; `111m999p11s22z33z4z --value`: `riichi+chanta+toitoi 5 han 8000` → `riichi+toitoi 3 han 3900`. That second hand is really honroutou (8000); honroutou isn't modelled yet, which the legend already says; it comes with the kokushi/chiitoitsu work. A permanent test checks credited han never exceeds what `AgariCalculator` scores on random finished hands (≈35.8k pairs in the one-off run: no overcredits; the 694 undercredits are existing floors). No corpus output changed.
- **Folded tile classes no longer hide narrower yaku readings under `--value`.** A class cell counted all its members as kept, so the rule that drops a reading holding the same tiles as another while accepting fewer (narrowing your own wait is furiten) stopped firing. `19m19p19s1234567z --value` led with a `sanshoku(123)` goal (ev=2), and `13m24p579s1234567z --value` showed `yakuhai(F)`/`yakuhai(C)` goals. A class row is now compared as each of the rows it folds, and the goal lists match an unfolded build.
- **`--value` on turn 18 says there are no draws left.** It used to price one pretend draw ("cannot complete in the 1 draw left"); it now shows the plain tree with the tree's "no draws left" note, and value flags print a note that they are ignored.
- **Bad input is refused up front in every mode.**
  - `--seat`, `--round` and `--dora` are parsed by clap. `--value --seat X` used to run silently and `--dora 3x` priced without dora; both now error.
  - More than 5 dora indicators is an error everywhere.
  - Fractal-only flags without `--fractal` are errors (`--value --horizon 3` used to be silently ignored).
  - Normal-mode flags under `--fractal` print the usual "Note: … ignored".
  - An empty hand or more than 14 tiles is refused.
  - A `--mg/--pg` goal the hand can't hold is refused.
  - `--mg 5`, `--pg 2` and `--slack 2` are rejected instead of silently capped.
- **Errors say what's wrong in terms of flags.**
  - Over-limit tiles: `too many 2p: hand 2 + --dora 4 = 6, but only 4 exist`.
  - Red-five inventory errors only mention red fives when they're about red fives.
  - `got 13 tiles; --fractal needs 14`.
  - Budget errors name `--max-work`/`--horizon` and don't suggest raising a budget that's already at its cap.
  - Every refusal is now `error: …` with exit status 2, where some used to exit 1. The long help documents the exit status.
- **`--fractal` ignores winds it isn't given.** Without `--seat`/`--round` it used to score silently as seat S, round E, contradicting the `--seat` help. Now a missing wind scores as nobody's (no yakuhai, no pair fu; a missing seat scores as a non-dealer), each wind separately as `--value` does, and the header says `[no --seat/--round given: seat and round winds ignored]`. `111z234m567p88s34s9m --fractal --horizon 1`, discard 9m: EV 147.54 → 79.51, payoff 2250 → 1212. Shared code changed in one place: `agari.rs` gains `NO_WIND`, and its two yakuhai lookups tolerate it; every existing caller passes real winds and behaves as before. The JSON report's missing `seat`/`round` now mean unknown, so its schema is v3. One difference from `--value` remains: with a wind unknown, `--fractal` lets a wind pair be a pinfu pair, while `--value` refuses pinfu on any wind pair.

- **Plan order matches the legend.** Plans are sorted likeliest-first across all views, not view by view. `--score 1112345678999m` went from `100% 71% 46% 64%` to `100% 71% 64% 46%`.
- **`--all-views` no longer repeats a row's cells** on a line of its own under it.
- **A lone root tile shows its target bracket** (`{5m}  goals 1p:1`, not bare `5m`), and upgrade shares always show their distance (`«1p:0»`).
- **The same outcome is no longer listed twice** with its yaku in different orders (`riichi+tanyao+pinfu … · riichi+pinfu+tanyao …`). Credits now use one fixed yaku order instead of "least fragile first".
- **The header's "hand as it stands: ev=" equals the plain readings shown.** On `113557m2468p11z22z` it was 128 against rows summing to about 60. It now excludes readings the furiten rule drops. Shape mode computes the same figure.
- **Complete groups aren't priced on their nested rows**: `Plan: [234p]  5678p→1m  uke=-`, with no repeated `3-shanten p=0.6% ev=25` split across two namings of the same tiles.
- **`ev=0*` only marks a real floor.** A reading that can't finish in the draws left prints `ev=0`, with no star and no header note.

- **No block of a share is built from nothing** (slack rule A). A block takes at most one block of a share, and a group takes a share only if one of its views has a plan for it whose cells all seed their shares; shapes with fewer tiles than blocks are exempt. `--slack 1 334455m2367p789s` no longer prints the `[345m]  [345m]  ×123` row twice, and phantom rows like `(22p) ×74` are gone from yaku trees.
- **A committed group whose only visible view doesn't serve its share** no longer collapses to that view's block token.

## Reviewed changes

Each spec was reviewed independently by Opus 5.5 (xhigh) and Fable 5.1. Approved items are implemented with the reviewers' conditions, and are listed under Improvements or Bug fixes once they land.

| Spec | Size | Opus | Fable | Outcome |
| --- | --- | --- | --- | --- |
| Taatsu serving the pair reads `{23p}` (fix `block_tally_cost`'s taatsu→pair cost and drop dominated split views) | medium | Support | Support | Approved. Revisits the 2026-08-17 decision to keep `(4m)(5m)` views, for the pair share only. Implemented. |
| Expand one-away group cells that hide a keep/cut choice | medium | Support | Support | Approved, after the taatsu and interchangeable-tiles changes. Implemented. |
| Slack rule A: no blocks from nothing (a share needs held tiles for each block; a block is indivisible) | medium | Support | Support | Approved. Implemented. |
| Slack rule B: slack never restructures the exact tree | large | Oppose | Neutral | Not approved; see Needs a decision |
| Scores against draws left, reduced: `—` when a plan needs more tiles than draws left, `--turn` validated, no-draws note, `≈<0.1` | medium | Support | Support | Approved. Implemented. |
| Scores against draws left, convolution model for plan odds | medium | Oppose | Oppose | Rejected: the model is c! too pessimistic |
| Collapse interchangeable isolated tiles into one class cell | large | Support | Support | Approved. Implemented. |
| Shape mode: label each view with the goals it serves | small | Support | Support | Approved. Implemented. |
| Shape mode: bare brackets for blocks whose role isn't fixed | large | Support (modified: leave `cut` out of the role set) | Neutral (suggests an all-bare variant) | Not unanimous; see Needs a decision |
| Rank goals by total ev; the readings sit under each goal | large | Support | Support | Approved. Revisits "no summary rows": the objection doesn't apply once every rank key is a goal total. |
| One goal selection for both modes; a furiten-dropped reading's share folds into the survivor within its goal | medium | Support | Support | Approved (merge only within a goal; never move odds across goals) |
| Price the plain shares in shape mode | medium | Support | Support | Approved |
| Bar = weakest plain reading that pays; drop readings that can't finish in the draws left; `ev=0*` only from the library's unscored flag | medium | Support | Support | Approved |
| Pick a yaku family's representative after pricing | medium | Support | Support | Approved |
| Fresh blocks: held tiles, then `+`, then tiles to draw (`(+123s)`, `{+pair}`); no second meaning for arrows | medium | Support | Support | Approved (notation only) |
| Fresh blocks: merge interchangeable rows into a choice cell | medium | Oppose | Support (reservations) | Not approved; overlaps interchangeable tiles, which should define reading identity once |
| Sanankou, suuankou, ryanpeiko; pinfu needs a two-sided wait at tenpai | medium | Support | Support | Approved (away from tenpai, credit only complete concealed triplets, so prices stay a floor) |
| Apportion `p=` over every reading found before the display cap; say when truncated | medium | Support | Support | Approved (`GROUP_ALTERNATIVES` gets flagged too) |
| Value mode counts held red fives (aka) | medium | Support | Support | Approved (`min(reds held, fives kept)` per suit; `--no-red-fives` stays fractal-only) |
| `--fractal` default horizon from shanten (largest of s+1..min(s+2,6) that fits `--max-work`) | medium | Support | Support | Approved (rule lives in libriichi; win% precision) |
| `--fractal` text branches using plan-tree labels | large | Oppose | Neutral | Not approved as written. Both support a reduced version, which is approved as medium: depth 1, labels from the engine (draw, cut, resulting shanten/`uke=`), and merging only rows with identical stats. |
| Price kokushi and chiitoitsu as goals; one line for a goal worth nothing | medium | Support (conditions) | Support (conditions) | Approved with the conditions; implemented |
| Exact plan odds: joint recursion over overlapping cells, hypergeometric split between independent ones, shrinking wall | medium | Support | Support | Approved with the conditions (qualified wording, 13-tile limit stated, max(D, distance) draws); implemented |

## Needs a decision

Nothing open.
