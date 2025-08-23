(function () {
    const roomHash = window.ROOM_HASH;
    const roomHashSpan = document.getElementById('roomHash');
    roomHashSpan.textContent = roomHash;

    const picker = document.getElementById('dicePicker');
    const toRoll = document.getElementById('toRoll');
    const history = document.getElementById('history');
    const playersList = document.getElementById('players');
    const rollBtn = document.getElementById('rollBtn');
    const explodingSwitch = document.getElementById('explodingSwitch');
    const roomNameInput = document.getElementById('roomName');
    const playerNameInput = document.getElementById('playerName');
    const playerColorInput = document.getElementById('playerColor');
    const saveRoomName = document.getElementById('saveRoomName');
    const savePlayerName = document.getElementById('savePlayerName');

    // Keep current player info for including in roll requests
    const storageKey = `rooms:${roomHash}:player`;
    let currentPlayerId = '';
    let currentPlayerName = '';
    let currentPlayerColor = '#88cc88';

    // Load persisted identity if exists
    try {
        const saved = JSON.parse(localStorage.getItem(storageKey) || 'null');
        if (saved && saved.id) {
            currentPlayerId = saved.id;
            currentPlayerName = saved.name || '';
            currentPlayerColor = saved.color || currentPlayerColor;
        }
    } catch (_) {
    }

    const players = new Map(); // id -> {name, color, online}
    const queue = [];

    function renderQueue() {
        toRoll.innerHTML = '';
        queue.forEach((die, idx) => {
            const btn = document.createElement('button');
            btn.textContent = die;
            btn.className = 'px-3 py-1 rounded bg-slate-800 border border-slate-700 hover:bg-slate-700';
            btn.title = 'Remove';
            btn.addEventListener('click', () => {
                queue.splice(idx, 1);
                renderQueue();
                updateRollBtn();
            });
            toRoll.appendChild(btn);
        });
    }

    function updateRollBtn() {
        rollBtn.disabled = queue.length === 0;
    }

    function renderPlayers() {
        playersList.innerHTML = '';
        for (const [, p] of players.entries()) {
            const li = document.createElement('li');
            li.className = 'flex items-center gap-2';
            const dot = document.createElement('span');
            dot.className = 'inline-block h-2.5 w-2.5 rounded-full';
            dot.style.backgroundColor = p.online ? '#22c55e' : '#64748b';
            const nameSpan = document.createElement('span');
            nameSpan.textContent = p.name;
            nameSpan.style.color = p.color;
            li.appendChild(dot);
            li.appendChild(nameSpan);
            playersList.appendChild(li);
        }
    }

    function upsertPlayer(id, name, color, online) {
        if (!id) return;
        const prev = players.get(id) || {};
        const obj = {
            name: name ?? prev.name ?? 'Player',
            color: color ?? prev.color ?? '#a0aec0',
            online: online ?? prev.online ?? false
        };
        players.set(id, obj);
        renderPlayers();
    }

    function dieShapeFor(sides, player) {
        const wrap = document.createElement('div');
        const el = document.createElement('div');
        const size = 44;
        el.style.width = `${size}px`;
        el.style.height = `${size}px`;
        el.style.display = 'inline-flex';
        el.style.alignItems = 'center';
        el.style.justifyContent = 'center';
        el.style.fontWeight = '700';
        el.style.fontSize = '16px';
        el.style.textAlign = 'center';
        el.style.textShadow = '0 1px 2px rgba(0,0,0,0.6), 0 0 2px rgba(0,0,0,0.6)';
        el.style.background = player.color;
        el.style.padding = '2px';

        const polyMap = {
            // d4 → triangle
            4: 'polygon(50% 0%, 0% 100%, 100% 100%)',
            // d6 → square
            6: 'polygon(0% 0%, 100% 0%, 100% 100%, 0% 100%)',
            // d8 → pentagon
            8: 'polygon(50% 0%, 95% 35%, 77% 100%, 23% 100%, 5% 35%)',
            // d10 → octagon
            10: 'polygon(30% 0%, 70% 0%, 100% 30%, 100% 70%, 70% 100%, 30% 100%, 0% 70%, 0% 30%)',
            // keep existing d12 shape as-is (not specified to change)
            12: 'polygon(30% 0%, 70% 0%, 100% 30%, 100% 70%, 70% 100%, 30% 100%, 0% 70%, 0% 30%)',
            // d20 → decagon (use former 10-point shape)
            20: 'polygon(50% 0%, 80% 10%, 100% 35%, 100% 65%, 80% 90%, 50% 100%, 20% 90%, 0% 65%, 0% 35%, 20% 10%)',
            // d100 → octodecagon (18-gon)
            100: 'polygon(50% 0%, 66% 5%, 79% 16%, 90% 29%, 95% 44%, 95% 56%, 90% 71%, 79% 84%, 66% 95%, 50% 100%, 34% 95%, 21% 84%, 10% 71%, 5% 56%, 5% 44%, 10% 29%, 21% 16%, 34% 5%)',
        };
        let cp = polyMap[sides] || polyMap[6];
        el.style.clipPath = cp;
        wrap.appendChild(el);
        return {wrap, el};
    }

    function bestContrastTextColor(hex) {
        if (!hex) return '#0f172a';
        const m = /^#?([0-9a-f]{6})$/i.exec(hex.trim());
        if (!m) return '#0f172a';
        const intVal = parseInt(m[1], 16);
        const r = (intVal >> 16) & 255;
        const g = (intVal >> 8) & 255;
        const b = intVal & 255;
        // luminance
        const L = 0.2126 * (r / 255) + 0.7152 * (g / 255) + 0.0722 * (b / 255);
        return L > 0.6 ? '#0f172a' : '#f8fafc'; // dark text on light bg; light text on dark bg
    }

    function prependHistoryEntry(data) {
        const li = document.createElement('li');
        li.className = 'rounded border border-slate-800 bg-slate-900/60 px-3 py-2 animate-fade-in-up';

        const header = document.createElement('div');
        header.className = 'mb-1 text-sm';
        if (data.player_id) {
            const p = players.get(data.player_id);
            const color = (p && p.color) || currentPlayerColor;
            const who = document.createElement('span');
            who.textContent = (p && p.name) || 'Someone';
            who.style.color = color;
            header.appendChild(who);
        } else {
            header.textContent = 'Someone rolled';
        }
        li.appendChild(header);

        const resultsRow = document.createElement('div');
        resultsRow.className = 'flex flex-wrap gap-2 items-center';

        if (data.results && data.results.length) {
            const sorted = data.results.slice().sort((a, b) => {
                const ar = typeof a.roll === 'number' ? a.roll : parseFloat(a.roll) || 0;
                const br = typeof b.roll === 'number' ? b.roll : parseFloat(b.roll) || 0;
                return br - ar; // largest first
            });
            sorted.forEach(r => {
                const sides = r.sides || parseInt(String(r.die).slice(1)) || 6;
                const p = data.player_id ? players.get(data.player_id) : null;
                const {wrap, el} = dieShapeFor(sides, p);
                const bg = p ? p.color : '#cbd5e1';
                el.textContent = r.roll;
                if (r.exploded) {
                    el.classList.add('dice-exploded');
                }
                wrap.style.color = bg; // currentColor drives background
                el.style.color = bestContrastTextColor(bg);
                resultsRow.appendChild(wrap);
            });
        } else if (data.dice && data.dice.length) {
            data.dice.forEach(d => {
                const sides = parseInt(String(d).slice(1)) || 6;
                const p = data.player_id ? players.get(data.player_id) : null;
                const {wrap, el} = dieShapeFor(sides, p);
                const bg = p ? p.color : currentPlayerColor;
                el.textContent = '?';
                wrap.style.color = bg;
                el.style.color = bestContrastTextColor(bg);
                resultsRow.appendChild(wrap);
            });
        }

        li.appendChild(resultsRow);
        history.prepend(li);
    }

    picker.addEventListener('click', (e) => {
        const btn = e.target.closest('button[data-die]');
        if (!btn) return;
        const die = btn.getAttribute('data-die');
        queue.push(die);
        renderQueue();
        updateRollBtn();
    });

    rollBtn.addEventListener('click', async () => {
        if (queue.length === 0) return;
        try {
            await fetch(`/rooms/${encodeURIComponent(roomHash)}/rolls`, {
                method: 'POST',
                headers: {'Content-Type': 'application/json'},
                body: JSON.stringify({dice: queue.slice(), player_id: currentPlayerId || undefined, exploding: !!(explodingSwitch && explodingSwitch.checked)})
            });
            renderQueue();
            updateRollBtn();
        } catch (e) {
            console.error('roll failed', e);
        }
    });

    saveRoomName.addEventListener('click', async () => {
        const name = roomNameInput.value.trim();
        if (!name) return;
        try {
            await fetch(`/rooms/${encodeURIComponent(roomHash)}/name`, {
                method: 'POST', headers: {'Content-Type': 'application/json'}, body: JSON.stringify({name})
            });
        } catch (e) {
            console.error('room name failed', e);
        }
    });

    function applyRoomName(name) {
        if (!name) {
            roomHashSpan.textContent = roomHash;
            document.title = `Dice Room`;
        } else {
            document.title = `${name} · Dice Room`;
            roomHashSpan.textContent = name;
        }
    }

    savePlayerName.addEventListener('click', async () => {
        const name = playerNameInput.value.trim() || currentPlayerName;
        const color = playerColorInput.value || currentPlayerColor;
        currentPlayerName = name;
        currentPlayerColor = color;
        upsertPlayer(currentPlayerId, name, color);
        try {
            localStorage.setItem(storageKey, JSON.stringify({
                id: currentPlayerId,
                name: currentPlayerName,
                color: currentPlayerColor
            }));
        } catch (_) {
        }
        try {
            await fetch(`/rooms/${encodeURIComponent(roomHash)}/player`, {
                method: 'POST',
                headers: {'Content-Type': 'application/json'},
                body: JSON.stringify({id: currentPlayerId, name, color})
            });
        } catch (e) {
            console.error('player name failed', e);
        }
    });

    const rollAudio = new Audio('/static/roll.mp3');

    const protocol = location.protocol === 'https:' ? 'wss' : 'ws';
    const pidParam = currentPlayerId ? `?pid=${encodeURIComponent(currentPlayerId)}` : '';
    const ws = new WebSocket(`${protocol}://${location.host}/rooms/${encodeURIComponent(roomHash)}/ws${pidParam}`);

    ws.addEventListener('message', (event) => {
        try {
            const data = JSON.parse(event.data);
            if (data.type === 'rolls') {
                try {
                    rollAudio.currentTime = 0;
                    rollAudio.play();
                } catch (_) {
                }
                prependHistoryEntry(data);
            } else if (data.type === 'room_name') {
                applyRoomName(data.name);
            } else if (data.type === 'player_name') {
                const id = data.id;
                const name = data.name;
                const color = data.color;
                upsertPlayer(id, name, color);
            } else if (data.type === 'presence') {
                upsertPlayer(data.id, undefined, undefined, !!data.online);
            } else if (data.type === 'initial_state') {
                applyRoomName(data.room_name || null);
                if (data.you) {
                    currentPlayerId = data.you.id;
                    currentPlayerName = data.you.name;
                    currentPlayerColor = data.you.color;
                    try {
                        localStorage.setItem(storageKey, JSON.stringify({
                            id: currentPlayerId,
                            name: currentPlayerName,
                            color: currentPlayerColor
                        }));
                    } catch (_) {
                    }
                    playerNameInput.value = currentPlayerName;
                    playerColorInput.value = currentPlayerColor;
                    upsertPlayer(currentPlayerId, currentPlayerName, currentPlayerColor, true);
                }
                (data.players || []).forEach(p => upsertPlayer(p.id, p.name, p.color, !!p.online));
                (data.rolls || []).forEach(r => {
                    prependHistoryEntry(r);
                });
            }
        } catch (e) {
            console.error('bad ws message', e);
        }
    });

    updateRollBtn();
})();
