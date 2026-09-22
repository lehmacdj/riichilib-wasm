import init, { analyzeDiscardEv } from './ev-pkg/libriichi_wasm.js';

const ready = init();
self.onmessage = async ({ data }) => {
  try {
    await ready;
    const report = JSON.parse(analyzeDiscardEv(JSON.stringify(data)));
    self.postMessage({ report });
  } catch (error) {
    self.postMessage({ error: error.message || String(error) });
  }
};
