// Build the CLI and web-target WASM before running this integration check.
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { execFileSync } from 'node:child_process';
import init, { analyzeDiscardEv } from './web-demo/ev-pkg/libriichi_wasm.js';

await init({ module_or_path: await readFile(new URL(
  './web-demo/ev-pkg/libriichi_wasm_bg.wasm', import.meta.url)) });
const cli = new URL('../../target/release/analyze_hand', import.meta.url).pathname;

function equal(actual, expected, path = 'report') {
  if (typeof actual === 'number') {
    assert.ok(Math.abs(actual - expected) < 1e-8, `${path}: ${actual} != ${expected}`);
  } else if (actual && typeof actual === 'object') {
    assert.deepEqual(Object.keys(actual).sort(), Object.keys(expected).sort(), path);
    for (const key of Object.keys(actual)) equal(actual[key], expected[key], `${path}.${key}`);
  } else {
    assert.equal(actual, expected, path);
  }
}

const fixtures = [
  { hand: '123m123p123s11z45s9m', horizon: 2 },
  { hand: '123m123p123s11z46s9m', horizon: 1,
    pool: '50s', dora_indicators: '4s', seat: '1z' },
  { hand: '19m19p19s1234567z5m', horizon: 1, pool: '1m2p' },
  { hand: '1112223334445z9m', horizon: 1, pool: '5z' },
  { hand: '147m147p147s1234z5m', horizon: 1, pool: '2z' },
];
for (const request of fixtures) {
  const args = [request.hand, '--fractal', '--json', '--horizon', String(request.horizon)];
  for (const [key, flag] of [['pool', '--pool'], ['dora_indicators', '--dora'], ['seat', '--seat']]) {
    if (request[key]) args.push(flag, request[key]);
  }
  const native = JSON.parse(execFileSync(cli, args, { maxBuffer: 16 * 1024 * 1024 }));
  const wasm = JSON.parse(analyzeDiscardEv(JSON.stringify(request)));
  equal(wasm, native);
  console.log(`CLI/WASM agree: ${request.hand} (${request.horizon} draws)`);
}
for (const request of [
  { hand: '8z' },
  { hand: fixtures[0].hand, horizon: 9 },
  { hand: fixtures[0].hand, max_work: 1 },
]) {
  assert.throws(() => analyzeDiscardEv(JSON.stringify(request)));
}
console.log('Invalid inputs and exhausted budgets produce JavaScript errors.');
