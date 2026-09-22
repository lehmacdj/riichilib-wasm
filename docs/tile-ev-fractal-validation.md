# Tile EV fractal: normalization and validation

## Recommendation

Use **mangan as the value reference, with shared automatic camera framing**.
It gives common hands readable heights and a stable semantic unit across
hands. High values can exceed one reference unit; expand the framing rather
than cap the height. Display actual point ticks and the reference line.
Use the combined width view by default: absolute win probability and percent
of the widest discard share aligned rulers. Keep the full 0-100% win/no-win
strip visible in every mode.

Yakuman provides a natural ceiling for many hands but makes ordinary hands
four times shorter in normalized coordinates. It also does not actually
bound multiple yakuman. Automatic scaling gives the most local detail but
changes the meaning of height between hands. It must be shared by every
candidate, never chosen independently for each cube.

## Computed comparisons

All examples are nondealer, East round, one red five per suit, default unseen
pool, no indicators or other visible tiles. Heights below are **mean payoff
given a win / reference**, before camera framing. The first two use two own
draws, the last two use one. These are exact within the stated model.

| Initial hand | Best discard | Win chance | EV points | Mean win | Mangan height | Yakuman height | Auto reference / height |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| `234m456p678s22p45s1z` | `1z` | 17.29% | 395.86 | 2,289.85 | 0.286 | 0.072 | 5,200 / 0.440 |
| `123m123p123s11z45s9m` | `9m` | 11.18% | 450.04 | 4,026.36 | 0.503 | 0.126 | 12,000 / 0.336 |
| `19m19p19s1234567z5m` | `5m` | 31.97% | 10,229.51 | 32,000 | 4.000 | 1.000 | 32,000 / 1.000 |
| `1112223334445z9m` | `9m` | 2.46% | 2,360.66 | 96,000 | 12.000 | 3.000 | 96,000 / 1.000 |

The mixed example has normalized absolute front-face area 450.04/8,000 =
0.0563 under mangan, versus 0.0141 under yakuman. In combined width mode,
divide these areas by the shared best win probability (0.11177). This gives
0.5033 and 0.1258 respectively. Both retain exact proportionality to EV.

On this machine, native end-to-end runs including initialization took roughly
0.03-0.04 seconds for these short examples. The mixed example at three draws
took about 0.11 seconds and 686,430 solver calls: 16.32% win, 661.97 EV. The
browser measured approximately 0.08 seconds for the two-draw example and
0.16 seconds for three draws. These are observations, not latency guarantees.

## Verified behavior

- Independent un-memoized enumeration of individual tile copies agrees with
  adaptive whole-hand EV for every initial discard of a small two-draw wall.
- One-draw copy-count probabilities; pool depletion; no discarded tiles
  returned to the pool; exact no-win outcomes.
- Parent/child probability, winning mass, EV, x-interval, and area conservation.
- Changing the display cap to one node leaves analysis values unchanged.
- Special hands, red-five choices, winning-tile dora, dealer scoring, and
  visible/indicator subtraction.
- Invalid tile counts/notation, winds, horizons, requests, and search budgets
  return errors. Existing CLI and library suites continue to pass.
- Complete native/WASM report agreement for five fixture families, including
  a 96,000-point multiple-yakuman result and an all-zero result.
- The demo builds for production and runs the actual WASM worker. Browser
  checks cover width/value switches, front/3D views, depth, pinning, malformed
  input, cancellation, and three-draw recomputation.
- At a 390px viewport the document has no horizontal overflow and comparisons
  stack. The desktop view preserves shared rulers across candidates.

The repository has existing strict Clippy failures: a removed lint allowance,
the `DSU` acronym, a complex type in `yaku.rs`, and a test-only dead constant.
With only these four existing lint categories allowed, all targets in the
three relevant crates pass `-D warnings`. New analysis code introduces no
additional Clippy findings.

## Limits

This is finite-horizon closed self-draw EV, not a full multiplayer evaluator.
It excludes riichi and situation-specific bonus yaku, calls, ron, deal-ins,
opponent wins, honba, and deposits. Payoff is total tsumo receipts. Unseen
tiles are sampled uniformly without replacement; opponents' observations
and hidden wall locations are not simulated.

Exact search can exceed its work/memory budget before six draws. Such a
request fails explicitly. Successful reports have exact values under the
model even when the display groups subtrees. The library's existing scoring
rules determine yakuman stacking and all completed-hand prices.
