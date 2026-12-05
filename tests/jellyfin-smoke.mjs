// Desktop smoke test of the Jellyfin rows and title page against a local mock server:
// rows load when the launcher starts (not only after linking), and the title page shows the
// MDBList ratings (the plugin's icon where the server has one, a text badge where not) and the
// format badges people know (Dolby Vision, 7.1).
import assert from 'node:assert/strict';
import fs from 'node:fs/promises';
import path from 'node:path';
import http from 'node:http';
import { spawn } from 'node:child_process';

const root = path.resolve(import.meta.dirname, '..');
const out = path.join(root, '.build');
await fs.mkdir(out, { recursive: true });
const temporary = await fs.mkdtemp(path.join(out, 'jellyfin-smoke-'));
const binary = path.resolve(root, process.env.CARGO_TARGET_DIR ?? 'target', 'debug/splendid');

const movie = 'a1b2c3d4e5f60718293a4b5c6d7e8f90';
const item = {
  Id: movie,
  Name: 'The Quiet Meridian',
  Type: 'Movie',
  ProductionYear: 2025,
  RunTimeTicks: 124 * 60 * 10_000_000,
  Genres: ['Science Fiction', 'Drama'],
  Overview: 'A radio astronomer decodes a signal that seems to answer her father.',
  People: [{ Name: 'Ingrid Halvorsen', Type: 'Director' }],
  MediaStreams: [
    {
      Type: 'Video',
      Width: 3840,
      Height: 1608,
      VideoRange: 'HDR',
      VideoRangeType: 'DOVIWithHDR10',
    },
    { Type: 'Audio', DisplayTitle: 'English - TrueHD Atmos 7.1', Channels: 8 },
  ],
};
const requests = [];
const server = http.createServer((request, response) => {
  const url = new URL(request.url, 'http://127.0.0.1');
  requests.push(url.pathname);
  response.on('error', () => {});
  const json = (value, status = 200) => {
    response.writeHead(status, { 'Content-Type': 'application/json' });
    response.end(JSON.stringify(value));
  };
  if (url.pathname === '/Items/Latest') return json([item]);
  if (url.pathname === '/UserItems/Resume') return json({ Items: [] });
  if (url.pathname === `/Items/${movie}`) return json(item);
  if (url.pathname === '/Plugins/MdbListRatings/Assets/IMDb.png') {
    // A 3×2 stand-in for the plugin's IMDb icon; the others are missing (text badges).
    response.writeHead(200, { 'Content-Type': 'image/png' });
    response.end(
      Buffer.from(
        'iVBORw0KGgoAAAANSUhEUgAAAAMAAAACCAYAAACddGYaAAAAFElEQVR4XmP8elTiPwMUMMEYIAAAQsUC1TBojpwAAAAASUVORK5CYII=',
        'base64',
      ),
    );
    return;
  }
  if (url.pathname === '/Plugins/MdbListRatings/WebClientSettings') return json({});
  if (url.pathname === '/Plugins/MdbListRatings/CachedByItemId')
    return json({
      hasCache: true,
      ratings: [
        { source: 'imdb', value: 7.9, score: 79 },
        { source: 'tomatoes', value: 91, score: 91 },
      ],
    });
  return json({}, 404);
});
await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve));
const origin = `http://127.0.0.1:${server.address().port}`;

async function run(args) {
  await new Promise((resolve, reject) => {
    // Posters are cached in the temporary directory; keep runs apart.
    const child = spawn(binary, args, {
      cwd: root,
      stdio: 'inherit',
      env: { ...process.env, TMPDIR: temporary },
    });
    const timeout = setTimeout(() => {
      child.kill('SIGKILL');
      reject(new Error('Jellyfin smoke child timed out'));
    }, 30000);
    child.on('exit', (code) => {
      clearTimeout(timeout);
      if (code === 0) resolve();
      else reject(new Error(`splendid exited ${code}`));
    });
  });
}
async function scenario(name, script, frames) {
  const preferences = path.join(temporary, `${name}-preferences.json`);
  await fs.writeFile(
    preferences,
    JSON.stringify({
      reduced_motion: true,
      jellyfin: {
        server: origin,
        server_name: 'Test',
        user_id: 'user',
        user_name: 'Ana',
        token: 'test-token',
        device_id: 'test-device',
      },
      stacks: [{ name: 'Recently added', source: 'jellyfin', collection: 'latest', show: true }],
    }),
  );
  const dump = path.join(temporary, `${name}.json`);
  await run([
    '--preferences',
    preferences,
    '--script',
    script,
    '--frames',
    String(frames),
    '--time',
    '2026-12-05T19:40:00+02:00',
    '--screenshot',
    path.join(out, `jellyfin-${name}.png`),
    '--dump-state',
    dump,
  ]);
  return JSON.parse(await fs.readFile(dump, 'utf8'));
}

try {
  const home = await scenario('home', 'home', 240);
  assert.ok(requests.includes('/Items/Latest'), 'Home rows load at start');
  assert.ok(home.ui_text.includes('Recently added'));

  const title = await scenario('title', 'home,down,wait,wait,enter', 420);
  for (const text of ['The Quiet Meridian', '7.9', 'Tomatometer', '91%', 'Dolby Vision', '7.1']) {
    assert.ok(title.ui_text.includes(text), text);
  }
  // IMDb is drawn as the server's icon, so its name is not text on the page.
  assert.ok(!title.ui_text.includes('IMDb'));
  assert.ok(requests.includes('/Plugins/MdbListRatings/Assets/IMDb.png'));
  assert.ok(!title.ui_text.some((text) => text.includes('VisionWith')));
  console.log('Jellyfin smoke: rows at start, ratings and format badges on the title page');
} finally {
  server.close();
  await fs.rm(temporary, { recursive: true, force: true });
}
