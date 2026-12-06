// Pinned host toolchains. SDL-webOS is prepared separately by webos-runtime.mjs.
import { createHash } from 'node:crypto';
import { createReadStream } from 'node:fs';
import fs from 'node:fs/promises';
import path from 'node:path';
import { spawnSync } from 'node:child_process';

const root = path.resolve(import.meta.dirname, '..');
const parent = path.join(root, '.build/toolchain');
const sdk = path.join(parent, 'arm-webos-linux-gnueabi_sdk-buildroot');
// Each archive is pinned by its SHA-256 as well as its release, so a replaced asset is refused. The
// pins live in webos-sdk.json, which CI also uses to key its cache of the TV build.
const assets = JSON.parse(
  await fs.readFile(path.join(import.meta.dirname, 'webos-sdk.json'), 'utf8'),
);
const asset = assets[`${process.platform}-${process.arch}`];
if (!asset) throw new Error(`No pinned webOS SDK for ${process.platform}/${process.arch}.`);
const { url } = asset;
if (/[\s]/.test(sdk)) throw new Error('Extract the webOS SDK in a path without spaces.');
await fs.mkdir(parent, { recursive: true });

async function sha256(file) {
  const hash = createHash('sha256');
  for await (const chunk of createReadStream(file)) hash.update(chunk);
  return hash.digest('hex');
}

try {
  await fs.access(path.join(sdk, 'bin/arm-webos-linux-gnueabi-gcc'));
} catch {
  const archive = path.join(parent, path.basename(url));
  const downloaded = spawnSync(
    'curl',
    ['--fail', '--location', '--retry', '3', '--silent', '--show-error', '--output', archive, url],
    { stdio: 'inherit', timeout: 300000 },
  );
  if (downloaded.error) throw downloaded.error;
  if (downloaded.status !== 0) throw new Error('webOS SDK download failed.');
  const actual = await sha256(archive);
  if (actual !== asset.sha256) {
    await fs.rm(archive, { force: true });
    throw new Error(`webOS SDK checksum mismatch: expected ${asset.sha256}, got ${actual}.`);
  }
  const extracted = spawnSync(
    'tar',
    [url.endsWith('.bz2') ? '-xjf' : '-xzf', archive, '-C', parent],
    { stdio: 'inherit', timeout: 120000 },
  );
  if (extracted.error) throw extracted.error;
  if (extracted.status !== 0) throw new Error('webOS SDK extraction failed.');
}
const relocated = spawnSync('sh', [path.join(sdk, 'relocate-sdk.sh')], {
  stdio: 'inherit',
  timeout: 120000,
});
if (relocated.error) throw relocated.error;
if (relocated.status !== 0) throw new Error('webOS SDK relocation failed.');
console.log(`webOS SDK ready. Set WEBOS_NDK=${sdk}`);
