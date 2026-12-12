// Splendid server page: the device page's tabs (Metrics is in metrics.js), and the Settings tab. The settings come from the
// TV itself (get-settings: the shared schema and every value), so a TV and this server can run
// different builds; each change is sent at once with set-settings and shows on the TV at once.
// Uses app.js's helpers (h, api, toast, fail, ask, state).
'use strict';

const TABS = [
  ['control', 'Control'],
  ['metrics', 'Metrics'],
  ['settings', 'Settings'],
];

/** The TV shown and its tab, from the address: `#/tv/<id>` or `#/tv/<id>/<tab>`. */
function shownDevice() {
  const match = location.hash.match(/^#\/tv\/([A-Za-z0-9-]+)(?:\/([a-z]+))?$/);
  if (!match) return null;
  const tab = TABS.some(([key]) => key === match[2]) ? match[2] : 'control';
  return { id: match[1], tab };
}

// oxlint-disable-next-line no-unused-vars -- called by app.js
function deviceTabs(id) {
  return h(
    'nav',
    { class: 'page-tabs', 'aria-label': 'TV pages', id: 'page-tabs' },
    ...TABS.map(([key, label]) =>
      h(
        'a',
        {
          href: '#/tv/' + encodeURIComponent(id) + (key === 'control' ? '' : '/' + key),
          'data-tab': key,
        },
        label,
      ),
    ),
  );
}

/** Shows one tab of the device page (already mounted). */
// oxlint-disable-next-line no-unused-vars -- called by app.js
function showTab(id, tab) {
  for (const link of document.querySelectorAll('#page-tabs a')) {
    if (link.dataset.tab === tab) link.setAttribute('aria-current', 'page');
    else link.removeAttribute('aria-current');
  }
  for (const [key] of TABS) {
    const panel = document.getElementById('tab-' + key);
    if (panel) panel.hidden = key !== tab;
  }
  if (tab === 'settings') loadSettings(id);
  if (tab === 'metrics') metricsOpen(id);
  else metricsClose();
}

// ---- Settings ---------------------------------------------------------------------------------

const settingsState = {
  /** Device id → { schema, values, root, launcher, apps, pageNotes }. */
  byDevice: new Map(),
  /** The page shown: a page id of the schema; the first page until one is picked. */
  page: '',
  loading: null,
  /** Re-read after a TV setting changed: LG may change others with it (picture mode → light). */
  reread: null,
};

function settingsSupported(id) {
  const d = state.devices.get(id) || {};
  return !!(
    d.hello &&
    Array.isArray(d.hello.commands) &&
    d.hello.commands.includes('get-settings')
  );
}

async function loadSettings(id, quiet) {
  const panel = document.getElementById('tab-settings');
  if (!panel) return;
  const d = state.devices.get(id) || {};
  if (!d.online) return renderSettings(id, 'The TV is offline. Its settings show while it is on.');
  if (!settingsSupported(id))
    return renderSettings(
      id,
      "This TV's Splendid is older than this server. Update it to change settings here.",
    );
  if (!quiet && !settingsState.byDevice.has(id)) renderSettings(id, 'Reading the TV…');
  if (settingsState.loading === id) return;
  settingsState.loading = id;
  try {
    const reply = await api('POST', `/api/devices/${encodeURIComponent(id)}/command`, {
      command: { name: 'get-settings' },
      confirm: false,
    });
    const result = reply.result || {};
    if (!result.schema || !Array.isArray(result.schema.settings))
      throw new Error('The TV sent no settings');
    settingsState.byDevice.set(id, {
      schema: result.schema,
      values: result.values || {},
      root: !!result.root,
      launcher: !!result.launcher,
      // The TV's apps, for settings that open one; notes the TV has for a page.
      apps: Array.isArray(result.apps) ? result.apps : [],
      pageNotes: result.pageNotes && typeof result.pageNotes === 'object' ? result.pageNotes : {},
    });
    renderSettings(id);
  } catch (error) {
    if (!quiet) fail(error);
    if (!settingsState.byDevice.has(id)) renderSettings(id, 'The settings could not be read.');
  } finally {
    settingsState.loading = null;
  }
}

/** Called by app.js when the TV's state changes. */
// oxlint-disable-next-line no-unused-vars -- called by app.js
function settingsRefresh(id, type) {
  const shown = shownDevice();
  if (!shown || shown.id !== id || shown.tab !== 'settings') return;
  if (type === 'online' || type === 'hello') {
    settingsState.byDevice.delete(id);
    loadSettings(id, true);
  }
}

function renderSettings(id, message) {
  const panel = document.getElementById('tab-settings');
  if (!panel) return;
  const data = settingsState.byDevice.get(id);
  if (!data || message) {
    panel.replaceChildren(
      h('div', { class: 'card empty-card' }, h('p', { class: 'empty' }, message)),
    );
    return;
  }
  const pages = (data.schema.pages || []).filter((p) =>
    data.schema.settings.some((s) => s.page === p.page),
  );
  if (!pages.some((p) => p.page === settingsState.page) && pages.length)
    settingsState.page = pages[0].page;
  const page = pages.find((p) => p.page === settingsState.page) || {};
  const notes = [];
  if (!data.launcher)
    notes.push(
      "Splendid isn't running on the TV: its settings are saved and apply when it starts.",
    );
  if (!data.root) notes.push('The TV is not rooted: some settings are not available.');
  // What the TV says about this page (why its remote buttons can't be changed, say).
  const pageNote = data.pageNotes && data.pageNotes[page.page];
  if (pageNote) notes.push(pageNote);
  panel.replaceChildren(
    h(
      'div',
      { class: 'settings' },
      h(
        'nav',
        { class: 'card settings-pages', 'aria-label': 'Settings pages' },
        ...pages.flatMap((p, i) => [
          // The TV's own sections, in its order (a TV with an older Splendid names none).
          p.section && p.section !== pages[i - 1]?.section
            ? h('h4', { class: 'settings-section' }, p.section)
            : null,
          h(
            'button',
            {
              class: 'settings-page',
              'aria-current': p.page === settingsState.page ? 'page' : undefined,
              onclick: () => {
                settingsState.page = p.page;
                renderSettings(id);
                document.querySelector('.settings-list h3')?.focus();
              },
            },
            h('b', {}, p.title),
            h('span', {}, p.summary),
          ),
        ]),
        h(
          'div',
          { class: 'actions mt-16' },
          h('button', { onclick: () => loadSettings(id) }, 'Read again'),
        ),
      ),
      h(
        'section',
        { class: 'card settings-list', 'aria-label': page.title },
        h('h3', { tabindex: '-1' }, page.title),
        h('p', { class: 'sub' }, 'On the TV: ' + (page.path || '')),
        ...notes.map((n) => h('p', { class: 'note' }, n)),
        ...settingRows(id, data, page.page),
      ),
    ),
  );
}

function settingRows(id, data, page) {
  const out = [];
  for (const s of data.schema.settings) {
    if (s.page !== page) continue;
    if (s.group) out.push(h('h4', { class: 'group' }, s.group));
    out.push(
      h(
        'div',
        { class: 'setting', 'data-id': s.id },
        h(
          'div',
          { class: 'what' },
          h('b', { id: 'name-' + s.id }, s.name),
          s.description ? h('span', {}, s.description) : null,
        ),
        h('div', { class: 'control' }, control(id, data, s)),
      ),
    );
  }
  return out;
}

const label = (s, value, apps) => {
  if (value === null || value === undefined) return '—';
  if (Array.isArray(s.options)) {
    const option = s.options.find((o) => same(o.value, value));
    if (option) return option.label;
  }
  if (s.type === 'app') {
    const app = (apps || []).find((a) => a.id === value);
    if (app) return app.title;
  }
  if (typeof value === 'boolean') return value ? 'On' : 'Off';
  if (s.type === 'number') return value + (s.unit ? (s.unit === '%' ? ' %' : ' ' + s.unit) : '');
  return String(value);
};
const same = (a, b) =>
  typeof a === 'string' && typeof b === 'string'
    ? a.toLowerCase() === b.toLowerCase()
    : String(a) === String(b);

/** The control for one setting: what it takes, or why it can't be changed here. */
function control(id, data, s) {
  const value = data.values[s.id];
  const labelled = { 'aria-labelledby': 'name-' + s.id };
  const missing = (value === null || value === undefined) && s.type !== 'action';
  if (missing && s.store && s.store.kind !== 'pref')
    return h(
      'span',
      { class: 'value muted' },
      s.root && !data.root ? 'Needs root' : 'Not on this TV',
    );
  if (s.type === 'action' && s.root && !data.root)
    return h('span', { class: 'value muted' }, 'Needs root');
  switch (s.type) {
    case 'toggle':
      return h(
        'button',
        Object.assign(
          {
            class: 'switch',
            role: 'switch',
            'aria-checked': String(value === true),
            onclick: () => change(id, s, value !== true),
          },
          labelled,
        ),
        h('span', { class: 'knob' }),
      );
    case 'choice': {
      const options = s.options || [];
      const short = options.length <= 4 && options.every((o) => String(o.label).length <= 14);
      if (short)
        return h(
          'div',
          Object.assign({ class: 'seg', role: 'radiogroup' }, labelled),
          ...options.map((o) =>
            h(
              'button',
              {
                role: 'radio',
                'aria-checked': String(same(o.value, value)),
                onclick: () => same(o.value, value) || change(id, s, o.value),
              },
              o.label,
            ),
          ),
        );
      // Option values are indexes: the TV's values may be numbers or text.
      const select = h(
        'select',
        Object.assign(
          { onchange: () => change(id, s, options[Number(select.value)].value) },
          labelled,
        ),
        ...options.map((o, i) =>
          h('option', { value: String(i), selected: same(o.value, value) }, o.label),
        ),
      );
      if (!options.some((o) => same(o.value, value)))
        select.prepend(h('option', { value: '', selected: true, disabled: true }, label(s, value)));
      return select;
    }
    case 'app': {
      // The options, then the TV's apps by name. Values are indexes into this list.
      const options = s.options || [];
      const apps = (data.apps || []).filter((a) => !options.some((o) => same(o.value, a.id)));
      const all = [...options.map((o) => [o.value, o.label]), ...apps.map((a) => [a.id, a.title])];
      const select = h(
        'select',
        Object.assign({ onchange: () => change(id, s, all[Number(select.value)][0]) }, labelled),
        ...options.map((o, i) =>
          h('option', { value: String(i), selected: same(o.value, value) }, o.label),
        ),
        apps.length
          ? h(
              'optgroup',
              { label: 'Apps' },
              ...apps.map((a, i) =>
                h(
                  'option',
                  { value: String(options.length + i), selected: a.id === value },
                  a.title,
                ),
              ),
            )
          : null,
      );
      if (!all.some(([v]) => same(v, value)))
        select.prepend(
          h('option', { value: '', selected: true, disabled: true }, label(s, value, data.apps)),
        );
      return select;
    }
    case 'number': {
      const shown = h('output', {}, label(s, value));
      const range = h(
        'input',
        Object.assign(
          {
            type: 'range',
            min: s.min,
            max: s.max,
            step: s.step || 1,
            value: value ?? s.min,
            oninput: () => (shown.textContent = label(s, Number(range.value))),
            onchange: () => change(id, s, Number(range.value)),
          },
          labelled,
        ),
      );
      return h('div', { class: 'range' }, range, shown);
    }
    case 'text': {
      const input = h(
        'input',
        Object.assign(
          {
            type: 'text',
            maxlength: s.max || 64,
            value: value ?? '',
            onchange: () => change(id, s, input.value.trim()),
          },
          labelled,
        ),
      );
      return input;
    }
    case 'action':
      return h(
        'button',
        {
          class: s.confirm ? 'danger' : undefined,
          onclick: () => change(id, s, null),
        },
        s.name,
      );
    default:
      return h('span', { class: 'value' }, label(s, value));
  }
}

/** Sends one change; the row shows it at once and goes back if the TV refuses. */
async function change(id, s, value, confirmed) {
  const data = settingsState.byDevice.get(id);
  if (!data) return;
  if (s.confirm && !confirmed) {
    if (!(await ask(s.confirm, s.description || 'The TV does it now.'))) return;
    confirmed = true;
  }
  const previous = data.values[s.id];
  if (s.type !== 'action') {
    data.values[s.id] = value;
    renderSettings(id);
  }
  const row = document.querySelector(`.setting[data-id="${CSS.escape(s.id)}"]`);
  row?.classList.add('saving');
  const undo = () => {
    if (s.type === 'action') return;
    data.values[s.id] = previous;
    renderSettings(id);
  };
  let reply;
  try {
    reply = await api('POST', `/api/devices/${encodeURIComponent(id)}/command`, {
      command: { name: 'set-settings', changes: { [s.id]: value } },
      confirm: !!confirmed,
    });
  } catch (error) {
    row?.classList.remove('saving');
    // A setting this server's build doesn't know (the TV is newer) asks first.
    if (!confirmed && /confirm/i.test(error.message || '')) {
      undo();
      if (await ask('Change ' + s.name + '?', "This server doesn't know this setting yet."))
        return change(id, s, value, true);
      return;
    }
    undo();
    return fail(error);
  }
  row?.classList.remove('saving');
  const result = reply.result && reply.result.results ? reply.result.results[s.id] : undefined;
  if (result !== 'ok') {
    undo();
    return toast(result || 'The TV refused', true);
  }
  if (s.type === 'action') toast(s.name + ': done');
  if (s.store && s.store.kind !== 'pref') {
    clearTimeout(settingsState.reread);
    settingsState.reread = setTimeout(() => loadSettings(id, true), 1200);
  }
}
