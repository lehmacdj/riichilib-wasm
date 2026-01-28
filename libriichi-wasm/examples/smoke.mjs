import {
  init,
  PlayerState,
  calcShanten,
  calcPoint,
} from '../pkg/libriichi_wasm.js';

init();

// Test shanten calculation (uses tenhou format)
// 12223456m 78889p 2m = complete hand (-1 shanten)
console.log(
  'shanten (complete):',
  calcShanten('12223456m 78889p 2m', 4),
);

// 1111m 333p 222s 444z = 1-shanten
console.log(
  'shanten (1-shanten):',
  calcShanten('1111m 333p 222s 444z', 4),
);

const pt = calcPoint(false, 30, 4);
console.log('point (ko, 30fu 4han):', pt);

const ps = new PlayerState(0);
const cans = ps.update(
  JSON.stringify({
    type: 'start_kyoku',
    bakaze: 'E',
    dora_marker: '5s',
    kyoku: 1,
    honba: 0,
    kyotaku: 0,
    oya: 0,
    scores: [25000, 25000, 25000, 25000],
    tehais: [
      [
        '1m', '2m', '3m', '4p', '5p', '6p',
        '7s', '8s', '9s', 'E', 'S', 'W', 'N',
      ],
      [
        '?', '?', '?', '?', '?', '?',
        '?', '?', '?', '?', '?', '?', '?',
      ],
      [
        '?', '?', '?', '?', '?', '?',
        '?', '?', '?', '?', '?', '?', '?',
      ],
      [
        '?', '?', '?', '?', '?', '?',
        '?', '?', '?', '?', '?', '?', '?',
      ],
    ],
  }),
);
console.log('start_kyoku cans:', cans);

const cans2 = ps.update(
  JSON.stringify({ type: 'tsumo', actor: 0, pai: 'E' }),
);
console.log('after tsumo cans:', cans2);
console.log('shanten:', ps.shanten);
console.log('tehai:', ps.tehai);
console.log('waits:', ps.waits);
console.log('at_furiten:', ps.atFuriten);
console.log('brief_info:', ps.briefInfo());
