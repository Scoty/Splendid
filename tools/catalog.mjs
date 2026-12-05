// The players a Splendid release offers (packages.json inside the launcher's package). The root
// helper downloads only what this lists, from this repository's releases, and installs a file only
// when its size and SHA-256 match (helper/src/packages.rs).
import fs from 'node:fs/promises';
import path from 'node:path';

export const RELEASES = 'https://github.com/Scoty/Splendid/releases/download';
export const PLAYER_ID = 'uk.scoty.splendid.player';

const sha256 = /^[0-9a-f]{64}$/;
const version = /^\d+(\.\d+)*$/;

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
export function buildCatalog({ version: appVersion, webPlayer, playerPin }) {
  if (!version.test(appVersion)) throw new Error(`Invalid app version ${appVersion}`);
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
    url: `${RELEASES}/v${appVersion}/${webPlayer.filename}`,
    sha256: webPlayer.sha256,
    size: webPlayer.size,
  });
  return { packages };
}
