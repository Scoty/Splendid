// The players a Splendid release offers (packages.json inside the launcher's package). The root
// helper downloads only what this lists, from this repository's releases, and installs a file only
// when its size and SHA-256 match (helper/src/packages.rs).
import fs from 'node:fs/promises';
import path from 'node:path';

export const RELEASES = 'https://github.com/Scoty/Splendid/releases/download';
export const PLAYER_ID = 'uk.scoty.splendid.player';

const sha256 = /^[0-9a-f]{64}$/;
const version = /^\d+(\.\d+)*$/;
/** A release (`v0.1.0`) or a dev build of main (`dev-b123-0ac5e76`: run number and commit). */
export const RELEASE_TAG = /^(v\d+\.\d+\.\d+|dev-b\d{1,9}-[0-9a-f]{7,40})$/;

/** The GitHub release this build is published as: SPLENDID_RELEASE_TAG (a dev build), else v<version>. */
export function releaseTag(appVersion, env = process.env) {
  const tag = env.SPLENDID_RELEASE_TAG || `v${appVersion}`;
  if (!RELEASE_TAG.test(tag)) throw new Error(`Invalid release tag ${tag}`);
  return tag;
}

/** build.json in the package: which build this is, for tools such as LG Dev Manager and for logs. */
export function buildInfo(appVersion, tag, env = process.env) {
  const dev = /^dev-b(\d+)-([0-9a-f]+)$/.exec(tag);
  return {
    version: appVersion,
    tag,
    channel: dev ? 'dev' : env.GITHUB_REF_TYPE === 'tag' ? 'release' : 'local',
    ...(dev ? { build: Number(dev[1]) } : {}),
    ...(env.GITHUB_SHA ? { commit: env.GITHUB_SHA.slice(0, 7) } : dev ? { commit: dev[2] } : {}),
  };
}

/** player/release.json: the published Splendid Player release this launcher offers, or null. */
export async function readPlayerPin(root) {
  let text;
  try {
    text = await fs.readFile(path.join(root, 'player/release.json'), 'utf8');
  } catch (error) {
    if (error.code === 'ENOENT') return null;
    throw error;
  }
  const pin = JSON.parse(text);
  if (
    !version.test(pin.version) ||
    pin.tag !== `player-v${pin.version}` ||
    pin.file !== `${PLAYER_ID}_${pin.version}_arm.ipk` ||
    !sha256.test(pin.sha256) ||
    !Number.isSafeInteger(pin.size) ||
    pin.size <= 0
  )
    throw new Error('player/release.json does not describe a Splendid Player release.');
  return pin;
}

/** The catalog: Splendid Player from its own release, the web player from this release. */
export function buildCatalog({
  version: appVersion,
  tag = `v${appVersion}`,
  webPlayer,
  playerPin,
}) {
  if (!version.test(appVersion)) throw new Error(`Invalid app version ${appVersion}`);
  if (!RELEASE_TAG.test(tag)) throw new Error(`Invalid release tag ${tag}`);
  if (!sha256.test(webPlayer.sha256) || !(webPlayer.size > 0))
    throw new Error('Invalid web player package.');
  const packages = [];
  if (playerPin)
    packages.push({
      id: PLAYER_ID,
      title: 'Splendid Player',
      version: playerPin.version,
      url: `${RELEASES}/${playerPin.tag}/${playerPin.file}`,
      sha256: playerPin.sha256,
      size: playerPin.size,
    });
  packages.push({
    id: webPlayer.id,
    title: 'Web player',
    version: webPlayer.version,
    url: `${RELEASES}/${tag}/${webPlayer.filename}`,
    sha256: webPlayer.sha256,
    size: webPlayer.size,
  });
  return { packages };
}
