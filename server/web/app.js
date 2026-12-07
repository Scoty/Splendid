// Splendid server page. Plain DOM, no framework, no innerHTML: every string that came from a
// TV (names, logs, preferences) is set as text.
'use strict';

const TOKEN_KEY = 'splendid.token';
const SOURCES = ['launcher', 'supervisor', 'boot', 'system'];
const state = {
  devices: new Map(),
  logs: new Map(),
  follow: null,
  source: 'launcher',
  socket: null,
  /** The TV whose page is mounted. */
  shown: null,
  // TVs that asked to connect from the TV, waiting for approval here.
  requests: [],
  // LG TVs found on the network (null until the first search this visit).
  network: null,
  scanning: false,
};

// Where the TV asks to connect from (the launcher's own wording).
const TV_PATH = 'Settings › System › Splendid as Home › Splendid server';

function storage(fn, fallback) {
  try {
    return fn(window.localStorage);
  } catch {
    return fallback;
  }
}
const token = () => storage((s) => s.getItem(TOKEN_KEY), null);

function h(tag, attrs, ...children) {
  const el = document.createElement(tag);
  for (const [key, value] of Object.entries(attrs || {})) {
    if (value === undefined || value === null || value === false) continue;
    if (key.startsWith('on')) el.addEventListener(key.slice(2), value);
    else if (key === 'class') el.className = value;
    else el.setAttribute(key, value === true ? '' : value);
  }
  for (const child of children.flat()) {
    if (child === null || child === undefined || child === false) continue;
    el.append(child instanceof Node ? child : document.createTextNode(String(child)));
  }
  return el;
}
const svg = (tag, attrs) => {
  const el = document.createElementNS('http://www.w3.org/2000/svg', tag);
  for (const [k, v] of Object.entries(attrs)) el.setAttribute(k, v);
  return el;
};

function toast(message, bad) {
  const el = h('div', { class: 'toast' + (bad ? ' bad' : ''), role: 'status' }, message);
  document.body.append(el);
  setTimeout(() => el.remove(), 4200);
}

class Unpaired extends Error {}

async function api(method, path, body, raw) {
  const headers = { Authorization: 'Bearer ' + (token() || '') };
  if (body !== undefined && !raw) headers['Content-Type'] = 'application/json';
  const response = await fetch(path, {
    method,
    headers,
    body: body === undefined ? undefined : raw ? body : JSON.stringify(body),
    cache: 'no-store',
  });
  if (response.status === 401) throw new Unpaired();
  const data = await response.json().catch(() => ({}));
  if (!response.ok) throw new Error(data.error || response.statusText);
  return data;
}

function fail(error) {
  if (error instanceof Unpaired) return showPair();
  toast(error.message || String(error), true);
}

// ---- formatting -------------------------------------------------------------------------------

const pct = (v) => (v === null || v === undefined ? '–' : Math.round(v) + '%');
const deg = (v) => (v === null || v === undefined ? '–' : Math.round(v) + '°C');
function memPct(t) {
  if (!t || !t.memTotalMb || t.memAvailableMb === null || t.memAvailableMb === undefined)
    return null;
  return 100 * (1 - t.memAvailableMb / t.memTotalMb);
}
/** One point of the charts, as the server's history gives them. */
function historyPoint(t, data) {
  return {
    t,
    cpu: data.cpuPercent,
    user: data.cpuUserPercent,
    sys: data.cpuSystemPercent,
    io: data.cpuIowaitPercent,
    mem: memPct(data),
    cache:
      data.memTotalMb && data.memCacheMb != null ? (100 * data.memCacheMb) / data.memTotalMb : null,
    temp: data.temperatureC,
    mhz: data.cpuMhz,
    rx: data.netRxKbps,
    tx: data.netTxKbps,
    cores: data.corePercent,
  };
}
function hours(v) {
  if (v === null || v === undefined) return '–';
  return Math.round(v).toLocaleString() + ' h';
}
function uptime(s) {
  if (!s) return '–';
  const d = Math.floor(s / 86400),
    hr = Math.floor((s % 86400) / 3600),
    m = Math.floor((s % 3600) / 60);
  return d ? `${d}d ${hr}h` : hr ? `${hr}h ${m}m` : `${m}m`;
}
function ago(t) {
  if (!t) return 'never';
  const s = Math.max(0, Math.floor(Date.now() / 1000 - t));
  if (s < 60) return 'just now';
  if (s < 3600) return Math.floor(s / 60) + ' min ago';
  if (s < 86400) return Math.floor(s / 3600) + ' h ago';
  return new Date(t * 1000).toLocaleDateString();
}
function homeState(status) {
  if (!status) return ['Unknown', ''];
  if (status.safeMode) return ['Safe mode · LG Home', 'bad'];
  if (status.released) return ['LG Home for now', 'warn'];
  if (status.mounted) return ['Splendid is Home', 'ok'];
  if (status.enabled) return ['Taking over…', 'warn'];
  return ['LG Home', ''];
}

// ---- pairing ----------------------------------------------------------------------------------

function readPairLink() {
  const match = location.hash.match(/^#\/pair\?token=([A-Za-z0-9._~-]{16,})$/);
  if (!match) return;
  storage((s) => s.setItem(TOKEN_KEY, match[1]));
  history.replaceState(null, '', location.pathname + '#/');
}

function showPair() {
  disconnect();
  const input = h('input', {
    type: 'password',
    autocomplete: 'off',
    placeholder: 'Admin token',
    'aria-label': 'Admin token',
  });
  const save = async (event) => {
    event.preventDefault();
    storage((s) => s.setItem(TOKEN_KEY, input.value.trim()));
    route();
  };
  mount(
    h(
      'section',
      { class: 'enter' },
      h('h1', {}, 'Pair this browser'),
      h(
        'p',
        { class: 'lead' },
        'Open the pairing link printed in the server log (docker logs splendid-server), or paste the admin token here.',
      ),
      h(
        'form',
        { class: 'card inline narrow', onsubmit: save },
        h('div', {}, h('label', {}, 'Admin token'), input),
        h('button', { class: 'primary', type: 'submit' }, 'Pair'),
      ),
    ),
  );
  input.focus();
}

// ---- live events ------------------------------------------------------------------------------

function disconnect() {
  if (state.socket) {
    state.socket.onclose = null;
    state.socket.close();
    state.socket = null;
  }
  document.getElementById('live').textContent = 'offline';
  document.getElementById('live').classList.remove('on');
}

function connect() {
  if (state.socket || !token()) return;
  const url = (location.protocol === 'https:' ? 'wss://' : 'ws://') + location.host + '/api/events';
  let socket;
  try {
    socket = new WebSocket(url, ['splendid', 'token.' + token()]);
  } catch {
    return;
  }
  state.socket = socket;
  const live = document.getElementById('live');
  socket.onopen = () => {
    live.textContent = 'live';
    live.classList.add('on');
  };
  socket.onclose = () => {
    state.socket = null;
    live.textContent = 'offline';
    live.classList.remove('on');
    setTimeout(connect, 3000);
  };
  socket.onmessage = (message) => {
    let event;
    try {
      event = JSON.parse(message.data);
    } catch {
      return;
    }
    onEvent(event);
  };
}

function onEvent({ device, type, data }) {
  if (type === 'pairing') return loadRequests(data && data.status === 'approved');
  const d = state.devices.get(device) || { id: device, online: false };
  if (type === 'online') d.online = data;
  // A TV that just connected: its address marks it in "TVs on your network".
  if (type === 'online' && data && document.getElementById('network')) {
    refreshDevicesSoon();
  }
  if (type === 'hello') d.hello = data;
  if (type === 'status') d.status = data;
  if (type === 'telemetry') {
    d.telemetry = data;
    d.history = (d.history || []).concat([historyPoint(Date.now() / 1000, data)]).slice(-720);
  }
  if (type === 'log') {
    const key = device + ':' + data.source;
    const lines = (state.logs.get(key) || []).concat(data.lines).slice(-2000);
    state.logs.set(key, lines);
  }
  d.lastSeen = Date.now() / 1000;
  state.devices.set(device, d);
  refresh(device, type);
}

// ---- pages ------------------------------------------------------------------------------------

function mount(...nodes) {
  const app = document.getElementById('app');
  app.replaceChildren(...nodes);
}

async function route() {
  readPairLink();
  if (!token()) return showPair();
  connect();
  const shown = shownDevice();
  try {
    if (!shown) {
      state.shown = null;
      await showDevices();
    } else if (state.shown === shown.id && document.getElementById('page-tabs')) {
      showTab(shown.id, shown.tab);
    } else {
      await showDevice(shown.id);
      showTab(shown.id, shown.tab);
    }
  } catch (error) {
    fail(error);
  }
}

async function showDevices() {
  const { devices } = await api('GET', '/api/devices');
  for (const d of devices) state.devices.set(d.id, Object.assign(state.devices.get(d.id) || {}, d));
  const list = h('div', { class: 'grid', id: 'devices' });
  mount(
    h(
      'section',
      { class: 'enter' },
      h('h1', {}, 'Your TVs'),
      h(
        'p',
        { class: 'lead' },
        'Watch, debug and steer every Splendid TV at home. TVs connect out to this server; nothing listens on the TV.',
      ),
      h(
        'div',
        { class: 'actions mb-24' },
        h('button', { class: 'primary', onclick: addDevice }, 'Add a TV'),
      ),
      h('div', { id: 'requests' }),
      list,
    ),
    h('section', { class: 'enter mt-40', id: 'network' }),
    h('section', { class: 'enter mt-40' }, builds()),
  );
  renderDeviceCards();
  loadRequests();
  renderNetwork();
  if (state.network === null) scanNetwork();
  loadBuilds();
}

// ---- TVs asking to connect --------------------------------------------------------------------

async function loadRequests(devicesChanged) {
  if (!document.getElementById('requests')) return;
  try {
    state.requests = (await api('GET', '/api/pair')).requests;
    if (devicesChanged) await loadDevices();
  } catch (error) {
    return fail(error);
  }
  renderRequests();
  renderNetwork();
}

async function loadDevices() {
  const { devices } = await api('GET', '/api/devices');
  for (const d of devices) state.devices.set(d.id, Object.assign(state.devices.get(d.id) || {}, d));
  renderDeviceCards();
}

let devicesTimer = null;
function refreshDevicesSoon() {
  clearTimeout(devicesTimer);
  devicesTimer = setTimeout(() => {
    loadDevices()
      .then(renderNetwork)
      .catch(() => {});
  }, 500);
}

let requestsTimer = null;
function renderRequests() {
  const box = document.getElementById('requests');
  if (!box) return;
  const now = Date.now() / 1000;
  const waiting = state.requests.filter((r) => r.expires > now);
  // A request leaves the page when it expires on the server.
  clearTimeout(requestsTimer);
  if (waiting.length) {
    const next = Math.min(...waiting.map((r) => r.expires));
    requestsTimer = setTimeout(renderRequests, (next - now) * 1000 + 500);
  }
  if (!waiting.length) return box.replaceChildren();
  box.replaceChildren(
    h('h2', {}, 'Waiting to connect'),
    h('p', { class: 'lead' }, 'Approve a TV only if it shows the same code. Not yours? Deny it.'),
    h('div', { class: 'grid mb-24' }, waiting.map(requestCard)),
  );
}

function requestCard(r) {
  const name = h('input', {
    value: r.name,
    'aria-label': 'TV name',
    maxlength: '64',
    placeholder: 'Living room',
  });
  const approve = h('button', { class: 'primary' }, 'Approve');
  const deny = h('button', {}, 'Deny');
  const decide = async (yes) => {
    approve.disabled = deny.disabled = true;
    const path = '/api/pair/' + encodeURIComponent(r.id) + (yes ? '/approve' : '/deny');
    try {
      const done = await api('POST', path, yes ? { name: name.value } : {});
      toast(yes ? done.name + ' can connect now' : 'Request denied');
    } catch (error) {
      fail(error);
    }
    loadRequests(yes);
  };
  approve.onclick = () => decide(true);
  deny.onclick = () => decide(false);
  return h(
    'div',
    { class: 'card' },
    h('div', { class: 'tv-name' }, h('span', { class: 'dot wait' }), r.name),
    h(
      'div',
      { class: 'sub' },
      [r.model, r.webos && 'webOS ' + r.webos, r.address].filter(Boolean).join(' · '),
    ),
    h('div', { class: 'code', 'aria-label': 'Code ' + r.code.split('').join(' ') }, r.code),
    h('label', {}, 'Name', name),
    h('div', { class: 'actions mt-14' }, approve, deny),
  );
}

// ---- TVs on the network -----------------------------------------------------------------------

async function scanNetwork() {
  if (state.scanning) return;
  state.scanning = true;
  renderNetwork();
  try {
    state.network = (await api('GET', '/api/scan')).tvs;
  } catch (error) {
    state.network = state.network || [];
    fail(error);
  }
  state.scanning = false;
  renderNetwork();
}

function renderNetwork() {
  const box = document.getElementById('network');
  if (!box) return;
  const tvs = state.network || [];
  const asking = new Set(state.requests.map((r) => r.address));
  const look = h(
    'button',
    { onclick: scanNetwork, disabled: state.scanning },
    state.scanning ? 'Looking…' : 'Look again',
  );
  let list;
  if (!tvs.length) {
    list = h(
      'div',
      { class: 'empty' },
      state.scanning
        ? 'Looking for LG TVs…'
        : 'No LG TVs answered. A TV answers only when it is on and on the same network as ' +
            'this server (in Docker, use the host network).',
    );
  } else {
    list = h(
      'div',
      { class: 'list' },
      tvs.map((tv) => networkRow(tv, asking.has(tv.address))),
    );
  }
  box.replaceChildren(
    h('div', { class: 'heading' }, h('h2', {}, 'TVs on your network'), look),
    h(
      'p',
      { class: 'lead' },
      'To add one, open ' +
        TV_PATH +
        ' on that TV: it finds this server and asks to connect, and you approve it here.',
    ),
    list,
  );
}

function networkRow(tv, asking) {
  // Matched by the address its agent connects from (kept live as TVs connect).
  const device =
    [...state.devices.values()].find((d) => d.name && d.address === tv.address) ||
    (tv.device && state.devices.get(tv.device));
  let status;
  if (device) {
    status = h(
      'a',
      { class: 'pill ok', href: '#/tv/' + encodeURIComponent(device.id) },
      'Connected as ' + (device.name || tv.deviceName),
    );
  } else if (asking || tv.waiting) {
    status = h('span', { class: 'pill warn' }, 'Asking to connect');
  } else {
    status = h('span', { class: 'pill' }, 'Not connected');
  }
  return h(
    'div',
    { class: 'row' },
    h(
      'div',
      {},
      h('div', { class: 'row-title' }, tv.name || 'LG TV'),
      h('div', { class: 'sub' }, [tv.model, tv.address].filter(Boolean).join(' · ')),
    ),
    status,
  );
}

function deviceCard(d) {
  const t = d.telemetry || {};
  const [home, tone] = homeState(d.status);
  return h(
    'a',
    { class: 'card enter', href: '#/tv/' + encodeURIComponent(d.id) },
    h(
      'div',
      { class: 'tv-name' },
      h('span', { class: 'dot' + (d.online ? ' on' : '') }),
      d.name || d.id,
    ),
    h(
      'div',
      { class: 'sub' },
      [
        d.hello && d.hello.model,
        d.hello && d.hello.webos && 'webOS ' + d.hello.webos,
        d.hello && d.hello.appVersion && 'Splendid ' + d.hello.appVersion,
      ]
        .filter(Boolean)
        .join(' · ') || (d.online ? 'Connected' : 'Last seen ' + ago(d.lastSeen)),
    ),
    h('div', { class: 'mt-12' }, h('span', { class: 'pill ' + tone }, home)),
    h(
      'div',
      { class: 'stats' },
      h('div', { class: 'stat' }, h('b', {}, pct(t.cpuPercent)), h('span', {}, 'CPU')),
      h('div', { class: 'stat' }, h('b', {}, pct(memPct(t))), h('span', {}, 'Memory')),
      h('div', { class: 'stat' }, h('b', {}, deg(t.temperatureC)), h('span', {}, 'SoC')),
    ),
  );
}

function renderDeviceCards() {
  const list = document.getElementById('devices');
  if (!list) return;
  const devices = [...state.devices.values()].filter((d) => d.name);
  if (!devices.length) {
    list.replaceChildren(
      h('div', { class: 'empty' }, 'No TVs yet. On a TV, open ' + TV_PATH + ' to ask to connect.'),
    );
    return;
  }
  list.replaceChildren(...devices.sort((a, b) => a.name.localeCompare(b.name)).map(deviceCard));
}

function addDevice() {
  const name = h('input', { placeholder: 'Living room', 'aria-label': 'TV name', maxlength: '64' });
  const body = h(
    'div',
    {},
    h('h3', {}, 'Add a TV'),
    h(
      'p',
      {},
      'On the TV, open ' +
        TV_PATH +
        '. It finds this server and asks to connect; the request appears on this page with a ' +
        'code, and you approve it here.',
    ),
    h(
      'p',
      {},
      'Or name it here for a one-time command to run on the TV over SSH (when the TV cannot ' +
        'find this server, for example on another network).',
    ),
    h(
      'form',
      {
        class: 'inline',
        onsubmit: async (e) => {
          e.preventDefault();
          try {
            const added = await api('POST', '/api/devices', { name: name.value });
            const server = added.url || location.origin;
            body.replaceChildren(
              h('h3', {}, added.name + ' is ready'),
              h('p', {}, 'Run this on the TV (SSH as root). The token is shown only once.'),
              h(
                'code',
                { class: 'copy' },
                `printf '%s' ${added.token} | sh /media/developer/apps/usr/palm/applications/uk.scoty.splendid/tv/splendidctl remote set ${server} - ${added.key}`,
              ),
              h('p', { class: 'mt-14' }, 'The TV connects within a few seconds and appears here.'),
              h(
                'div',
                { class: 'actions' },
                h(
                  'button',
                  {
                    class: 'primary',
                    onclick: () => {
                      closeDialog();
                      route();
                    },
                  },
                  'Done',
                ),
              ),
            );
          } catch (error) {
            fail(error);
          }
        },
      },
      h('div', {}, name),
      h('button', { class: 'primary', type: 'submit' }, 'Create'),
    ),
  );
  openDialog(body);
  name.focus();
}

// ---- builds -----------------------------------------------------------------------------------

function builds(deviceId) {
  const file = h('input', { type: 'file', accept: '.ipk', 'aria-label': 'Build file' });
  const upload = async () => {
    const f = file.files[0];
    if (!f) return toast('Choose an .ipk first', true);
    try {
      await api(
        'POST',
        '/api/builds?name=' + encodeURIComponent(f.name),
        await f.arrayBuffer(),
        true,
      );
      toast('Uploaded ' + f.name);
      file.value = '';
      loadBuilds(deviceId);
    } catch (error) {
      fail(error);
    }
  };
  return h(
    'div',
    { class: 'card' },
    h('h2', {}, 'Builds'),
    h('div', { class: 'inline mb-16' }, file, h('button', { onclick: upload }, 'Upload')),
    h('div', { id: 'builds', class: 'stack' }, h('div', { class: 'sub' }, 'Loading…')),
  );
}

async function loadBuilds(deviceId) {
  const box = document.getElementById('builds');
  if (!box) return;
  try {
    const { builds: list } = await api('GET', '/api/builds');
    if (!list.length)
      return box.replaceChildren(
        h(
          'div',
          { class: 'sub' },
          'Upload an .ipk to install it on a TV. The safety net runs it as a trial build.',
        ),
      );
    box.replaceChildren(
      ...list.map((b) =>
        h(
          'div',
          { class: 'inline' },
          h(
            'div',
            {},
            h('div', {}, b.name),
            h(
              'div',
              { class: 'sub' },
              (b.size / 1048576).toFixed(1) + ' MB · ' + b.sha256.slice(0, 12),
            ),
          ),
          deviceId &&
            h(
              'button',
              {
                class: 'primary',
                onclick: () =>
                  command(deviceId, { name: 'install', path: b.path, sha256: b.sha256 }),
              },
              'Install',
            ),
          h(
            'button',
            {
              class: 'danger',
              onclick: async () => {
                try {
                  await api('DELETE', '/api/builds/' + encodeURIComponent(b.name));
                  loadBuilds(deviceId);
                } catch (error) {
                  fail(error);
                }
              },
            },
            'Delete',
          ),
        ),
      ),
    );
  } catch (error) {
    fail(error);
  }
}

// ---- one TV -----------------------------------------------------------------------------------

const DESTRUCTIVE = {
  stock: [
    'Give Home back to LG?',
    'Splendid stops taking over Home and the TV stays in safe mode until you resume.',
  ],
  rollback: [
    'Roll back?',
    'The last-known-good build replaces the installed one and the launcher restarts.',
  ],
  install: [
    'Install this build?',
    'It runs as a trial build: if it crashes, the safety net rolls back on its own.',
  ],
  'set-preferences': ['Replace the preferences?', 'The launcher restarts with these preferences.'],
  reboot: ['Reboot the TV?', 'The TV restarts now.'],
};

async function command(id, cmd, quiet) {
  const confirmText = DESTRUCTIVE[cmd.name];
  if (confirmText && !(await ask(...confirmText))) return null;
  try {
    const reply = await api('POST', `/api/devices/${encodeURIComponent(id)}/command`, {
      command: cmd,
      confirm: !!confirmText,
    });
    if (!quiet) toast('Done');
    return reply.result;
  } catch (error) {
    fail(error);
    return null;
  }
}

async function showDevice(id) {
  const d = await api('GET', '/api/devices/' + encodeURIComponent(id));
  const known = state.devices.get(id) || {};
  const list = await api('GET', '/api/devices');
  const meta = list.devices.find((x) => x.id === id) || {};
  state.devices.set(id, Object.assign(known, d, { id, name: meta.name }));
  state.shown = id;
  const k = (key, label) =>
    h(
      'button',
      { onclick: () => command(id, { name: 'key', key }, true), 'aria-label': label || key },
      label || key,
    );
  const prefs = h('textarea', {
    spellcheck: 'false',
    'aria-label': 'Preferences JSON',
    placeholder: "Load the TV's preferences.json",
  });
  const launch = h('input', { placeholder: 'com.webos.app.browser', 'aria-label': 'App id' });
  const shot = h('div', { id: 'shot' });
  mount(
    h('a', { class: 'back', href: '#/' }, '‹ All TVs'),
    h(
      'section',
      { class: 'enter' },
      h('h1', { class: 'title' }, h('span', { class: 'dot', id: 'dot' }), meta.name || id),
      h('p', { class: 'lead', id: 'subtitle' }),
      deviceTabs(id),
      h(
        'div',
        { class: 'cols', id: 'tab-control' },
        h(
          'div',
          { class: 'stack' },
          h(
            'div',
            { class: 'card' },
            h('h2', {}, 'Health'),
            h('div', { id: 'stats', class: 'stats mt-0' }),
            chartBox(),
            h('dl', { class: 'rows mt-18', id: 'telemetry' }),
          ),
          h(
            'div',
            { class: 'card' },
            h('h2', {}, 'Logs'),
            h('div', { class: 'tabs', id: 'sources' }),
            h('pre', { class: 'log', id: 'log', tabindex: '0' }),
            h(
              'div',
              { class: 'actions mt-12' },
              h('button', { id: 'follow', onclick: () => toggleFollow(id) }, 'Follow'),
              h('button', { onclick: () => loadLog(id, state.source) }, 'Reload'),
            ),
          ),
          h(
            'div',
            { class: 'card' },
            h('h2', {}, 'Screen'),
            h(
              'div',
              { class: 'actions mb-12' },
              h(
                'button',
                {
                  onclick: async () => {
                    const result = await command(id, { name: 'screenshot' }, true);
                    if (result && result.png)
                      shot.replaceChildren(
                        h('img', {
                          class: 'shot',
                          alt: 'TV screen',
                          src: 'data:image/png;base64,' + result.png,
                        }),
                      );
                  },
                },
                'Capture',
              ),
            ),
            shot,
          ),
        ),
        h(
          'div',
          { class: 'stack' },
          h(
            'div',
            { class: 'card' },
            h('h2', {}, 'Safety net'),
            h('dl', { class: 'rows', id: 'status' }),
            h(
              'div',
              { class: 'actions mt-18' },
              h('button', { onclick: () => command(id, { name: 'restart' }) }, 'Restart launcher'),
              h('button', { onclick: () => command(id, { name: 'lg-home' }) }, 'LG Home now'),
              h('button', { onclick: () => command(id, { name: 'resume' }) }, 'Resume Splendid'),
              h(
                'button',
                { class: 'danger', onclick: () => command(id, { name: 'rollback' }) },
                'Roll back',
              ),
              h(
                'button',
                { class: 'danger', onclick: () => command(id, { name: 'stock' }) },
                'Back to LG',
              ),
              h(
                'button',
                { class: 'danger', onclick: () => command(id, { name: 'reboot' }) },
                'Reboot',
              ),
            ),
          ),
          h(
            'div',
            { class: 'card' },
            h('h2', {}, 'Remote'),
            h(
              'div',
              { class: 'pad' },
              h('span'),
              k('up', '▲'),
              h('span'),
              k('left', '◀'),
              k('ok', 'OK'),
              k('right', '▶'),
              k('back', '↩'),
              k('down', '▼'),
              k('home', '⌂'),
            ),
            h(
              'div',
              { class: 'keys' },
              k('settings', 'Settings'),
              k('play', 'Play'),
              k('pause', 'Pause'),
              k('stop', 'Stop'),
              k('rewind', 'Rewind'),
              k('fast-forward', 'Forward'),
              k('volume-down', 'Vol −'),
              k('volume-up', 'Vol +'),
              k('mute', 'Mute'),
            ),
            h(
              'form',
              {
                class: 'inline mt-16',
                onsubmit: (e) => {
                  e.preventDefault();
                  command(id, { name: 'launch', app_id: launch.value.trim() });
                },
              },
              h('div', {}, h('label', {}, 'Open an app'), launch),
              h('button', { type: 'submit' }, 'Open'),
            ),
          ),
          h(
            'div',
            { class: 'card' },
            h('h2', {}, 'Preferences'),
            prefs,
            h(
              'div',
              { class: 'actions mt-12' },
              h(
                'button',
                {
                  onclick: async () => {
                    const result = await command(id, { name: 'get-preferences' }, true);
                    if (result) prefs.value = JSON.stringify(result.preferences ?? result, null, 2);
                  },
                },
                'Load',
              ),
              h(
                'button',
                {
                  onclick: () => {
                    let value;
                    try {
                      value = JSON.parse(prefs.value);
                    } catch {
                      return toast('That is not valid JSON', true);
                    }
                    if (!value || typeof value !== 'object' || Array.isArray(value))
                      return toast('Preferences must be a JSON object', true);
                    command(id, { name: 'set-preferences', preferences: value });
                  },
                },
                'Save and restart',
              ),
            ),
          ),
          builds(id),
          h(
            'div',
            { class: 'card' },
            h('h2', {}, 'This TV'),
            h(
              'p',
              { class: 'lead' },
              'Removing it from this server stops its token at once and disconnects it.',
            ),
            h(
              'div',
              { class: 'actions mt-12' },
              h('button', { class: 'danger', onclick: () => removeDevice(id) }, 'Remove TV'),
            ),
          ),
        ),
      ),
      h('div', { id: 'tab-metrics', hidden: true }),
      h('div', { id: 'tab-settings', hidden: true }),
    ),
  );
  renderSources(id);
  refresh(id, 'all');
  if (state.devices.get(id).online) loadLog(id, state.source);
  loadBuilds(id);
}

async function removeDevice(id) {
  const name = (state.devices.get(id) || {}).name || id;
  const sure = await ask(
    `Remove ${name}?`,
    'Its token stops working at once and it disconnects. To also clear its settings on the TV, ' +
      'run "splendidctl remote off" there; until then it keeps trying to reconnect and is refused.',
  );
  if (!sure) return;
  try {
    await api('DELETE', '/api/devices/' + encodeURIComponent(id));
  } catch (error) {
    return fail(error);
  }
  state.devices.delete(id);
  toast('Removed ' + name);
  location.hash = '#/';
}

function chartBox() {
  return h(
    'div',
    {},
    h('div', { id: 'chart' }),
    h(
      'div',
      { class: 'legend' },
      h('span', {}, h('i', { class: 'cpu' }), 'CPU'),
      h('span', {}, h('i', { class: 'mem' }), 'Memory'),
      h('span', {}, h('i', { class: 'temp' }), 'Temperature'),
    ),
  );
}

function renderChart(history) {
  const box = document.getElementById('chart');
  if (!box) return;
  const w = 600,
    hgt = 150;
  const chart = svg('svg', {
    class: 'chart',
    viewBox: `0 0 ${w} ${hgt}`,
    preserveAspectRatio: 'none',
    role: 'img',
    'aria-label': 'CPU, memory and temperature over the last hour',
  });
  for (const y of [0.25, 0.5, 0.75])
    chart.append(
      svg('line', { x1: 0, x2: w, y1: hgt * y, y2: hgt * y, stroke: 'rgba(255,255,255,0.06)' }),
    );
  const points = (history || []).slice(-720);
  const line = (key, color, max) => {
    const pts = points.map((p, i) => [i, p[key]]).filter(([, v]) => v !== null && v !== undefined);
    if (pts.length < 2) return;
    const step = w / Math.max(1, points.length - 1);
    const d = pts
      .map(
        ([i, v]) =>
          `${(i * step).toFixed(1)},${(hgt - 4 - (Math.min(v, max) / max) * (hgt - 8)).toFixed(1)}`,
      )
      .join(' ');
    chart.append(
      svg('polyline', {
        points: d,
        fill: 'none',
        stroke: color,
        'stroke-width': 2,
        'vector-effect': 'non-scaling-stroke',
        'stroke-linejoin': 'round',
      }),
    );
  };
  line('mem', '#a978ff', 100);
  line('temp', '#f5b04a', 100);
  line('cpu', '#7fcdeb', 100);
  box.replaceChildren(chart);
}

function rows(target, entries) {
  const el = document.getElementById(target);
  if (!el) return;
  el.replaceChildren(
    ...entries.flatMap(([k, v]) => [
      h('dt', {}, k),
      h('dd', {}, v === null || v === undefined || v === '' ? '–' : v),
    ]),
  );
}

function refresh(id, type) {
  if (!location.hash.startsWith('#/tv/')) {
    if (type !== 'log') renderDeviceCards();
    return;
  }
  if (shownDevice()?.id !== id) return;
  settingsRefresh(id, type);
  metricsRefresh(id, type);
  const d = state.devices.get(id) || {};
  if (type === 'log') return renderLog(id);
  const dot = document.getElementById('dot');
  if (dot) dot.className = 'dot' + (d.online ? ' on' : '');
  const sub = document.getElementById('subtitle');
  if (sub) {
    const hello = d.hello || {};
    sub.textContent = [
      hello.model,
      hello.webos && 'webOS ' + hello.webos,
      hello.appVersion && 'Splendid ' + hello.appVersion,
      d.online ? 'connected' : 'last seen ' + ago(d.lastSeen),
    ]
      .filter(Boolean)
      .join(' · ');
  }
  const t = d.telemetry || {};
  const stats = document.getElementById('stats');
  if (stats) {
    stats.replaceChildren(
      h('div', { class: 'stat' }, h('b', {}, pct(t.cpuPercent)), h('span', {}, 'CPU')),
      h('div', { class: 'stat' }, h('b', {}, pct(memPct(t))), h('span', {}, 'Memory')),
      h('div', { class: 'stat' }, h('b', {}, deg(t.temperatureC)), h('span', {}, 'SoC')),
    );
  }
  renderChart(d.history);
  rows('telemetry', [
    ['Panel', hours(t.panelHours)],
    ['Uptime', uptime(t.uptimeS)],
    ['Load', t.load1 === null || t.load1 === undefined ? null : t.load1.toFixed(2)],
    ['Cores', t.coresOnline],
    [
      'Memory',
      t.memTotalMb ? `${t.memTotalMb - (t.memAvailableMb || 0)} of ${t.memTotalMb} MB` : null,
    ],
    ['Swap', t.swapUsedMb === null || t.swapUsedMb === undefined ? null : t.swapUsedMb + ' MB'],
    [
      'Storage wear',
      t.emmcWearPercent === null || t.emmcWearPercent === undefined
        ? null
        : 'up to ' + t.emmcWearPercent + '%',
    ],
    [
      'Network',
      t.netRxKbps === null || t.netRxKbps === undefined
        ? null
        : `↓ ${Math.round(t.netRxKbps)} · ↑ ${Math.round(t.netTxKbps || 0)} kbit/s`,
    ],
  ]);
  const s = d.status || {};
  const [home, tone] = homeState(d.status);
  rows('status', [
    ['Home', h('span', { class: 'pill ' + tone }, home)],
    ['Installed', s.installed],
    ['Last known good', s.lastKnownGood],
    ['Bad builds', Array.isArray(s.badVersions) ? s.badVersions.join(', ') : ''],
    ['Boot attempts', s.bootAttempts],
    ['Trips', s.trips],
    ['Supervisor', s.supervisor ? 'running' : 'stopped'],
    ['Boot hook', s.hook ? 'installed' : 'missing'],
  ]);
}

function renderSources(id) {
  const tabs = document.getElementById('sources');
  if (!tabs) return;
  tabs.replaceChildren(
    ...SOURCES.map((source) =>
      h(
        'button',
        {
          'aria-pressed': String(source === state.source),
          onclick: () => {
            stopFollow(id);
            state.source = source;
            renderSources(id);
            loadLog(id, source);
          },
        },
        source,
      ),
    ),
  );
}

async function loadLog(id, source) {
  const result = await command(id, { name: 'logs', source, lines: 400 }, true);
  if (result && Array.isArray(result.lines)) state.logs.set(id + ':' + source, result.lines);
  renderLog(id);
}

function renderLog(id) {
  const pre = document.getElementById('log');
  if (!pre) return;
  const stick = pre.scrollTop + pre.clientHeight >= pre.scrollHeight - 24;
  pre.textContent = (state.logs.get(id + ':' + state.source) || []).join('\n') || 'No lines yet.';
  if (stick) pre.scrollTop = pre.scrollHeight;
}

async function toggleFollow(id) {
  const on = state.follow !== id + ':' + state.source;
  if (!on) return stopFollow(id);
  const result = await command(id, { name: 'follow', source: state.source, on: true }, true);
  if (result === null) return;
  state.follow = id + ':' + state.source;
  document.getElementById('follow').textContent = 'Stop following';
}

function stopFollow(id) {
  if (!state.follow) return;
  const [, source] = state.follow.split(':');
  state.follow = null;
  command(id, { name: 'follow', source, on: false }, true);
  const button = document.getElementById('follow');
  if (button) button.textContent = 'Follow';
}

// ---- dialogs ----------------------------------------------------------------------------------

function openDialog(content) {
  const dialog = document.getElementById('dialog');
  dialog.replaceChildren(content);
  if (!dialog.open) dialog.showModal();
}
function closeDialog() {
  document.getElementById('dialog').close();
}
function ask(title, text) {
  return new Promise((resolve) => {
    const dialog = document.getElementById('dialog');
    const done = (value) => {
      dialog.onclose = null;
      closeDialog();
      resolve(value);
    };
    const yes = h('button', { class: 'primary', onclick: () => done(true) }, 'Continue');
    openDialog(
      h(
        'div',
        {},
        h('h3', {}, title),
        h('p', {}, text),
        h('div', { class: 'actions' }, yes, h('button', { onclick: () => done(false) }, 'Cancel')),
      ),
    );
    dialog.onclose = () => resolve(false);
    yes.focus();
  });
}

window.addEventListener('hashchange', () => {
  if (state.follow) stopFollow(state.follow.split(':')[0]);
  route();
});
// Over plain HTTP from another machine the admin token crosses the network readable by anyone who
// can watch it, and the admin token can install builds that run as root on every paired TV.
function plainHttpWarning() {
  const loopback = /^(localhost|127(\.\d{1,3}){3}|\[::1\])$/;
  if (location.protocol !== 'http:' || loopback.test(location.hostname)) return;
  const note = h(
    'p',
    { class: 'unencrypted', role: 'note' },
    h('strong', {}, 'Not encrypted. '),
    'This page uses plain HTTP, so anyone who can watch your network can read the admin token, ' +
      'and the admin token can install builds that run as root on every paired TV. ' +
      'Put the server behind an HTTPS reverse proxy and open it at its https:// address.',
  );
  document.querySelector('header.bar').after(note);
}

window.addEventListener('DOMContentLoaded', () => {
  plainHttpWarning();
  route();
});
