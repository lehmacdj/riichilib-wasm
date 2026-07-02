import initWasm, {
  init,
  analyzeHand,
  shapeStats,
} from '../pkg/libriichi_wasm.js';
import { readFile } from 'node:fs/promises';

// The pkg is built with `wasm-pack build --target web`; under
// Node we must hand the wasm bytes to the init function since
// fetch(file://...) is unsupported.
const wasmUrl = new URL('../pkg/libriichi_wasm_bg.wasm', import.meta.url);
await initWasm({ module_or_path: await readFile(wasmUrl) });
init();

console.log("--- Testing analyzeHand WASM Binding ---");

const TILE_NAMES = [];
for (const [suffix, base] of [["m", 0], ["p", 9], ["s", 18]]) {
    for (let i = 1; i <= 9; i++) TILE_NAMES[base + i - 1] = `${i}${suffix}`;
}
for (let i = 1; i <= 7; i++) TILE_NAMES[26 + i] = `${i}z`;

const fmtTiles = tiles => tiles.map(t => TILE_NAMES[t]).join(" ") || "-";
const fmtGoals = goals => goals.map(([m, p]) => `${m}m+${p}p`).join(" | ");

function test(hand, mg, pg) {
    console.log(`\nAnalyzing: ${hand} [MG=${mg}, PG=${pg}]`);
    try {
        const root = analyzeHand(hand, mg, pg);
        console.log("Goals:", fmtGoals(root.goals));
        console.log("Distance:", root.stats.distance);
        console.log(`Acceptance: ${fmtTiles(root.stats.acceptance)} {${root.stats.acceptance_count}}`);
        console.log(`Improvements: ${fmtTiles(root.stats.improvements)} {${root.stats.improvement_count}}`);
        console.log("Views:", root.views.length);
        root.views.forEach((view, i) => {
            console.log(`  View ${i + 1}: ${view.nodes.length} node(s), acc ${fmtTiles(view.acceptance)}`);
        });

        // Basic branching check for 23456m
        if (hand === '23456m') {
            if (root.views.length > 1) {
                console.log("✓ Correct: Root branched into multiple views");
            } else {
                const branchingGroup = root.views[0].nodes
                    .find(n => n.Group && n.Group.views.length > 1);
                console.log(branchingGroup
                    ? "✓ Correct: Found nested branching group"
                    : "✗ Error: No branching found at root or nested level");
            }
        }

        // Check flattening for 123789m
        if (hand === '123789m') {
            const blocks = root.views[0].nodes.filter(n => 'Block' in n);
            console.log(blocks.length >= 2
                ? "✓ Correct: 123789m was flattened to root"
                : "✗ Error: 123789m should be flattened");
        }
    } catch (e) {
        console.error("Analysis Failed:", e.stack);
    }
}

test('23456m', 2, 0);
test('123789m', 2, 0);
test('123m456p789s11z', 4, 0);
test('45666p77z', 2, 1);

console.log("\n--- Testing refined analyzeHand ---");
{
    const flat = analyzeHand('1112345678999m', 4, 1);
    const refined = analyzeHand('1112345678999m', 4, 1, true);
    const nested = refined.views.some(v => v.nodes.some(n => 'Group' in n));
    console.log(`nine gates: ${flat.views.length} flat views -> ${refined.views.length} refined views`);
    console.log(nested
        ? "✓ Correct: refined views contain nested groups"
        : "✗ Error: expected nested groups in refined views");
}

console.log("\n--- Testing shapeStats WASM Binding ---");
for (const [hand, mg, pg] of [["46m", 1, 0], ["45m", 1, 0], ["4556m", 1, 1]]) {
    const s = shapeStats(hand, mg, pg);
    console.log(`${hand} -> dist ${s.distance}, acc ${fmtTiles(s.acceptance)} {${s.acceptance_count}}, imp ${fmtTiles(s.improvements)} {${s.improvement_count}}`);
}
