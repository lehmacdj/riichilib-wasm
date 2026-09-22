const $ = id => document.getElementById(id);
const pct = n => `${(100 * n).toFixed(1)}%`;
const number = n => n.toLocaleString(undefined, { maximumFractionDigits: 1 });
const escape = text => String(text).replace(/[&<>"']/g, c =>
  ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c]);
let report;
let worker;
let pinned = [];
let preview;

function element(tag, className, text) {
  const el = document.createElement(tag);
  if (className) el.className = className;
  if (text !== undefined) el.textContent = text;
  return el;
}

function setBusy(busy) {
  $('analyze').disabled = busy;
  $('cancel').hidden = !busy;
  $('analysis-form').setAttribute('aria-busy', busy);
}

function analyze(event) {
  event?.preventDefault();
  worker?.terminate();
  $('error').hidden = true;
  $('results').hidden = true;
  setBusy(true);
  $('status').textContent = 'Computing exact adaptive discard choices…';
  const start = performance.now();
  worker = new Worker(new URL('./fractal-worker.js', import.meta.url), { type: 'module' });
  worker.onmessage = ({ data }) => {
    worker.terminate();
    worker = undefined;
    setBusy(false);
    if (data.error) {
      $('error').textContent = data.error;
      $('error').hidden = false;
      $('status').textContent = 'No partial results were used.';
      return;
    }
    report = data.report;
    pinned = [report.candidates[0].discard_id];
    preview = report.candidates[1]?.discard_id ?? pinned[0];
    $('depth').max = report.request.horizon;
    $('depth').value = report.request.horizon;
    $('results').hidden = false;
    $('status').textContent = `${report.candidates.length} discards · ${report.unseen_tiles} unseen tiles · `
      + `${report.request.horizon} own draws · ${((performance.now() - start) / 1000).toFixed(2)}s`;
    renderTiles();
    render();
    renderStats();
  };
  worker.onerror = event => {
    setBusy(false);
    $('error').hidden = false;
    $('error').textContent = `The analysis worker could not start: ${event.message}`;
    $('status').textContent = 'Analysis unavailable.';
    worker?.terminate();
    worker = undefined;
  };
  worker.postMessage({
    hand: $('hand').value, horizon: Number($('horizon').value),
    visible: $('visible').value, dora_indicators: $('dora').value,
    seat: $('seat').value, round: $('round').value,
    pool: $('pool').value.trim() || null,
    red_fives: $('reds').checked ? [1, 1, 1] : [0, 0, 0],
    max_work: Number($('budget').value), max_nodes: 512,
  });
}

function renderTiles() {
  $('tiles').replaceChildren();
  // Physical tile order, while the report itself ranks candidates by EV.
  [...report.candidates].sort((a, b) => a.discard_id - b.discard_id).forEach(c => {
    const b = element('button', 'tile');
    b.type = 'button';
    b.dataset.discard = c.discard_id;
    b.setAttribute('aria-label', `Discard ${c.discard}, EV ${number(c.ev)} points, win ${pct(c.win_probability)}`);
    b.append(element('strong', '', c.discard), element('small', '', `${number(c.ev)} EV`));
    b.append(element('small', '', `${pct(c.win_probability)} win`));
    const show = () => { preview = c.discard_id; render(); };
    b.addEventListener('pointerenter', show);
    b.addEventListener('focus', show);
    b.addEventListener('click', () => {
      if (pinned.includes(c.discard_id)) pinned = pinned.filter(id => id !== c.discard_id);
      else pinned = [...pinned.slice(-2), c.discard_id];
      render();
    });
    $('tiles').append(b);
  });
}

function detail(node) {
  const action = node.status === 'win' ? 'accept tsumo'
    : node.discard ? `discard ${node.discard}` : 'choose the initial discard';
  return `Draw ${node.depth}${node.draw ? `: ${node.draw}` : ''} → ${action}. `
    + `Path ${pct(node.path_probability)}; winning futures ${pct(node.winning_mass)}; `
    + `EV contribution ${number(node.ev_contribution)} points; `
    + `mean winning payoff ${number(node.mean_win_points)}.`
    + (node.grouped ? ' Grouped subtree: exact totals, further branches not expanded.' : '')
    + (node.status === 'no_win' ? ' No win is reachable within the remaining horizon.' : '');
}

function chart(candidate, reference, { small = false } = {}) {
  const denominator = $('width-mode').value === 'absolute' ? 1
    : report.best_win_probability || 1;
  const horizon = report.request.horizon;
  const depth = Number($('depth').value);
  const front = small || $('camera').value === 'front';
  const maximum = report.scales.find(s => s.name === 'automatic').reference_points;
  const capacity = Math.max(1, maximum / reference);
  const xScale = front ? 430 : 345;
  const yScale = 170 / capacity;
  const origin = [83, 274];
  const project = (x, y, z) => [origin[0] + x * xScale + (front ? 0 : z * 100 / horizon),
    origin[1] - y * yScale - (front ? 0 : z * 62 / horizon)];
  const points = vertices => vertices.map(p => project(...p).join(',')).join(' ');
  const line = (a, b, klass = 'grid') => {
    const [x1, y1] = project(...a), [x2, y2] = project(...b);
    return `<line class="${klass}" x1="${x1}" y1="${y1}" x2="${x2}" y2="${y2}"/>`;
  };
  const svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
  svg.setAttribute('viewBox', '0 0 620 380');
  svg.setAttribute('class', 'cube');
  svg.setAttribute('role', 'img');
  svg.setAttribute('aria-label', `Discard ${candidate.discard}: width ${pct(candidate.win_probability)}, `
    + `EV ${number(candidate.ev)} points, ${horizon} own draws. Reference ${number(reference)} points.`);
  let markup = `<title>Discard ${candidate.discard}: probability × value × time</title>`;
  for (const h of [0, capacity / 2, capacity]) {
    markup += line([0, h, 0], [1, h, 0]);
    const [, y] = project(0, h, 0);
    markup += `<text x="75" y="${y + 4}" text-anchor="end">${number(h * reference)}</text>`;
  }
  markup += `<text x="15" y="55">Payoff</text>`;
  // A visible reference line makes heights above one explicit, without clipping.
  const [, referenceY] = project(0, 1, 0);
  markup += `<line x1="${origin[0]}" x2="${origin[0] + xScale}" y1="${referenceY}" y2="${referenceY}" stroke="#94aa94" stroke-dasharray="4 4"/>`;
  if (!front) {
    for (let z = 0; z <= horizon; z++) {
      markup += line([0, 0, z], [1, 0, z]);
      const [x, y] = project(1, 0, z);
      markup += `<text x="${x + 8}" y="${y + 5}">${z}</text>`;
    }
    const [x, y] = project(1, 0, horizon);
    markup += `<text x="${x - 10}" y="${y - 15}" text-anchor="end">Own draws</text>`;
    markup += line([0, 0, 0], [0, 0, horizon]);
    markup += line([1, 0, 0], [1, 0, horizon]);
  }
  const visible = front ? [candidate.nodes[0]]
    : candidate.nodes.filter(n => n.depth <= depth);
  visible.sort((a, b) => b.depth - a.depth || b.x - a.x);
  for (const n of visible) {
    const x = n.x / denominator;
    const w = n.winning_mass / denominator;
    const h = n.mean_win_points / reference;
    const z = front ? 0 : n.depth;
    if (n.status === 'no_win') {
      if (!$('show-no-win').checked) continue;
      const [px, py] = project(x, 0, z);
      markup += `<g class="branch" tabindex="0" data-node="${n.id}" aria-label="${escape(detail(n))}">`
        + `<title>${escape(detail(n))}</title><path d="M${px - 3},${py - 3}l6,6m-6,0l6,-6" stroke="#ad6666" stroke-width="1.5"/></g>`;
      continue;
    }
    const zEnd = front ? 0 : Math.min(depth + .6, n.children.length ? z + 1 : horizon + .6);
    const fill = n.status === 'win' ? '#167c66' : '#c88927';
    const opacity = front ? .8 : n.status === 'win' ? .82 : .23;
    markup += `<g class="branch" tabindex="0" data-node="${n.id}" aria-label="${escape(detail(n))}"><title>${escape(detail(n))}</title>`;
    markup += `<polygon points="${points([[x, h, z], [x + w, h, z], [x + w, h, zEnd], [x, h, zEnd]])}" fill="${fill}" fill-opacity="${opacity}" stroke="${fill}" stroke-width=".55"/>`;
    markup += `<polygon points="${points([[x + w, 0, z], [x + w, h, z], [x + w, h, zEnd], [x + w, 0, zEnd]])}" fill="${fill}" fill-opacity="${opacity * .6}" stroke="${fill}" stroke-width=".5"/>`;
    markup += `<polygon points="${points([[x, 0, z], [x + w, 0, z], [x + w, h, z], [x, h, z]])}" fill="${fill}" fill-opacity="${opacity}" stroke="${fill}" stroke-width=".75"${n.grouped ? ' stroke-dasharray="3 2"' : ''}/></g>`;
  }
  // Two aligned rulers: absolute probability and fraction of best candidate.
  for (const fraction of [0, .25, .5, .75, 1]) {
    const x = origin[0] + fraction * xScale;
    markup += `<text x="${x}" y="303" text-anchor="middle">${pct(fraction * denominator)}</text>`;
    const relative = report.best_win_probability ? fraction * denominator / report.best_win_probability : 0;
    markup += `<text x="${x}" y="348" text-anchor="middle">${pct(relative)}</text>`;
  }
  markup += '<text x="83" y="321">Win probability</text><text x="83" y="369">Relative to widest discard</text>';
  if (candidate.win_probability === 0) markup += '<text x="270" y="190" text-anchor="middle">No reachable win in this horizon</text>';
  svg.innerHTML = markup;
  svg.querySelectorAll('[data-node]').forEach(g => {
    const show = () => { $('branch-detail').textContent = detail(candidate.nodes[Number(g.dataset.node)]); };
    g.addEventListener('pointerenter', show);
    g.addEventListener('focus', show);
  });
  return svg;
}

function card(c, reference) {
  const article = element('article', 'candidate');
  const heading = element('div', 'candidate-heading');
  heading.append(element('h3', '', `Discard ${c.discard}`));
  const pin = element('button', '', pinned.includes(c.discard_id) ? 'Unpin' : 'Pin comparison');
  pin.addEventListener('click', () => {
    if (pinned.includes(c.discard_id)) pinned = pinned.filter(id => id !== c.discard_id);
    else pinned = [...pinned.slice(-2), c.discard_id];
    render();
  });
  heading.append(pin);
  article.append(heading);
  const numbers = element('div', 'numbers');
  for (const [label, value] of [['EV points', number(c.ev)], ['win chance', pct(c.win_probability)],
    ['shanten', c.shanten], ['live ukeire', c.ukeire]]) {
    const span = element('span', '', label);
    span.prepend(element('b', '', value));
    numbers.append(span);
  }
  article.append(numbers, chart(c, reference));
  const bar = element('div', 'probability');
  bar.setAttribute('role', 'img');
  bar.setAttribute('aria-label', `Full probability: ${pct(c.win_probability)} win, ${pct(c.no_win_probability)} no win`);
  const fill = element('span');
  fill.style.width = `${100 * c.win_probability}%`;
  bar.append(fill);
  const labels = element('div', 'probability-labels');
  labels.append(element('span', '', `Win ${pct(c.win_probability)}`),
    element('span', '', `No win ${pct(c.no_win_probability)} · full 100%`));
  article.append(bar, labels);
  const timing = element('div', 'timing');
  c.cumulative_win_probability.forEach((p, i) => timing.append(element('span', '', `By draw ${i + 1}: ${pct(p)}`)));
  article.append(timing);
  const relative = report.best_win_probability ? c.win_probability / report.best_win_probability : 0;
  article.append(element('p', '', `${pct(relative)} of widest · mean win ${number(c.mean_win_points)} points`
    + (c.grouped_nodes ? ` · ${c.grouped_nodes} grouped subtrees (exact totals)` : '')));
  return article;
}

function render() {
  if (!report) return;
  $('depth-value').value = $('depth').value;
  document.querySelectorAll('.tile').forEach(b => {
    b.setAttribute('aria-pressed', pinned.includes(Number(b.dataset.discard)));
    b.classList.toggle('preview', Number(b.dataset.discard) === preview);
  });
  const ids = [...new Set([...pinned, preview])].filter(id => id !== undefined);
  const reference = report.scales.find(s => s.name === $('value-scale').value).reference_points;
  $('comparison').replaceChildren(...ids.map(id => card(report.candidates.find(c => c.discard_id === id), reference)));
  const c = report.candidates.find(c => c.discard_id === preview) || report.candidates[0];
  $('scale-comparison').replaceChildren(...report.scales.map(scale => {
    const section = element('section', 'scale');
    section.append(element('h3', '', `${scale.name[0].toUpperCase()}${scale.name.slice(1)} · ${number(scale.reference_points)} points`));
    section.append(chart(c, scale.reference_points, { small: true }));
    const probabilityReference = $('width-mode').value === 'absolute' ? 1 : report.best_win_probability || 1;
    section.append(element('p', '', `Discard ${c.discard} · height ${(c.mean_win_points / scale.reference_points).toFixed(3)} · front area ${(c.ev / (probabilityReference * scale.reference_points)).toFixed(3)}`));
    return section;
  }));
  $('scale-explanation').textContent = 'Recommended: mangan as a stable value reference, with shared automatic framing for tall hands. '
    + 'Yakuman compresses ordinary hands to one quarter of that height. Automatic makes this hand easier to inspect, '
    + 'but its reference changes between hands. All scales are linear; all candidates share the same ruler. '
    + 'The dotted line marks one reference unit. These previews show the hovered discard’s front face.';
}

function renderStats() {
  $('stats').replaceChildren(...report.candidates.map(c => {
    const tr = element('tr');
    [c.discard, c.shanten, c.ukeire, pct(c.win_probability), pct(c.no_win_probability),
      number(c.ev), c.mean_win_draw === null ? '—' : number(c.mean_win_draw)]
      .forEach(value => tr.append(element('td', '', value)));
    return tr;
  }));
  $('assumptions').replaceChildren(...report.assumptions.map(a => element('li', '', a)));
  $('diagnostics').textContent = `${number(report.work)} search operations · ${number(report.cached_states)} cached states · schema v${report.schema_version}`;
}

$('analysis-form').addEventListener('submit', analyze);
$('cancel').addEventListener('click', () => {
  worker?.terminate();
  worker = undefined;
  setBusy(false);
  $('status').textContent = 'Analysis cancelled. Reduce the horizon for a smaller search.';
});
for (const id of ['width-mode', 'value-scale', 'depth', 'show-no-win', 'camera']) {
  $(id).addEventListener('input', render);
}
$('download').addEventListener('click', () => {
  const url = URL.createObjectURL(new Blob([JSON.stringify(report, null, 2)], { type: 'application/json' }));
  const a = element('a');
  a.href = url;
  a.download = 'tile-ev-fractal.json';
  a.click();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
});
analyze();
