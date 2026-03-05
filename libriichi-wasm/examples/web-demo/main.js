import init, { analyzeHand } from 'libriichi-wasm';

async function run() {
    // Initialize WASM
    await init();

    const handInput = document.getElementById('handInput');
    const mgInput = document.getElementById('mgInput');
    const pgInput = document.getElementById('pgInput');
    const analyzeBtn = document.getElementById('analyzeBtn');
    const output = document.getElementById('output');

    analyzeBtn.addEventListener('click', () => {
        const handStr = handInput.value.trim();
        const mg = parseInt(mgInput.value);
        const pg = parseInt(pgInput.value);

        if (!handStr) return;

        try {
            const root = analyzeHand(handStr, mg, pg);
            output.innerHTML = '';
            output.appendChild(renderGroup(root));
        } catch (e) {
            output.innerHTML = `<div class="error">Error: ${e.message}</div>`;
        }
    });

    // Initial analysis
    analyzeBtn.click();
}

function renderGroup(tg) {
    const container = document.createElement('div');
    container.className = 'group-node';

    const header = document.createElement('div');
    header.className = 'group-header';
    header.textContent = `Group: ${formatTiles(tg.tiles)} [M=${tg.goal[0]}, P=${tg.goal[1]}]`;
    container.appendChild(header);

    tg.views.forEach((view, i) => {
        const viewDiv = document.createElement('div');
        viewDiv.className = 'view-node';
        
        if (tg.views.length > 1) {
            const label = document.createElement('div');
            label.className = 'view-label';
            label.textContent = `View ${i + 1}`;
            viewDiv.appendChild(label);
        }

        view.forEach(node => {
            if ('Block' in node) {
                const blockSpan = document.createElement('span');
                blockSpan.className = 'block-node';
                blockSpan.textContent = formatBlock(node.Block);
                viewDiv.appendChild(blockSpan);
            } else if ('Group' in node) {
                viewDiv.appendChild(renderGroup(node.Group));
            }
        });

        container.appendChild(viewDiv);
    });

    return container;
}

function formatTiles(tiles) {
    if (!tiles || tiles.length === 0) return "-";
    let out = "";
    let lastSuffix = "";
    for (const t of tiles) {
        const { num, suffix } = tileToInfo(t);
        if (suffix !== lastSuffix && out !== "") {
            out += lastSuffix;
        }
        out += num;
        lastSuffix = suffix;
    }
    out += lastSuffix;
    return out;
}

function tileToInfo(tile) {
    if (tile < 9) return { num: tile + 1, suffix: "m" };
    if (tile < 18) return { num: tile - 8, suffix: "p" };
    if (tile < 27) return { num: tile - 17, suffix: "s" };
    return { num: tile - 26, suffix: "z" };
}

function formatBlock(block) {
    const type = Object.keys(block)[0];
    const val = block[type];
    
    switch (type) {
        case 'Shuntsu': return `[${formatTiles([val, val + 1, val + 2])}]`;
        case 'Kotsu': return `[${formatTiles([val, val, val])}]`;
        case 'Pair': return `[${formatTiles([val, val])}]`;
        case 'Ryanmen':
        case 'Kanchan':
        case 'Penchan': return `(${formatTiles(val)})`;
        case 'Isolated': return `(${formatTiles([val])})`;
        default: return JSON.stringify(block);
    }
}

run();
