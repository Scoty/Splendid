// The notes of a Splendid release (v0.1.0): that version's CHANGELOG.md section, then how to
// install it. The release job publishes them, and release-notes.yml writes them again into every
// release when CHANGELOG.md changes on main, as Arteria, WiFi Insight and LG Dev Manager do.
//   node tools/release-notes.mjs <tag> [previous tag]  > notes.md
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { pathToFileURL } from 'node:url';

const REPOSITORY = 'https://github.com/Scoty/Splendid';
const TAG = /^v(\d+\.\d+\.\d+)$/;

/** The text under "## <version>" in a changelog, up to the next "## ", without blank ends. */
export function changelogSection(changelog, version) {
  const heading = new RegExp(`^## ${version.replaceAll('.', '\\.')}(?=\\s|$).*$`, 'm');
  const start = changelog.search(heading);
  if (start < 0) throw new Error(`CHANGELOG.md has no "## ${version}" section`);
  const rest = changelog.slice(start).split('\n').slice(1).join('\n');
  const next = rest.search(/^## /m);
  return (next < 0 ? rest : rest.slice(0, next)).trim();
}

/** The notes for `tag`: its changelog section, the ways to install it and the full changes. */
export function releaseNotes({ changelog, tag, previous, playerPin }) {
  const match = TAG.exec(tag);
  if (!match) throw new Error(`Not a release tag: ${tag}`);
  const version = match[1];
  const download = `${REPOSITORY}/releases/download/${tag}`;
  const player = playerPin
    ? `[Splendid Player ${playerPin.version}](${REPOSITORY}/releases/tag/${playerPin.tag})`
    : 'Splendid Player';
  const lines = [
    changelogSection(changelog, version),
    '',
    '## Install',
    '',
    `- **Homebrew Channel:** add \`${download}/repo.json\` in Homebrew Channel › Settings › Repositories, then install **Splendid**. To follow every release instead, add \`${REPOSITORY}/releases/latest/download/repo.json\`.`,
    '- **LG Dev Manager:** its [Splendid page](https://github.com/Scoty/lg-dev-manager) installs this release.',
    `- **By hand:** install \`uk.scoty.splendid_${version}_arm.ipk\` below with LG Dev Manager, webOS Dev Manager or \`ares-install\`.`,
    `- **Players:** on a rooted TV, Splendid downloads ${player} and the web player when you want them, checked against the sizes and SHA-256 sums it ships with. Without root, install the web player (\`uk.scoty.splendid.webplayer\`, below) and Splendid Player from its own release.`,
    '- **As Home:** Settings › System › Splendid as Home (root and webOS 10 or newer).',
    `- **Server:** \`ghcr.io/scoty/splendid-server\`, see [docs/REMOTE.md](${REPOSITORY}/blob/${tag}/docs/REMOTE.md).`,
  ];
  if (previous) lines.push('', `**Full changes:** ${REPOSITORY}/compare/${previous}...${tag}`);
  return `${lines.join('\n')}\n`;
}

/** player/release.json as `tag` has it (else as the working tree has it), or null. */
function playerPinAt(root, tag) {
  let text;
  try {
    text = execFileSync('git', ['show', `${tag}:player/release.json`], {
      cwd: root,
      encoding: 'utf8',
      stdio: ['ignore', 'pipe', 'ignore'],
    });
  } catch {
    try {
      text = fs.readFileSync(path.join(root, 'player/release.json'), 'utf8');
    } catch {
      return null;
    }
  }
  return JSON.parse(text);
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? '').href) {
  const [tag, previous] = process.argv.slice(2);
  if (!tag) throw new Error('usage: release-notes.mjs <tag> [previous tag]');
  const root = path.resolve(import.meta.dirname, '..');
  const changelog = fs.readFileSync(path.join(root, 'CHANGELOG.md'), 'utf8');
  process.stdout.write(
    releaseNotes({ changelog, tag, previous, playerPin: playerPinAt(root, tag) }),
  );
}
