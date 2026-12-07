// Splendid server page: the Metrics tab. Live numbers come from the TV's 5 s telemetry (the event
// stream, and the server's history for the charts); the rest from the `metrics` command, asked
// every 10 s while the tab is open, and recorded watch time from `watch-time`.
// Uses app.js's helpers (h, svg, api, toast, fail, command, openDialog, state).
'use strict';

const METRIC_VIEWS = [
  ['overview', 'Overview'],
  ['performance', 'Performance'],
  ['storage', 'Storage'],
  ['hdmi', 'HDMI'],
  ['watch', 'Watch time'],
  ['system', 'System info'],
];
const RANGES = [
  ['five', '5 min', 300],
  ['hour', '1 hour', 3600],
  ['day', '24 hours', 86400],
];
const COLORS = {
  cpu: '#7fcdeb',
  user: '#7fcdeb',
  sys: '#a978ff',
  io: '#f2677f',
  mem: '#a978ff',
  cache: '#5ccb79',
  temp: '#f5b04a',
  mhz: '#3fd3ff',
  rx: '#5ccb79',
  tx: '#3fd3ff',
};
const POLL_MS = 10000;
const WATCH_MS = 60000;

const metricsState = {
  view: 'overview',
  range: 'hour',
  watchDays: 7,
  /** Device id → the last `metrics` result. */
  byDevice: new Map(),
  /** Device id → { result, at }. */
  watch: new Map(),
  /** Device id → when the day history was last fetched. */
  dayAt: new Map(),
  timer: null,
  loading: false,
  error: null,
  showSerial: false,
};

function metricsSupported(id) {
  const d = state.devices.get(id) || {};
  return !!(d.hello && Array.isArray(d.hello.commands) && d.hello.commands.includes('metrics'));
}

// ---- formatting -------------------------------------------------------------------------------

const known = (v) => v !== null && v !== undefined && v !== '';
const round = (v, digits = 0) =>
  known(v) ? Number(v).toLocaleString(undefined, { maximumFractionDigits: digits }) : '–';
function size(mb) {
  if (!known(mb)) return '–';
  if (mb >= 1024) return round(mb / 1024, mb >= 10240 ? 0 : 1) + ' GB';
  return round(mb) + ' MB';
}
function bytes(n) {
  if (!known(n)) return '–';
  return size(n / 1048576);
}
function rate(kbps) {
  if (!known(kbps)) return '–';
  if (kbps >= 1000) return round(kbps / 1000, 1) + ' Mbit/s';
  return round(kbps) + ' kbit/s';
}
function duration(seconds) {
  const s = Math.round(seconds || 0);
  const hr = Math.floor(s / 3600),
    m = Math.floor((s % 3600) / 60);
  if (hr) return `${hr} h ${m} min`;
  if (m) return `${m} min`;
  return `${s} s`;
}
function clock(seconds) {
  if (!known(seconds)) return '–';
  const date = new Date(seconds * 1000);
  const today = new Date().toDateString() === date.toDateString();
  return today
    ? date.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })
    : date.toLocaleString([], {
        weekday: 'short',
        hour: '2-digit',
        minute: '2-digit',
      });
}
/** A TV time in ms since boot as a clock time, by the read's own uptime. */
function bootTime(m, ms) {
  if (!m || !known(ms) || !known(m.uptimeMs) || ms > m.uptimeMs) return null;
  return m.readAt - (m.uptimeMs - ms) / 1000;
}
/** `remoteKey` → `Remote key`. */
function words(text) {
  if (!text) return null;
  const spaced = String(text)
    .replace(/[_-]+/g, ' ')
    .replace(/([a-z0-9])([A-Z])/g, '$1 $2')
    .toLowerCase();
  return spaced.charAt(0).toUpperCase() + spaced.slice(1);
}
const HDR = {
  none: 'SDR',
  sdr: 'SDR',
  hdr10: 'HDR10',
  hdr10plus: 'HDR10+',
  hlg: 'HLG',
  dolby: 'Dolby Vision',
  dolbyvision: 'Dolby Vision',
  dolby_ll: 'Dolby Vision (low latency)',
  technicolor: 'Technicolor',
};
const hdrName = (raw) => (raw ? HDR[String(raw).toLowerCase()] || raw : null);
const CHROMA = { R444: 'RGB', Y444: 'YCbCr 4:4:4', Y422: 'YCbCr 4:2:2', Y420: 'YCbCr 4:2:0' };

// ---- small graphics (SVG attributes: the page's policy allows no inline styles) ----------------

function meter(fraction, tone) {
  const f = Math.max(0, Math.min(1, fraction || 0));
  const el = svg('svg', {
    class: 'meter',
    viewBox: '0 0 100 6',
    preserveAspectRatio: 'none',
    'aria-hidden': 'true',
  });
  el.append(svg('rect', { x: 0, y: 0, width: 100, height: 6, rx: 3, class: 'track' }));
  if (f > 0)
    el.append(
      svg('rect', {
        x: 0,
        y: 0,
        width: Math.max(1.5, f * 100),
        height: 6,
        rx: 3,
        class: 'fill ' + (tone || ''),
      }),
    );
  return el;
}
function tone(fraction, warn, bad) {
  if (!known(fraction)) return '';
  return fraction >= bad ? 'bad' : fraction >= warn ? 'warn' : 'ok';
}
function swatch(color) {
  const el = svg('svg', { class: 'swatch', viewBox: '0 0 10 10', 'aria-hidden': 'true' });
  el.append(svg('circle', { cx: 5, cy: 5, r: 4, fill: color }));
  return el;
}
/** One bar per core; a parked core is an empty outline. */
function coreBars(cores) {
  const n = cores.length;
  const w = 100 / Math.max(1, n);
  const el = svg('svg', {
    class: 'cores',
    viewBox: '0 0 100 40',
    preserveAspectRatio: 'none',
    role: 'img',
    'aria-label': cores
      .map((c, i) => `Core ${i}: ${known(c) ? Math.round(c) + '%' : 'parked'}`)
      .join(', '),
  });
  cores.forEach((c, i) => {
    const x = i * w + w * 0.12;
    const bw = w * 0.76;
    el.append(svg('rect', { x, y: 0, width: bw, height: 40, rx: 1.5, class: 'track' }));
    if (known(c)) {
      const height = Math.max(0.8, (Math.min(100, c) / 100) * 40);
      el.append(svg('rect', { x, y: 40 - height, width: bw, height, rx: 1.5, class: 'fill core' }));
    } else {
      el.append(
        svg('rect', {
          x: x + 0.4,
          y: 0.4,
          width: bw - 0.8,
          height: 39.2,
          rx: 1.5,
          class: 'parked',
          'vector-effect': 'non-scaling-stroke',
        }),
      );
    }
  });
  return el;
}
function sparkline(values, color) {
  const pts = values.map((v, i) => [i, v]).filter(([, v]) => known(v));
  const el = svg('svg', {
    class: 'spark',
    viewBox: '0 0 100 30',
    preserveAspectRatio: 'none',
    'aria-hidden': 'true',
  });
  if (pts.length < 2) return el;
  const lo = Math.min(...pts.map(([, v]) => v));
  const hi = Math.max(...pts.map(([, v]) => v));
  const span = Math.max(1, hi - lo);
  const step = 100 / Math.max(1, values.length - 1);
  el.append(
    svg('polyline', {
      points: pts
        .map(([i, v]) => `${(i * step).toFixed(2)},${(28 - ((v - lo) / span) * 26).toFixed(2)}`)
        .join(' '),
      fill: 'none',
      stroke: color,
      'stroke-width': 2,
      'vector-effect': 'non-scaling-stroke',
      'stroke-linejoin': 'round',
    }),
  );
  return el;
}

/** A line chart of `series` keys over `points` ({t, ...}), from `from` to now. */
function lineChart(points, series, opts) {
  const w = 600,
    hgt = 140;
  const values = points.flatMap((p) => series.map(([key]) => p[key])).filter(known);
  const max = opts.max || Math.max(1, ...values) * 1.1;
  const min = opts.min || 0;
  const el = svg('svg', {
    class: 'chart',
    viewBox: `0 0 ${w} ${hgt}`,
    preserveAspectRatio: 'none',
    role: 'img',
    'aria-label': opts.label,
  });
  for (const y of [0.25, 0.5, 0.75])
    el.append(svg('line', { x1: 0, x2: w, y1: hgt * y, y2: hgt * y, class: 'grid-line' }));
  const span = opts.to - opts.from;
  for (const [key] of series) {
    const pts = points.filter((p) => known(p[key]) && p.t >= opts.from);
    if (pts.length < 2) continue;
    el.append(
      svg('polyline', {
        points: pts
          .map((p) => {
            const x = ((p.t - opts.from) / span) * w;
            const v = Math.min(max, Math.max(min, p[key]));
            const y = hgt - 4 - ((v - min) / (max - min)) * (hgt - 8);
            return `${x.toFixed(1)},${y.toFixed(1)}`;
          })
          .join(' '),
        fill: 'none',
        stroke: COLORS[key],
        'stroke-width': 2,
        'vector-effect': 'non-scaling-stroke',
        'stroke-linejoin': 'round',
      }),
    );
  }
  return el;
}

// ---- the tab ----------------------------------------------------------------------------------

/** Called by settings.js when the Metrics tab is shown. */
// oxlint-disable-next-line no-unused-vars -- called by settings.js
function metricsOpen(id) {
  mountMetrics(id);
  clearInterval(metricsState.timer);
  metricsState.timer = setInterval(() => pollMetrics(id), POLL_MS);
  pollMetrics(id);
}

// oxlint-disable-next-line no-unused-vars -- called by settings.js
function metricsClose() {
  clearInterval(metricsState.timer);
  metricsState.timer = null;
}

/** Called by app.js when the TV's state changes. */
// oxlint-disable-next-line no-unused-vars -- called by app.js
function metricsRefresh(id, type) {
  const shown = shownDevice();
  if (!shown || shown.id !== id || shown.tab !== 'metrics') return;
  if (type === 'online' || type === 'hello') pollMetrics(id);
  else if (type === 'telemetry' || type === 'all') renderMetrics(id);
}

function mountMetrics(id) {
  const panel = document.getElementById('tab-metrics');
  if (!panel) return;
  if (panel.dataset.device !== id) {
    panel.dataset.device = id;
    const key = (name, label) =>
      h('button', { onclick: () => command(id, { name: 'key', key: name }, true) }, label);
    panel.replaceChildren(
      h(
        'div',
        { class: 'metrics-bar' },
        h(
          'nav',
          { class: 'tabs metrics-views', 'aria-label': 'Metrics views' },
          ...METRIC_VIEWS.map(([view, label]) =>
            h(
              'button',
              {
                'data-view': view,
                onclick: () => {
                  metricsState.view = view;
                  renderMetrics(id);
                  if (view === 'watch') loadWatch(id);
                  if (view === 'performance') loadDay(id);
                },
              },
              label,
            ),
          ),
        ),
        h(
          'div',
          { class: 'keys mt-0', role: 'group', 'aria-label': 'Volume and remote' },
          key('volume-down', 'Vol −'),
          key('mute', 'Mute'),
          key('volume-up', 'Vol +'),
          h('button', { onclick: () => remoteDialog(id) }, 'Remote'),
        ),
      ),
      h('div', { id: 'metrics-body' }),
    );
  }
  renderMetrics(id);
}

async function pollMetrics(id) {
  if (document.hidden || metricsState.loading) return;
  const d = state.devices.get(id) || {};
  if (!d.online || !metricsSupported(id)) return renderMetrics(id);
  metricsState.loading = true;
  try {
    const reply = await api('POST', `/api/devices/${encodeURIComponent(id)}/command`, {
      command: { name: 'metrics' },
      confirm: false,
    });
    metricsState.byDevice.set(id, reply.result || {});
    metricsState.error = null;
  } catch (error) {
    metricsState.error = error.message || String(error);
  } finally {
    metricsState.loading = false;
  }
  const watch = metricsState.watch.get(id);
  if (metricsState.view === 'watch' && (!watch || Date.now() - watch.at > WATCH_MS))
    await loadWatch(id, true);
  if (metricsState.view === 'performance') await loadDay(id);
  renderMetrics(id);
}

async function loadWatch(id, quiet) {
  if (!metricsSupported(id) || !(state.devices.get(id) || {}).online) return;
  try {
    const reply = await api('POST', `/api/devices/${encodeURIComponent(id)}/command`, {
      command: { name: 'watch-time' },
      confirm: false,
    });
    metricsState.watch.set(id, { result: reply.result || {}, at: Date.now() });
  } catch (error) {
    if (!quiet) fail(error);
  }
  if (!quiet) renderMetrics(id);
}

/** The server's day of minute points, at most once a minute. */
async function loadDay(id) {
  if (metricsState.range !== 'day') return;
  const at = metricsState.dayAt.get(id) || 0;
  if (Date.now() - at < 60000) return;
  metricsState.dayAt.set(id, Date.now());
  try {
    const fresh = await api('GET', '/api/devices/' + encodeURIComponent(id));
    const device = state.devices.get(id);
    if (device) device.historyDay = fresh.historyDay || [];
    renderMetrics(id);
  } catch {
    // The chart keeps what it had.
  }
}

function remoteDialog(id) {
  const k = (key, label) =>
    h(
      'button',
      { onclick: () => command(id, { name: 'key', key }, true), 'aria-label': key },
      label,
    );
  openDialog(
    h(
      'div',
      {},
      h('h3', {}, 'Remote'),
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
        k('rewind', 'Rewind'),
        k('fast-forward', 'Forward'),
        k('volume-down', 'Vol −'),
        k('volume-up', 'Vol +'),
        k('mute', 'Mute'),
      ),
      h('div', { class: 'actions mt-16' }, h('button', { onclick: () => closeDialog() }, 'Done')),
    ),
  );
}

function renderMetrics(id) {
  const body = document.getElementById('metrics-body');
  if (!body) return;
  for (const button of document.querySelectorAll('.metrics-views button'))
    button.setAttribute('aria-pressed', String(button.dataset.view === metricsState.view));
  const focused = document.activeElement;
  const focusKey = body.contains(focused) ? focused.dataset.key : null;
  const d = state.devices.get(id) || {};
  const m = metricsState.byDevice.get(id);
  const views = {
    overview: overview,
    performance: performance,
    storage: storageView,
    hdmi: hdmiView,
    watch: watchView,
    system: systemView,
  };
  const notes = [];
  if (!d.online) notes.push('The TV is offline. These are the last values it sent.');
  else if (!metricsSupported(id))
    notes.push(
      "This TV's Splendid is older than this server: only the live numbers show. Update it for the rest.",
    );
  else if (metricsState.error && !m) notes.push('The TV could not be read: ' + metricsState.error);
  body.replaceChildren(
    ...notes.map((n) => h('p', { class: 'note' }, n)),
    views[metricsState.view](id, d, m),
  );
  if (focusKey) body.querySelector(`[data-key="${focusKey}"]`)?.focus();
}

function card(title, ...children) {
  return h('div', { class: 'card' }, h('h2', {}, title), ...children);
}
function big(value, label) {
  return h('div', { class: 'big' }, h('b', {}, value), label ? h('span', {}, label) : null);
}
function list(entries) {
  return h(
    'dl',
    { class: 'rows' },
    ...entries
      .filter(([, v]) => v !== undefined)
      .flatMap(([k, v]) => [h('dt', {}, k), h('dd', {}, known(v) ? v : '–')]),
  );
}
function waiting(m) {
  return m ? null : h('p', { class: 'sub' }, 'Reading the TV…');
}

// ---- Overview ---------------------------------------------------------------------------------

function overview(id, d, m) {
  const t = d.telemetry || {};
  const history = d.history || [];
  return h(
    'div',
    { class: 'grid metrics-grid' },
    socCard(t, history, m),
    cpuCard(t),
    memoryCard(t),
    networkCard(t, m),
    storageCard(t, m),
    remoteCard(m),
    screenCard(m),
    powerCard(t, m, d),
  );
}

function socCard(t, history, m) {
  const lo = t.temperatureMinC,
    hi = t.temperatureMaxC,
    now = t.temperatureC;
  const range = h('div', { class: 'spread' });
  if (known(lo) && known(hi) && known(now)) {
    const span = Math.max(1, hi - lo);
    const el = svg('svg', {
      class: 'meter',
      viewBox: '0 0 100 6',
      preserveAspectRatio: 'none',
      'aria-hidden': 'true',
    });
    el.append(svg('rect', { x: 0, y: 0, width: 100, height: 6, rx: 3, class: 'track' }));
    el.append(
      svg('rect', {
        x: Math.max(0, Math.min(97, ((now - lo) / span) * 100 - 1.5)),
        y: 0,
        width: 3,
        height: 6,
        rx: 1.5,
        class: 'fill warn',
      }),
    );
    range.append(el, h('div', { class: 'ends' }, h('span', {}, deg(lo)), h('span', {}, deg(hi))));
  }
  return card(
    'SoC',
    big(deg(now), 'temperature'),
    range,
    h('p', { class: 'sub' }, 'Lowest and highest in the last hour'),
    sparkline(
      history.slice(-180).map((p) => p.temp),
      COLORS.temp,
    ),
    list([
      [
        'CPU clock',
        known(t.cpuMhz)
          ? `${round(t.cpuMhz)} MHz` + (known(t.cpuMaxMhz) ? ` of ${round(t.cpuMaxMhz)}` : '')
          : null,
      ],
      ['GPU clock', m && known(m.gpuMhz) ? `${round(m.gpuMhz)} MHz` : null],
    ]),
  );
}

function cpuCard(t) {
  const cores = Array.isArray(t.corePercent) ? t.corePercent : [];
  const online = t.coresOnline,
    present = t.coresPresent || cores.length;
  return card(
    'CPU',
    big(pct(t.cpuPercent), 'busy'),
    cores.length ? coreBars(cores) : null,
    h(
      'p',
      { class: 'sub' },
      known(online)
        ? `${online} of ${present || online} cores online` +
            (present > online ? ' · LG parks the others when idle' : '')
        : '',
    ),
    list([
      ['User', pct(t.cpuUserPercent)],
      ['System', pct(t.cpuSystemPercent)],
      ['Waiting for storage', pct(t.cpuIowaitPercent)],
      [
        'Load',
        known(t.load1) ? [t.load1, t.load5, t.load15].map((v) => round(v, 2)).join(' · ') : null,
      ],
    ]),
  );
}

function memoryCard(t) {
  const used =
    known(t.memTotalMb) && known(t.memAvailableMb) ? t.memTotalMb - t.memAvailableMb : null;
  const fraction = known(used) ? used / t.memTotalMb : null;
  return card(
    'Memory',
    big(pct(memPct(t)), 'used'),
    meter(fraction, tone(fraction, 0.8, 0.92)),
    list([
      ['Used', known(used) ? `${size(used)} of ${size(t.memTotalMb)}` : null],
      ['Available', size(t.memAvailableMb)],
      ['Cache', known(t.memCacheMb) ? size(t.memCacheMb) : null],
      [
        'Swap',
        t.swapTotalMb
          ? `${size(t.swapUsedMb || 0)} of ${size(t.swapTotalMb)}` +
            (t.swapKind ? ` (${t.swapKind})` : '')
          : known(t.swapTotalMb)
            ? 'None'
            : null,
      ],
    ]),
  );
}

function signalWord(dbm) {
  if (!known(dbm)) return null;
  const word = dbm >= -55 ? 'excellent' : dbm >= -67 ? 'good' : dbm >= -75 ? 'fair' : 'weak';
  return `${dbm} dBm · ${word}`;
}

function networkCard(t, m) {
  const n = (m && m.network) || {};
  const wifi = t.netInterface ? t.netInterface.startsWith('wl') : !!n.ssid;
  return card(
    'Network',
    big(rate(t.netRxKbps), 'down'),
    list([
      ['Up', rate(t.netTxKbps)],
      ['Connection', t.netInterface ? `${wifi ? 'Wi-Fi' : 'Wired'} (${t.netInterface})` : null],
      ['Wi-Fi network', wifi ? n.ssid : undefined],
      ['Signal', wifi ? signalWord(t.wifiDbm) : undefined],
      ['Link quality', wifi && known(t.wifiQuality) ? t.wifiQuality + '/70' : undefined],
      [
        'Since start',
        known(t.netRxBytes) ? `↓ ${bytes(t.netRxBytes)} · ↑ ${bytes(t.netTxBytes)}` : null,
      ],
      ['IPv4', n.ipv4],
    ]),
  );
}

/** Flash health from the eMMC wear bands: 100 − the worst band × 10. */
function flashHealth(s) {
  const worst = Math.max(s.lifeA || 0, s.lifeB || 0);
  if (!worst) return null;
  if (worst >= 11) return ['Worn out (past its rated life)', 'bad'];
  const health = 100 - worst * 10;
  return [
    health >= 90 ? 'Over 90% · healthy' : `About ${health}% left`,
    tone(1 - health / 100, 0.5, 0.8),
  ];
}
const PRE_EOL = {
  1: ['Normal', 'ok'],
  2: ['Warning: 80% of spare blocks used', 'warn'],
  3: ['Urgent', 'bad'],
};

function storageCard(t, m) {
  const s = (m && m.storage) || {};
  const used = known(t.storageTotalMb) ? t.storageTotalMb - t.storageFreeMb : null;
  const fraction = known(used) ? used / t.storageTotalMb : null;
  const health = flashHealth(s);
  const eol = PRE_EOL[s.preEol];
  return card(
    'App storage',
    big(known(t.storageFreeMb) ? size(t.storageFreeMb) : '–', 'free'),
    meter(fraction, tone(fraction, 0.85, 0.95)),
    list([
      ['Used', known(used) ? `${size(used)} of ${size(t.storageTotalMb)}` : null],
      ['Flash health', health ? h('span', { class: 'pill ' + health[1] }, health[0]) : null],
      ['Reserve', eol ? h('span', { class: 'pill ' + eol[1] }, eol[0]) : undefined],
    ]),
  );
}

function remoteCard(m) {
  const r = m && m.remote;
  if (!r) return card('Magic Remote', waiting(m) || h('p', { class: 'sub' }, 'No remote paired.'));
  const step = { high: 'Full', mid: 'About half', low: 'Low' }[r.batteryStep];
  const level = r.batteryPercent;
  return card(
    'Magic Remote',
    big(step || (known(level) ? level + '%' : '–'), 'battery'),
    known(level) ? meter(level / 100, level <= 20 ? 'bad' : level <= 40 ? 'warn' : 'ok') : null,
    list([
      ['Model', r.model],
      ['Signal', known(r.weakSignal) ? (r.weakSignal ? 'Weak' : 'Good') : null],
      ['Firmware', r.firmware],
    ]),
  );
}

function screenCard(m) {
  if (!m) return card('On screen', waiting(m));
  const s = m.screen || {};
  const port = (m.hdmi || []).find((p) => p.input === s.hdmi);
  const name = s.hdmi
    ? `HDMI ${s.hdmi}` + (s.inputLabel ? ` · ${s.inputLabel}` : '')
    : s.appId === 'uk.scoty.splendid'
      ? 'Splendid (Home)'
      : s.appId;
  return card(
    'On screen',
    h('p', { class: 'lead-line' }, name || '–'),
    list([
      [
        'Picture',
        port && port.width
          ? `${port.width}×${port.height} @ ${port.hz} Hz`
          : s.hdmi
            ? 'No signal'
            : undefined,
      ],
      ['HDR', hdrName(s.hdr)],
      ['Game mode', known(s.gameMode) ? (s.gameMode ? 'On' : 'Off') : null],
      ['VRR', port ? port.vrr || 'Off' : undefined],
      ['ALLM', port ? (port.allm ? 'Requested' : 'Off') : undefined],
      ['Mastering peak', known(s.maxLuminance) ? round(s.maxLuminance) + ' cd/m²' : undefined],
      [
        'MaxCLL / MaxFALL',
        known(s.maxCll) ? `${round(s.maxCll)} / ${round(s.maxFall)} cd/m²` : undefined,
      ],
    ]),
  );
}

function powerCard(t, m, d) {
  const started = m && known(m.uptimeMs) ? m.readAt - m.uptimeMs / 1000 : null;
  return card(
    'Power',
    big(hours(t.panelHours), 'panel'),
    list([
      ['Up for', uptime(t.uptimeS)],
      ['Started', started ? clock(started) : null],
      ['Switched on by', m ? words(m.system && m.system.powerOnReason) : null],
      ['Last seen', d.online ? 'now' : ago(d.lastSeen)],
    ]),
  );
}

// ---- Performance ------------------------------------------------------------------------------

function performance(id, d) {
  const [, , seconds] = RANGES.find(([key]) => key === metricsState.range);
  const points = metricsState.range === 'day' ? d.historyDay || [] : d.history || [];
  const to = Date.now() / 1000;
  const from = to - seconds;
  const chart = (title, series, opts) => {
    const last = [...points].reverse().find((p) => series.some(([key]) => known(p[key]))) || {};
    return card(
      title,
      lineChart(points, series, { ...opts, from, to, label: title }),
      h(
        'div',
        { class: 'legend' },
        ...series.map(([key, label, format]) =>
          h(
            'span',
            {},
            swatch(COLORS[key]),
            `${label} ${known(last[key]) ? format(last[key]) : '–'}`,
          ),
        ),
      ),
    );
  };
  return h(
    'div',
    {},
    h(
      'div',
      { class: 'seg', role: 'radiogroup', 'aria-label': 'Time range' },
      ...RANGES.map(([key, label]) =>
        h(
          'button',
          {
            role: 'radio',
            'data-key': 'range-' + key,
            'aria-checked': String(metricsState.range === key),
            onclick: () => {
              metricsState.range = key;
              renderMetrics(id);
              loadDay(id);
            },
          },
          label,
        ),
      ),
    ),
    points.length < 2
      ? h('p', { class: 'note' }, 'The charts fill in while the TV is connected.')
      : null,
    h(
      'div',
      { class: 'grid charts' },
      chart(
        'CPU',
        [
          ['cpu', 'Busy', pct],
          ['user', 'User', pct],
          ['sys', 'System', pct],
          ['io', 'Waiting', pct],
        ],
        { max: 100 },
      ),
      chart(
        'Memory',
        [
          ['mem', 'Used', pct],
          ['cache', 'Cache', pct],
        ],
        { max: 100 },
      ),
      chart('Temperature', [['temp', 'SoC', deg]], { min: 20, max: 100 }),
      chart('CPU clock', [['mhz', 'Clock', (v) => round(v) + ' MHz']], {}),
      chart(
        'Network',
        [
          ['rx', 'Down', rate],
          ['tx', 'Up', rate],
        ],
        {},
      ),
    ),
  );
}

// ---- Storage ----------------------------------------------------------------------------------

const BAND = (n) =>
  n >= 11 ? 'past its rated life' : `${(n - 1) * 10}–${n * 10}% of its life used`;

function storageView(id, d, m) {
  if (!m) return waiting(m) || h('div');
  const s = m.storage || {};
  const health = flashHealth(s);
  const eol = PRE_EOL[s.preEol];
  return h(
    'div',
    { class: 'grid metrics-grid wide' },
    card(
      'Partitions',
      ...(s.partitions || []).map((p) => {
        const used = p.totalMb - p.freeMb;
        const fraction = used / Math.max(1, p.totalMb);
        return h(
          'div',
          { class: 'part' },
          h(
            'div',
            { class: 'part-head' },
            h('b', {}, p.mount),
            h('span', { class: 'sub' }, `${size(p.freeMb)} free of ${size(p.totalMb)}`),
          ),
          meter(fraction, tone(fraction, 0.85, 0.95)),
          h('span', { class: 'sub' }, p.device),
        );
      }),
      (s.partitions || []).length ? null : h('p', { class: 'sub' }, 'None reported.'),
    ),
    card(
      'Flash memory (eMMC)',
      list([
        ['Health', health ? h('span', { class: 'pill ' + health[1] }, health[0]) : null],
        ['System blocks (A)', known(s.lifeA) ? BAND(s.lifeA) : null],
        ['Data blocks (B)', known(s.lifeB) ? BAND(s.lifeB) : null],
        ['Spare blocks', eol ? h('span', { class: 'pill ' + eol[1] }, eol[0]) : null],
        ['Size', m.system && m.system.storageSize],
      ]),
      h(
        'p',
        { class: 'sub' },
        "From the chip's own wear estimate, in steps of 10%. Watch time and logs are the only things Splendid writes often, and both are small.",
      ),
    ),
    card(
      'Memory by process',
      h(
        'table',
        { class: 'table' },
        h('thead', {}, h('tr', {}, h('th', {}, 'Process'), h('th', {}, 'Memory'))),
        h(
          'tbody',
          {},
          ...(m.processes || []).map((p) =>
            h(
              'tr',
              {},
              h('td', {}, p.name, h('span', { class: 'sub' }, ' ' + p.pid)),
              h('td', {}, size(p.memoryMb)),
            ),
          ),
        ),
      ),
    ),
  );
}

// ---- HDMI -------------------------------------------------------------------------------------

function hdmiView(id, d, m) {
  if (!m) return waiting(m) || h('div');
  const ports = m.hdmi || [];
  if (!ports.length)
    return h(
      'div',
      { class: 'card empty-card' },
      'Nothing is plugged in, or this TV does not report its HDMI inputs.',
    );
  return h(
    'div',
    { class: 'grid metrics-grid wide' },
    ...ports.map((p) => {
      const status =
        p.locked && p.width
          ? ['Signal', 'ok']
          : p.locked
            ? ['Locked, no picture', 'warn']
            : ['Source asleep', 'warn'];
      const fraction = known(p.neededGbps) && p.linkGbps ? p.neededGbps / p.linkGbps : null;
      const since = bootTime(m, p.connectedMs);
      const steady = bootTime(m, p.stableMs);
      return h(
        'div',
        { class: 'card' },
        h('h2', {}, `HDMI ${p.input}` + (p.label ? ` · ${p.label}` : '')),
        h('span', { class: 'pill ' + status[1] }, status[0]),
        p.width ? h('p', { class: 'lead-line' }, `${p.width}×${p.height} @ ${p.hz} Hz`) : null,
        known(fraction)
          ? h(
              'div',
              { class: 'spread' },
              meter(fraction, tone(fraction, 0.9, 1.001)),
              h(
                'div',
                { class: 'ends' },
                h('span', {}, `${round(p.neededGbps, 1)} Gbps used`),
                h('span', {}, `of ${round(p.linkGbps, 1)} Gbps`),
              ),
            )
          : null,
        list([
          [
            'Colour',
            p.width && p.chroma
              ? `${CHROMA[p.chroma] || p.chroma}` + (p.bits ? ` · ${p.bits}-bit` : '')
              : undefined,
          ],
          ['Deepest colour that fits', p.maxBits ? `${p.maxBits}-bit` : undefined],
          ['Pixel clock', known(p.pixelMhz) ? round(p.pixelMhz, 2) + ' MHz' : undefined],
          ['Link', p.link],
          ['HDCP', p.hdcp],
          [
            'VRR',
            p.vrr ? p.vrr + (p.vrrMin && p.vrrMax ? ` · ${p.vrrMin}–${p.vrrMax} Hz` : '') : 'Off',
          ],
          ['ALLM', p.allm ? 'Requested' : 'Off'],
          ['QMS', p.qms ? 'On' : undefined],
          ['DSC', p.dsc ? 'On' : undefined],
          ['Dolby Vision', p.dolbyVision ? 'Yes' : undefined],
          [
            'Link errors',
            known(p.errors) ? (p.errors ? round(p.errors) + ' just now' : 'None just now') : null,
          ],
          ['Corrected', known(p.corrected) ? round(p.corrected) : undefined],
          ['Mode changes', p.modeChanges],
          ['Connected', since ? clock(since) : undefined],
          ['Mode since', steady ? clock(steady) : undefined],
        ]),
      );
    }),
  );
}

// ---- Watch time -------------------------------------------------------------------------------

function watchName(key, w, m) {
  if (key === 'screen-off') return 'Screen off';
  if (key === 'screen-saver') return 'Screen saver';
  if (key === 'other') return 'Other';
  if (key === 'uk.scoty.splendid') return 'Splendid (Home)';
  if (key === 'com.webos.app.livetv') return 'Live TV';
  const hdmi = key.match(/^com\.webos\.app\.hdmi([1-4])$/);
  if (hdmi) {
    const port = ((m && m.hdmi) || []).find((p) => p.input === Number(hdmi[1]));
    return `HDMI ${hdmi[1]}` + (port && port.label ? ` · ${port.label}` : '');
  }
  return (w.titles && w.titles[key]) || key;
}

function dayKey(date) {
  return `${date.getFullYear()}-${date.getMonth()}-${date.getDate()}`;
}

function watchView(id, d, m) {
  const entry = metricsState.watch.get(id);
  if (!metricsSupported(id)) return h('div');
  if (!entry) return h('p', { class: 'sub' }, 'Reading the TV…');
  const w = entry.result;
  if (!w.on)
    return h(
      'div',
      { class: 'card narrow' },
      h('h2', {}, 'Watch time is off'),
      h(
        'p',
        {},
        'When it is on, the TV notes how long each app and input is on screen, keeps it 35 days, and shows it here. Turning it off deletes it.',
      ),
      h(
        'div',
        { class: 'actions mt-12' },
        h(
          'button',
          {
            class: 'primary',
            onclick: async () => {
              const result = await command(
                id,
                { name: 'set-settings', changes: { 'home.watch_time': true } },
                true,
              );
              if (result) {
                toast('Watch time is on');
                loadWatch(id);
              }
            },
          },
          'Turn on',
        ),
      ),
    );
  const now = new Date();
  const start = new Date(
    now.getFullYear(),
    now.getMonth(),
    now.getDate() - (metricsState.watchDays - 1),
  );
  const totals = new Map();
  const days = new Map();
  for (const [hour, apps] of Object.entries(w.hours || {})) {
    const date = new Date(Number(hour) * 3600 * 1000);
    for (const [key, seconds] of Object.entries(apps)) {
      if (key !== 'screen-off' && key !== 'screen-saver') {
        const day = dayKey(date);
        days.set(day, (days.get(day) || 0) + seconds);
      }
      if (date >= start) totals.set(key, (totals.get(key) || 0) + seconds);
    }
  }
  // Screen off and the screen saver get their own rows, outside the total.
  const idle = (key) => key === 'screen-off' || key === 'screen-saver';
  const sorted = [...totals.entries()].filter(([key]) => !idle(key)).sort((a, b) => b[1] - a[1]);
  const top = sorted.slice(0, 10);
  const rest = sorted.slice(10).reduce((sum, [, s]) => sum + s, 0);
  if (rest) top.push(['other', rest]);
  const most = Math.max(1, ...top.map(([, s]) => s));
  const watched = sorted.reduce((sum, [, s]) => sum + s, 0);

  // The last 14 days, a bar each.
  const fortnight = [];
  for (let i = 13; i >= 0; i--) {
    const date = new Date(now.getFullYear(), now.getMonth(), now.getDate() - i);
    fortnight.push([date, days.get(dayKey(date)) || 0]);
  }
  const tallest = Math.max(3600, ...fortnight.map(([, s]) => s));
  const bars = svg('svg', {
    class: 'days',
    viewBox: '0 0 140 50',
    preserveAspectRatio: 'none',
    role: 'img',
    'aria-label': 'Watch time on each of the last 14 days',
  });
  fortnight.forEach(([date, seconds], i) => {
    const height = Math.max(seconds ? 0.8 : 0, (seconds / tallest) * 48);
    const bar = svg('rect', {
      x: i * 10 + 1.5,
      y: 50 - height,
      width: 7,
      height,
      rx: 1,
      class: 'fill core',
    });
    const tip = svg('title', {});
    tip.textContent = `${date.toLocaleDateString([], { weekday: 'short', day: 'numeric', month: 'short' })}: ${duration(seconds)}`;
    bar.append(tip);
    bars.append(bar);
  });

  return h(
    'div',
    {},
    h(
      'div',
      { class: 'seg spaced', role: 'radiogroup', 'aria-label': 'Days' },
      ...[
        [1, 'Today'],
        [7, '7 days'],
        [30, '30 days'],
      ].map(([n, label]) =>
        h(
          'button',
          {
            role: 'radio',
            'data-key': 'days-' + n,
            'aria-checked': String(metricsState.watchDays === n),
            onclick: () => {
              metricsState.watchDays = n;
              renderMetrics(id);
            },
          },
          label,
        ),
      ),
    ),
    h(
      'div',
      { class: 'grid metrics-grid' },
      card(
        metricsState.watchDays === 1 ? 'Today' : `Last ${metricsState.watchDays} days`,
        big(duration(watched), 'on screen'),
        ...(top.length
          ? top.map(([key, seconds]) =>
              h(
                'div',
                { class: 'part' },
                h(
                  'div',
                  { class: 'part-head' },
                  h('b', {}, watchName(key, w, m)),
                  h('span', { class: 'sub' }, duration(seconds)),
                ),
                meter(seconds / most, ''),
              ),
            )
          : [h('p', { class: 'sub' }, 'Nothing recorded yet.')]),
        list([
          ['Screen off', totals.get('screen-off') ? duration(totals.get('screen-off')) : undefined],
          [
            'Screen saver',
            totals.get('screen-saver') ? duration(totals.get('screen-saver')) : undefined,
          ],
        ]),
      ),
      card(
        'Last 14 days',
        bars,
        h(
          'div',
          { class: 'ends' },
          h('span', {}, fortnight[0][0].toLocaleDateString([], { day: 'numeric', month: 'short' })),
          h('span', {}, 'today'),
        ),
        h(
          'p',
          { class: 'sub' },
          'Screen off and the screen saver are left out of the totals. Updated every minute.',
        ),
      ),
    ),
  );
}

// ---- System info ------------------------------------------------------------------------------

function systemView(id, d, m) {
  const t = d.telemetry || {};
  const hello = d.hello || {};
  if (!m) return waiting(m) || h('div');
  const s = m.system || {};
  const n = m.network || {};
  const serial = s.serial
    ? metricsState.showSerial
      ? s.serial
      : h(
          'button',
          {
            class: 'link',
            'data-key': 'serial',
            onclick: () => {
              metricsState.showSerial = true;
              renderMetrics(id);
            },
          },
          'Show',
        )
    : null;
  const started = known(m.uptimeMs) ? m.readAt - m.uptimeMs / 1000 : null;
  return h(
    'div',
    { class: 'grid metrics-grid wide' },
    card(
      'TV',
      list([
        ['Model', s.model || hello.model],
        ['webOS', s.webos || hello.webos],
        ['Firmware', s.firmware],
        ['Board', s.board],
        ['SoC', s.soc],
        ['Memory', s.ram || (known(t.memTotalMb) ? size(t.memTotalMb) : null)],
        ['Storage', s.storageSize],
        ['Panel', s.panelHz ? `${s.panelHz} Hz` : null],
        ['OLED cell', s.oledCell],
        ['Hardware revision', s.hardwareRevision],
        ['Serial number', serial],
      ]),
    ),
    card(
      'Software',
      list([
        ['Splendid', hello.appVersion],
        ['Splendid helper', hello.helperVersion],
        ['Homebrew Channel', s.homebrew],
        ['SDK', s.sdk],
        ['Kernel', s.kernel],
        [
          'CPU',
          known(t.coresPresent)
            ? `${t.coresPresent} cores` +
              (known(t.cpuMaxMhz) ? ` up to ${round(t.cpuMaxMhz)} MHz` : '')
            : null,
        ],
      ]),
    ),
    card(
      'Network',
      list([
        ['Host name', s.hostname],
        ['In use', n.interface],
        ['MAC in use', n.mac],
        ['Wi-Fi MAC', n.wifiMac],
        ['Wired MAC', n.wiredMac],
        ['IPv4', n.ipv4],
        [
          'IPv6',
          (n.ipv6 || []).length
            ? h('span', {}, ...n.ipv6.flatMap((a, i) => (i ? [h('br'), a] : [a])))
            : null,
        ],
        ['Wi-Fi network', n.ssid],
      ]),
    ),
    card(
      'Power',
      list([
        ['Panel hours', hours(t.panelHours)],
        ['Up for', uptime(t.uptimeS)],
        ['Started', started ? clock(started) : null],
        ['Switched on by', words(s.powerOnReason)],
      ]),
    ),
  );
}
