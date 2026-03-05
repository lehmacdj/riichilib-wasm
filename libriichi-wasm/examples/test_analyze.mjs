import {
  init,
  analyzeHand,
} from '../pkg/libriichi_wasm.js';

init();

console.log("--- Testing analyzeHand WASM Binding ---");

function test(hand, mg, pg) {
    console.log(`\nAnalyzing: ${hand} [MG=${mg}, PG=${pg}]`);
    try {
        const root = analyzeHand(hand, mg, pg);
        console.log("Result (Goal):", root.goal);
        console.log("Tiles Count:", root.tiles.length);
        console.log("Views Count:", root.views.length);
        
        // Basic depth check for 23456m branching
        if (hand === '23456m') {
            // The root view should contain the branching group now that we fixed flattening
            // Wait, if it branched, it stays as a Group node in the view.
            console.log("Root View[0] structure:", JSON.stringify(root.views[0], null, 2));
            
            if (root.views.length > 1) {
                console.log("✓ Correct: Root branched into multiple views");
            } else {
                console.log("Root has 1 view, checking if it contains a branching Group node...");
                const nodes = root.views[0];
                const branchingGroup = nodes.find(n => n.Group && n.Group.views.length > 1);
                if (branchingGroup) {
                    console.log("✓ Correct: Found nested branching group");
                } else {
                    console.log("✗ Error: No branching found at root or nested level");
                }
            }
        }

        // Check flattening for 123789m
        if (hand === '123789m') {
            const rootNodes = root.views[0];
            const blocks = rootNodes.filter(n => 'Block' in n);
            console.log("Root level blocks:", blocks.length);
            if (blocks.length >= 2) {
                console.log("✓ Correct: 123789m was flattened to root");
            } else {
                console.log("✗ Error: 123789m should be flattened");
            }
        }

    } catch (e) {
        console.error("Analysis Failed:", e.stack);
    }
}

test('23456m', 2, 0);
test('123789m', 2, 0);
test('123m456p789s11z', 4, 0);
test('45666p77z', 1, 1);
