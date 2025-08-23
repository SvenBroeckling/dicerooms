(function(){
  const roomHash = window.ROOM_HASH;
  document.getElementById('roomHash').textContent = roomHash;

  const picker = document.getElementById('dicePicker');
  const toRoll = document.getElementById('toRoll');
  const history = document.getElementById('history');
  const players = document.getElementById('players');
  const rollBtn = document.getElementById('rollBtn');
  const roomNameInput = document.getElementById('roomName');
  const playerNameInput = document.getElementById('playerName');
  const saveRoomName = document.getElementById('saveRoomName');
  const savePlayerName = document.getElementById('savePlayerName');

  const queue = [];

  function renderQueue(){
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

  function updateRollBtn(){
    rollBtn.disabled = queue.length === 0;
  }

  picker.addEventListener('click', (e) => {
    const btn = e.target.closest('button[data-die]');
    if(!btn) return;
    const die = btn.getAttribute('data-die');
    queue.push(die);
    renderQueue();
    updateRollBtn();
  });

  rollBtn.addEventListener('click', async () => {
    if(queue.length === 0) return;
    try {
      await fetch(`/rooms/${encodeURIComponent(roomHash)}/rolls`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ dice: queue.slice() })
      });
      renderQueue();
      updateRollBtn();
    } catch (e) {
      console.error('roll failed', e);
    }
  });

  saveRoomName.addEventListener('click', async () => {
    const name = roomNameInput.value.trim();
    if(!name) return;
    try {
      await fetch(`/rooms/${encodeURIComponent(roomHash)}/name`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ name })
      });
    } catch (e) { console.error('room name failed', e); }
  });

  savePlayerName.addEventListener('click', async () => {
    const name = playerNameInput.value.trim();
    if(!name) return;
    try {
      await fetch(`/rooms/${encodeURIComponent(roomHash)}/player`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ name })
      });
    } catch (e) { console.error('player name failed', e); }
  });

  // WebSocket
  const protocol = location.protocol === 'https:' ? 'wss' : 'ws';
  const ws = new WebSocket(`${protocol}://${location.host}/rooms/${encodeURIComponent(roomHash)}/ws`);

  ws.addEventListener('message', (event) => {
    try {
      const data = JSON.parse(event.data);
      if(data.type === 'rolls') {
        const li = document.createElement('li');
        const parts = data.results.map(r => `${r.die}: ${r.roll}`).join(', ');
        li.textContent = parts || `Rolled: ${data.dice.join(', ')}`;
        li.className = 'rounded border border-slate-800 bg-slate-900/60 px-3 py-2';
        history.prepend(li);
      } else if(data.type === 'room_name') {
        // Show room name at top
        document.title = `${data.name} · Dice Room`;
        const hashSpan = document.getElementById('roomHash');
        hashSpan.textContent = `${roomHash} — ${data.name}`;
      } else if(data.type === 'player_name') {
        const name = data.name;
        // Add to players list if not present
        if(!Array.from(players.children).some(li => li.textContent === name)) {
          const li = document.createElement('li');
          li.textContent = name;
          players.appendChild(li);
        }
      }
    } catch (e) {
      console.error('bad ws message', e);
    }
  });

  updateRollBtn();
})();
