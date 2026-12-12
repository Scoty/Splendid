import assert from 'node:assert/strict';
import fs from 'node:fs/promises';
import path from 'node:path';
import { spawnSync } from 'node:child_process';
import sharp from 'sharp';
import { buildArgs, launcher, openSection, prebuilt } from './launcher.mjs';

const root = path.resolve(import.meta.dirname, '..');
const out = path.join(root, '.build');
await fs.mkdir(out, { recursive: true });
const run = (command, args) => {
  const result = spawnSync(command, args, { cwd: root, stdio: 'inherit', timeout: 120000 });
  if (result.error) throw result.error;
  assert.equal(result.status, 0, `${command} failed`);
};
if (!prebuilt) run('cargo', buildArgs());
const binary = launcher(root);
const temporary = await fs.mkdtemp(path.join(out, 'smoke-'));
try {
  const preferences = path.join(temporary, 'preferences.json');
  const scenario = async (name, script, extra = []) => {
    const screenshot = path.join(out, `${name}.png`);
    const dump = path.join(temporary, `${name}.json`);
    const diagnostics = path.join(out, `${name}-render.json`);
    run(binary, [
      '--preferences',
      preferences,
      '--script',
      script,
      '--frames',
      '90',
      '--screenshot',
      screenshot,
      '--dump-state',
      dump,
      '--diagnostics',
      diagnostics,
      ...extra,
    ]);
    const state = JSON.parse(await fs.readFile(dump, 'utf8'));
    const render = JSON.parse(await fs.readFile(diagnostics, 'utf8'));
    assert.equal(
      render.capture.glyph_failures,
      0,
      'Visible vector text must remain valid across cache reuse',
    );
    assert.equal(render.last_presented.glyph_failures, 0);
    assert.equal(render.capture.font_antialiasing, 'vector grayscale coverage');
    assert.equal(render.capture.missing_glyphs, 0);
    assert.equal(render.capture.missing_images, 0);
    state.render = render;
    assert.equal(state.error, null);
    const stats = await sharp(screenshot).stats();
    assert.equal(
      stats.channels[3].min,
      255,
      'UI compositing must preserve opaque framebuffer alpha',
    );
    assert.ok(
      stats.channels.slice(0, 3).some((channel) => channel.stdev > 10),
      'Framebuffer must contain rendered UI',
    );
    return state;
  };
  const home = await scenario('home', 'down');
  // One Down from Home's hero selects the nearest input circle: HDMI 1, the leftmost, as the
  // inputs read HDMI 1, HDMI 2 from left to right.
  assert.deepEqual(home.focus, { Input: 'com.webos.app.hdmi1' });
  const hidden = await scenario('apps', 'apps,down,down,menu,down,enter');
  assert.ok(hidden.preferences.hidden.includes('netflix'));
  assert.deepEqual(hidden.focus, { App: 'youtube.leanback.v4' });
  // Reload from disk, find Netflix in Hidden, and restore it.
  const restored = await scenario(
    'restored',
    'apps,down,right,right,right,right,right,down,menu,down,enter',
  );
  assert.deepEqual(restored.preferences.hidden, []);
  const searched = await scenario('search', 'apps,type:YouTube,back');
  assert.equal(searched.query, 'YouTube');
  assert.deepEqual(searched.apps, ['youtube.leanback.v4']);
  for (const [id, title] of [
    ['coupangplay', 'Coupang Play'],
    ['com.frograms.watchaplay.webos', 'Watcha Play'],
    ['pooq', 'Wavve'],
    ['com.cmb.rainbowtv', 'Rainbow TV'],
    ['com.lgtvod.kr.app', 'LG TV VOD'],
  ]) {
    const koreanApp = await scenario(`korean-${id}`, `apps,type:${title},back`);
    assert.deepEqual(koreanApp.apps, [id]);
    assert.ok(koreanApp.ui_text.includes(title));
  }
  // Settings > Wallpaper > Type > Video is a real persisted setting in the redesigned UI.
  const settings = await scenario('settings', `${openSection('Wallpaper')},enter,down,enter`);
  assert.equal(settings.preferences.background, 'video');
  const saved = await scenario('saved', 'home');
  assert.equal(saved.preferences.background, 'video');
  assert.ok(saved.apps.includes('netflix'));
  const clock = await scenario('clock', `${openSection('Home screen')},enter`);
  assert.equal(clock.subpage, 'Clock');
  assert.equal(clock.focus, 'ClockFormat');
  assert.ok(clock.ui_text.includes('Clock format'));
  assert.ok(clock.ui_text.includes('Time format'));
  const input = await scenario('inputs', `${openSection('Inputs')},enter,up,enter`);
  assert.equal(input.preferences.input_modes['com.webos.app.hdmi1'], 'Off');
  assert.equal(input.subpage, null);
  const closed = await scenario('dialog-closed', 'apps,down,down,menu,click:100:900');
  assert.equal(closed.modal, false);
  assert.deepEqual(closed.focus, { App: 'netflix' });
  const fixedTime = ['--time', '2026-10-21T20:41:00+02:00'];
  const one = await scenario('density-1x', 'home,down', fixedTime);
  const two = await scenario('density-2x', 'home,down', [...fixedTime, '--capture-scale', '2']);
  assert.deepEqual(two.render.capture.target, { width: 3840, height: 2160 });
  assert.equal(two.render.capture.viewport.scale, 2);
  assert.equal(one.render.capture.viewport.scale, 1);
  assert.equal(two.render.capture.max_logical_font_px, one.render.capture.max_logical_font_px);
  for (const capture of [one.render.capture, two.render.capture]) {
    assert.ok(
      Math.abs(
        capture.max_physical_font_px - capture.max_logical_font_px * capture.viewport.scale,
      ) <= 0.126,
    );
  }
  assert.ok(
    two.render.capture.max_physical_font_px > one.render.capture.max_physical_font_px * 1.9,
  );
  assert.ok(two.render.capture.cached_glyphs > 0);
  assert.ok(two.render.capture.cached_text_runs > 0);
  assert.ok(two.render.capture.text_geometry_bytes > 0);
  assert.ok(two.render.capture.text_triangles > 0);
  assert.equal(
    two.render.drawable_is_4k,
    two.render.drawable.width >= 3840 && two.render.drawable.height >= 2160,
  );
  const uhd = await sharp(path.join(out, 'density-2x.png')).metadata();
  assert.equal(uhd.width, 3840);
  assert.equal(uhd.height, 2160);
  const low = await sharp(path.join(out, 'density-1x.png'))
    .extract({ left: 84, top: 265, width: 600, height: 96 })
    .resize(1200, 192, { kernel: 'cubic' })
    .raw()
    .toBuffer();
  const high = await sharp(path.join(out, 'density-2x.png'))
    .extract({ left: 168, top: 530, width: 1200, height: 192 })
    .raw()
    .toBuffer();
  assert.notDeepEqual(high, low, '4K vector text must use the drawable pixel scale');
  const hasWallpaper = await fs.access(path.join(out, 'assets/wallpapers/forest@2x.jpg')).then(
    () => true,
    () => false,
  );
  assert.equal(
    two.render.capture.high_resolution_wallpaper,
    hasWallpaper && two.render.graphics.max_texture_size >= 3840,
  );
  const profiled = await scenario('profile', 'home,down', ['--profile-frames', '24', ...fixedTime]);
  assert.equal(profiled.render.profile.presented, 24);
  assert.ok(profiled.render.profile.pacing.samples > 0);
  assert.ok(profiled.render.profile.cpu_submission.mean_ms >= 0);
  // Home screen: Clock, Greeting, Widgets, App names, Remote battery.
  const greetingEditor = `${openSection('Home screen')},down,enter`;
  for (const name of ['Ana', 'Bob']) {
    const named = await scenario(
      `greeting-${name}`,
      `${greetingEditor},type:${name},back,home`,
      fixedTime,
    );
    assert.equal(named.preferences.greeting_name, name);
    // The greeting is drawn word by word once it wraps, which it does beside the TV status
    // widget (on the TV, Luma's crypto widget took the same place).
    assert.ok(named.ui_text.join('').includes(`Good evening, ${name}.`));
    assert.equal(
      JSON.parse(await fs.readFile(preferences, 'utf8')).greeting_name,
      name,
      'Keyboard completion must save without waiting for another SDL input event',
    );
  }
  const greeting = await scenario('greeting-settings', `${greetingEditor},down,down`);
  assert.equal(greeting.subpage, 'Greeting');
  assert.equal(greeting.focus, 'GreetingNameClear');
  assert.ok(greeting.ui_text.includes('Clear name'));

  const appNamesEditor = `${openSection('Home screen')},down,down,down,enter`;
  const appNames = await scenario('app-name-settings', appNamesEditor);
  assert.equal(appNames.subpage, 'AppNames');
  assert.ok(appNames.ui_text.includes('Show on Home'));
  assert.ok(appNames.ui_text.includes('Show on Apps'));
  assert.equal(appNames.preferences.show_home_names, false);
  assert.equal(appNames.preferences.show_app_names, true);
  const customNames = await scenario(
    'home-names-enabled',
    `${appNamesEditor},enter,down,enter,back,home`,
  );
  assert.equal(customNames.preferences.show_home_names, true);
  assert.equal(customNames.preferences.show_app_names, false);
  assert.ok(customNames.ui_text.includes('Netflix'));
  const hiddenNames = await scenario('app-names-disabled', 'apps');
  assert.equal(hiddenNames.preferences.show_app_names, false);
  assert.ok(!hiddenNames.ui_text.includes('Netflix'));

  const renamedInput = await scenario(
    'input-rename-focus',
    `${openSection('Inputs')},down,enter,down,type:Console,back`,
  );
  assert.equal(renamedInput.focus, 'InputRename');
  assert.equal(renamedInput.preferences.input_names['com.webos.app.hdmi2'], 'Console');
  assert.ok(renamedInput.ui_text.includes('Clear name'));
  const clockEditor = `${openSection('Home screen')},enter`;
  // A new install shows a 24-hour clock with seconds: focus starts on HH:MM:SS.
  const timeFormat = await scenario('clock-time-format', `${clockEditor},down,enter`);
  assert.equal(timeFormat.subpage, 'TimeFormat');
  assert.deepEqual(timeFormat.focus, { Choice: 1 });
  assert.ok(timeFormat.ui_text.includes('HH:MM'));
  assert.ok(timeFormat.ui_text.includes('HH:MM:SS'));
  const withoutSeconds = await scenario(
    'clock-time-format-saved',
    `${clockEditor},down,enter,up,enter`,
  );
  assert.equal(withoutSeconds.subpage, 'Clock');
  assert.equal(withoutSeconds.focus, 'ClockTimeFormat');
  assert.equal(withoutSeconds.preferences.show_seconds, false);
  assert.equal(withoutSeconds.preferences.hour_24, true);
  const clockFocus = await scenario('clock-format-focus', `${clockEditor},enter,up`);
  assert.equal(clockFocus.subpage, 'ClockFormat');
  assert.deepEqual(clockFocus.focus, { Choice: 0 });
  const system = await scenario('system-settings', `${openSection('System')},down`);
  // System is Splendid itself: Language, Add-ons, Splendid as Home, Apps, TV status.
  assert.deepEqual(system.focus, { Setting: 11 });
  for (const title of ['Language', 'Add-ons', 'Splendid as Home', 'Apps', 'TV status'])
    assert.ok(system.ui_text.includes(title), title);
  // What you watch has its section too.
  const media = await scenario('media-settings', `${openSection('Media')},down`);
  assert.deepEqual(media.focus, { Setting: 15 });
  for (const title of ['Stacks', 'Continue watching', 'Playback']) {
    assert.ok(media.ui_text.includes(title), title);
    assert.ok(!system.ui_text.includes(title), `${title} is not in System`);
  }
  // The TV's own settings have their section.
  const tv = await scenario('tv-settings', `${openSection('TV')},down`);
  assert.deepEqual(tv.focus, { Setting: 25 });
  for (const title of [
    'Picture and sound',
    'Power',
    'Game',
    'Remote buttons',
    'Ambient light',
    'Screen time',
    'Privacy',
    'Screen care',
  ]) {
    assert.ok(tv.ui_text.includes(title), title);
    assert.ok(!system.ui_text.includes(title), `${title} is not in System`);
  }
  const power = await scenario('tv-power', `${openSection('TV')},down,enter`);
  for (const title of ['Sleep timer', 'Turn TV off when idle', 'Turn screen off', 'Restart TV'])
    assert.ok(power.ui_text.includes(title), title);
  assert.ok(system.ui_text.includes('Refresh apps & inputs'));
  assert.ok(system.ui_text.includes('Quit app'));
  console.log(
    'Native smoke checks passed: rendering/alpha, navigation, persistence, SDL pointer input, DPI-aware glyphs, 4K capture and presentation profiling.',
  );
} finally {
  await fs.rm(temporary, { recursive: true, force: true });
}
