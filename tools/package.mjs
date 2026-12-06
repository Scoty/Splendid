import fs from 'node:fs/promises';
import path from 'node:path';
import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { prepareWebosRuntime, verifyWebosSdl } from './webos-runtime.mjs';
import { normalizeAndVerifyPackage } from './ipk.mjs';
import { packageWebPlayer } from './package-player.mjs';
import { buildCatalog, buildInfo, readPlayerPin, releaseTag } from './catalog.mjs';

const root = path.resolve(import.meta.dirname, '..');
const highResolution = process.argv.includes('--4k');
const manifest = JSON.parse(await fs.readFile(path.join(root, 'appinfo.json'), 'utf8'));
const project = JSON.parse(await fs.readFile(path.join(root, 'package.json'), 'utf8'));
if (
  project.version !== manifest.version ||
  manifest.id !== 'uk.scoty.splendid' ||
  manifest.type !== 'native' ||
  manifest.main !== 'splendid'
) {
  throw new Error(
    'Native package metadata must use uk.scoty.splendid, main splendid, and synchronized versions.',
  );
}
const binary = path.join(root, 'target/armv7-unknown-linux-gnueabi/release/splendid');
const bytes = await fs.readFile(binary);
if (
  bytes.length < 52 ||
  bytes.subarray(0, 4).toString('hex') !== '7f454c46' ||
  bytes[4] !== 1 ||
  bytes[5] !== 1 ||
  bytes.readUInt16LE(18) !== 40 ||
  (bytes.readUInt32LE(36) & 0x400) !== 0
) {
  throw new Error(
    'Packaging requires a 32-bit little-endian ARM soft-float ELF from build-webos.sh.',
  );
}
const out = path.join(root, '.build');
const dist = path.join(root, 'dist');
let vectorManifest;
try {
  vectorManifest = JSON.parse(
    await fs.readFile(path.join(out, 'assets/vector-artwork.json'), 'utf8'),
  );
} catch (error) {
  throw new Error('Prepare vector artwork with pnpm assets:vector before packaging.', {
    cause: error,
  });
}
if (
  vectorManifest.version !== 1 ||
  !Array.isArray(vectorManifest.assets) ||
  vectorManifest.assets.length === 0
) {
  throw new Error('Invalid native vector artwork manifest. Regenerate native assets.');
}
for (const file of vectorManifest.assets) {
  if (typeof file !== 'string' || !/^(logos|ui-icons)\/[a-z0-9-]+\.lvec$/.test(file)) {
    throw new Error('Invalid native vector artwork path.');
  }
  const mesh = await fs.readFile(path.join(out, 'assets', file));
  if (
    mesh.length < 20 ||
    mesh.subarray(0, 8).toString() !== 'LUMAVEC1' ||
    mesh.readUInt32LE(16) === 0 ||
    mesh.readUInt32LE(16) % 3 !== 0 ||
    mesh.length !== 20 + mesh.readUInt32LE(16) * 36
  ) {
    throw new Error(`Invalid native vector geometry: ${file}`);
  }
}
const stage = path.join(out, 'package');
await fs.rm(stage, { recursive: true, force: true });
await fs.mkdir(stage, { recursive: true });
await fs.mkdir(dist, { recursive: true });
await fs.copyFile(binary, path.join(stage, manifest.main));
await fs.chmod(path.join(stage, manifest.main), 0o755);
await fs.cp(path.join(out, 'assets'), path.join(stage, 'assets'), {
  recursive: true,
  filter: (source) =>
    path.basename(source) !== '.DS_Store' &&
    // Protect direct packaging calls that reuse an older generated asset cache.
    !['app-icons', 'icons.json', 'colors.json', 'splash'].includes(path.basename(source)) &&
    (highResolution || !source.endsWith('@2x.jpg')) &&
    !(
      source.endsWith('.png') && ['logos', 'ui-icons'].includes(path.basename(path.dirname(source)))
    ),
});
await fs.copyFile(path.join(out, 'assets/app-icon.png'), path.join(stage, 'app-icon.png'));
await fs.copyFile(
  path.join(out, 'assets/app-icon-large.png'),
  path.join(stage, 'app-icon-large.png'),
);
// Splash images: one per background, plus splash.png (plain black) read by webOS.
await fs.mkdir(path.join(stage, 'splash'), { recursive: true });
for (const file of await fs.readdir(path.join(out, 'assets/splash')))
  await fs.copyFile(path.join(out, 'assets/splash', file), path.join(stage, 'splash', file));
await fs.copyFile(path.join(out, 'assets/splash/black.png'), path.join(stage, 'splash.png'));
// The safety net: root helper (takeover, supervisor, remote agent) and the pure-shell boot hook
// and recovery CLI. The helper copies them to /var/lib/splendid/bin when Home takeover is enabled.
const helper = await fs.readFile(
  path.join(root, 'target/helper/armv7-unknown-linux-gnueabi/release/splendid-helper'),
);
if (helper.subarray(0, 4).toString('hex') !== '7f454c46' || helper.readUInt16LE(18) !== 40) {
  throw new Error('Packaging requires the ARM splendid-helper from build-webos.sh.');
}
await fs.writeFile(path.join(stage, 'splendid-helper'), helper);
await fs.chmod(path.join(stage, 'splendid-helper'), 0o755);
await fs.mkdir(path.join(stage, 'tv'), { recursive: true });
for (const file of ['boot.sh', 'splendidctl', 'splendid-wake.sh', 'read-app-icon.cjs']) {
  await fs.copyFile(path.join(root, 'tv', file), path.join(stage, 'tv', file));
  await fs.chmod(path.join(stage, 'tv', file), file.endsWith('.cjs') ? 0o644 : 0o755);
}
await fs.copyFile(path.join(root, 'LICENSE'), path.join(stage, 'LICENSE'));
await fs.copyFile(
  path.join(root, 'THIRD_PARTY_NOTICES.md'),
  path.join(stage, 'THIRD_PARTY_NOTICES.md'),
);
await fs.copyFile(path.join(root, 'assets.md'), path.join(stage, 'ASSETS.md'));
await fs.mkdir(path.join(stage, 'lib'));
const hwDir = path.join(out, 'hardware-wallpaper');
await fs.copyFile(path.join(hwDir, 'splendid-demux'), path.join(stage, 'splendid-demux'));
await fs.chmod(path.join(stage, 'splendid-demux'), 0o755);
async function copyLibrary(directory, name) {
  const library = await fs.readFile(path.join(directory, name));
  if (
    library.length < 52 ||
    library.subarray(0, 4).toString('hex') !== '7f454c46' ||
    library[4] !== 1 ||
    library[5] !== 1 ||
    library.readUInt16LE(18) !== 40 ||
    (library.readUInt32LE(36) & 0x400) !== 0
  ) {
    throw new Error(`Not an ARM soft-float webOS library: ${name}`);
  }
  if (/^libSDL2(?:-2\.0)?\.so(?:\.[0-9]+)*$/.test(name)) verifyWebosSdl(library);
  await fs.writeFile(path.join(stage, 'lib', name), library);
}
// Explicitly selected ARM libraries can override the pinned SDL-webOS runtime.
if (process.env.WEBOS_NATIVE_LIBS) {
  const directory = path.resolve(process.env.WEBOS_NATIVE_LIBS);
  for (const name of await fs.readdir(directory)) {
    if (!/\.so(?:\.[0-9]+)*$/.test(name)) continue;
    await copyLibrary(directory, name);
  }
}
const sdlName = 'libSDL2-2.0.so.0';
if (!(await fs.readdir(path.join(stage, 'lib'))).includes(sdlName)) {
  const runtime = await prepareWebosRuntime();
  await copyLibrary(path.join(runtime, 'lib'), sdlName);
}
await copyLibrary(hwDir, 'libsplendid_hwplayer.so');
await copyLibrary(hwDir, 'libsplendid_cinema.so');
await fs.cp(path.join(root, 'assets/licenses'), path.join(stage, 'licenses'), { recursive: true });
// Luma's and GlassHouse's licences and the Rust crate list (THIRD_PARTY_NOTICES.md links them).
await fs.cp(path.join(root, 'licenses'), path.join(stage, 'licenses'), { recursive: true });
await fs.writeFile(path.join(stage, 'appinfo.json'), `${JSON.stringify(manifest, null, 2)}\n`);
// The players are separate apps the root helper downloads on request: package the web player
// first, so the launcher carries its exact size and SHA-256 (and Splendid Player's, pinned).
const webPlayer = await packageWebPlayer();
const playerPin = await readPlayerPin(root);
if (!playerPin && process.env.GITHUB_REF_TYPE === 'tag')
  throw new Error('A release needs player/release.json: the Splendid Player release it offers.');
const tag = releaseTag(manifest.version);
const catalog = `${JSON.stringify(buildCatalog({ version: manifest.version, tag, webPlayer, playerPin }), null, 2)}\n`;
await fs.writeFile(path.join(stage, 'packages.json'), catalog);
await fs.writeFile(path.join(dist, 'packages.json'), catalog);
// Which build this is (a release, a dev build of main, or a local build), for LG Dev Manager and logs.
const build = buildInfo(manifest.version, tag);
await fs.writeFile(path.join(stage, 'build.json'), `${JSON.stringify(build, null, 2)}\n`);
console.log(`Build: ${build.channel} ${tag}`);
const state = path.join(out, 'cli-state');
await fs.mkdir(state, { recursive: true });
const result = spawnSync(
  process.execPath,
  [
    path.join(root, 'node_modules/@webos-tools/cli/bin/ares-package.js'),
    '--no-minify',
    '--outdir',
    dist,
    stage,
  ],
  { cwd: root, env: { ...process.env, APPDATA: state }, stdio: 'inherit', timeout: 120000 },
);
if (result.error) throw result.error;
if (result.status !== 0) process.exit(result.status ?? 1);
const filename = `${manifest.id}_${manifest.version}_arm.ipk`;
const packaged = normalizeAndVerifyPackage(await fs.readFile(path.join(dist, filename)), manifest);
await fs.writeFile(path.join(dist, filename), packaged);
const hash = createHash('sha256').update(packaged).digest('hex');
await fs.writeFile(
  path.join(dist, 'sha256sums'),
  `${hash}  ${filename}\n${webPlayer.sha256}  ${webPlayer.filename}\n`,
);
console.log(`Ready to install: dist/${filename}\nSHA-256: ${hash}`);
