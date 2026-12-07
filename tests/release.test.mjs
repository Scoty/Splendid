import assert from 'node:assert/strict';
import fs from 'node:fs/promises';
import path from 'node:path';
import { spawnSync } from 'node:child_process';
import test from 'node:test';
import { syncVersions } from '../tools/sync-version.mjs';
import { isReleaseMerge, isVersionIncrease } from '../tools/release-gate.mjs';
import { buildCatalog, buildInfo, readPlayerPin, releaseTag } from '../tools/catalog.mjs';
import { changelogSection, releaseNotes } from '../tools/release-notes.mjs';

const root = path.resolve(import.meta.dirname, '..');
const metadata = ['appinfo.json', 'Cargo.toml', 'Cargo.lock', 'README.md'];

async function fixture(t, version = '2.0.4') {
  const scratch = path.join(root, '.build');
  await fs.mkdir(scratch, { recursive: true });
  const directory = await fs.mkdtemp(path.join(scratch, 'release-test-'));
  t.after(() => fs.rm(directory, { recursive: true, force: true }));
  const project = JSON.parse(await fs.readFile(path.join(root, 'package.json'), 'utf8'));
  project.version = '1.2.3';
  await fs.writeFile(path.join(directory, 'package.json'), JSON.stringify(project));
  await Promise.all(
    metadata.map((filename) =>
      fs.copyFile(path.join(root, filename), path.join(directory, filename)),
    ),
  );
  await syncVersions(directory);
  project.version = version;
  await fs.writeFile(path.join(directory, 'package.json'), JSON.stringify(project));
  return directory;
}

const readMetadata = (directory) =>
  Promise.all(metadata.map((filename) => fs.readFile(path.join(directory, filename), 'utf8')));

test('version sync changes only release versions and is idempotent', async (t) => {
  const directory = await fixture(t, '3.1.0');
  const before = await readMetadata(directory);
  await assert.rejects(syncVersions(directory, { check: true }), /out of sync/);
  assert.deepEqual(await readMetadata(directory), before, 'check mode must not write files');

  assert.deepEqual((await syncVersions(directory)).changed, metadata);
  const after = await readMetadata(directory);
  const previous = JSON.parse(before[0]).version;
  assert.equal(JSON.parse(after[0]).version, '3.1.0');
  assert.equal(after[0], before[0].replace(`"version": "${previous}"`, '"version": "3.1.0"'));
  assert.equal(after[1], before[1].replace(`version = "${previous}"`, 'version = "3.1.0"'));
  assert.equal(
    after[2],
    before[2].replace(
      `name = "splendid"\nversion = "${previous}"`,
      'name = "splendid"\nversion = "3.1.0"',
    ),
    'dependency versions and helper crates must be preserved',
  );
  assert.equal(
    after[3],
    before[3].replaceAll(
      `uk.scoty.splendid_${previous}_arm.ipk`,
      'uk.scoty.splendid_3.1.0_arm.ipk',
    ),
  );
  assert.deepEqual((await syncVersions(directory, { check: true })).changed, []);
  assert.deepEqual((await syncVersions(directory)).changed, []);
});

test('invalid release versions and missing packages fail before writing metadata', async (t) => {
  for (const version of ['3.0.0-beta.1', '3.0', '03.0.0']) {
    const directory = await fixture(t, version);
    const before = await readMetadata(directory);
    await assert.rejects(syncVersions(directory), /numeric major.minor.patch/);
    assert.deepEqual(await readMetadata(directory), before);
  }
  const directory = await fixture(t);
  const lockfile = path.join(directory, 'Cargo.lock');
  await fs.writeFile(
    lockfile,
    (await fs.readFile(lockfile, 'utf8')).replace('name = "splendid"', 'name = "other"'),
  );
  const before = await readMetadata(directory);
  await assert.rejects(syncVersions(directory), /one splendid package in Cargo.lock/);
  assert.deepEqual(await readMetadata(directory), before);
});

test('the real release command combines changesets and synchronizes every file', async (t) => {
  const directory = await fixture(t, '1.2.3');
  await syncVersions(directory);
  await fs.mkdir(path.join(directory, 'tools'));
  await fs.mkdir(path.join(directory, '.changeset'));
  for (const filename of [
    'tools/sync-version.mjs',
    '.changeset/config.json',
    'pnpm-workspace.yaml',
    '.oxfmtrc.json',
  ]) {
    await fs.copyFile(path.join(root, filename), path.join(directory, filename));
  }
  await fs.symlink(path.join(root, 'node_modules'), path.join(directory, 'node_modules'), 'dir');
  await fs.writeFile(
    path.join(directory, '.changeset/fix.md'),
    '---\n"splendid": patch\n---\n\nFix release behavior.\n',
  );
  await fs.writeFile(
    path.join(directory, '.changeset/feature.md'),
    '---\n"splendid": minor\n---\n\nAdd a release feature.\n',
  );
  const result = spawnSync('pnpm', ['version:release'], {
    cwd: directory,
    encoding: 'utf8',
    timeout: 30000,
    env: { ...process.env, CI: 'true' },
  });
  assert.equal(result.status, 0, `${result.stdout}\n${result.stderr}`);
  assert.equal((await syncVersions(directory, { check: true })).version, '1.3.0');
  const changelog = await fs.readFile(path.join(directory, 'CHANGELOG.md'), 'utf8');
  assert.match(changelog, /1\.3\.0/);
  assert.match(changelog, /Fix release behavior/);
  assert.match(changelog, /Add a release feature/);
  assert.deepEqual(await fs.readdir(path.join(directory, '.changeset')), ['config.json']);
});

function gateFixture({ pull = {}, previous = '2.0.3', current = '2.0.4', event = {} } = {}) {
  const context = {
    eventName: 'push',
    ref: 'refs/heads/main',
    repo: { owner: 'Scoty', repo: 'Splendid' },
    sha: 'merged-commit',
    payload: { before: 'previous-commit', forced: false, deleted: false },
    ...event,
  };
  const releasePull = {
    merged_at: '2026-10-23T12:00:00Z',
    merge_commit_sha: context.sha,
    base: { ref: 'main', repo: { full_name: 'Scoty/Splendid' } },
    head: { ref: 'changeset-release/main', repo: { full_name: 'Scoty/Splendid' } },
    ...pull,
  };
  const reads = [];
  const github = {
    paginate: async (_method, parameters) => {
      assert.equal(parameters.commit_sha, context.sha);
      return [releasePull];
    },
    rest: {
      repos: {
        listPullRequestsAssociatedWithCommit() {},
        async getContent({ ref, path: filename }) {
          assert.equal(filename, 'package.json');
          reads.push(ref);
          const version = ref === context.sha ? current : previous;
          return {
            data: {
              encoding: 'base64',
              content: Buffer.from(JSON.stringify({ version })).toString('base64'),
            },
          };
        },
      },
    },
  };
  return { github, context, reads };
}

test('a merged same-repository version PR with an increased version can publish', async () => {
  const fixture = gateFixture();
  assert.equal(await isReleaseMerge(fixture), true);
  assert.deepEqual(fixture.reads, ['previous-commit', 'merged-commit']);
});

test('ordinary merges, unmerged PRs, forks and manual runs cannot publish', async (t) => {
  const cases = [
    ['feature PR', { pull: { head: { ref: 'feature', repo: { full_name: 'Scoty/Splendid' } } } }],
    ['unmerged version PR', { pull: { merged_at: null } }],
    ['different merge commit', { pull: { merge_commit_sha: 'other-commit' } }],
    [
      'fork version branch',
      { pull: { head: { ref: 'changeset-release/main', repo: { full_name: 'other/Splendid' } } } },
    ],
    ['deleted head repository', { pull: { head: { ref: 'changeset-release/main', repo: null } } }],
    [
      'different base',
      { pull: { base: { ref: 'develop', repo: { full_name: 'Scoty/Splendid' } } } },
    ],
    ['manual CI run', { event: { eventName: 'workflow_dispatch' } }],
    ['PR checks', { event: { eventName: 'pull_request' } }],
    ['other branch', { event: { ref: 'refs/heads/changeset-release/main' } }],
    ['force push', { event: { payload: { before: 'previous-commit', forced: true } } }],
    [
      'initial push',
      { event: { payload: { before: '0000000000000000000000000000000000000000' } } },
    ],
  ];
  for (const [name, options] of cases) {
    await t.test(name, async () => {
      const fixture = gateFixture(options);
      assert.equal(await isReleaseMerge(fixture), false);
      assert.deepEqual(fixture.reads, []);
    });
  }
});

test('publishing requires a numeric version increase', async () => {
  for (const current of ['2.0.3', '2.0.2', '1.99.99']) {
    assert.equal(await isReleaseMerge(gateFixture({ current })), false);
  }
  for (const [previous, current] of [
    ['2.0.3', '2.0.4'],
    ['2.9.9', '2.10.0'],
    ['2.99.99', '3.0.0'],
  ]) {
    assert.equal(isVersionIncrease(previous, current), true);
  }
  await assert.rejects(
    isReleaseMerge(gateFixture({ current: '3.0.0-beta.1' })),
    /Invalid numeric release version/,
  );
});

test('missing PRs and failed GitHub lookups never permit publication', async () => {
  const fixture = gateFixture();
  fixture.github.paginate = async () => [];
  assert.equal(await isReleaseMerge(fixture), false);
  assert.deepEqual(fixture.reads, []);
  fixture.github.paginate = async () => {
    throw new Error('GitHub unavailable');
  };
  await assert.rejects(isReleaseMerge(fixture), /GitHub unavailable/);
});

test("the player catalog lists only files of this repository's releases", async (t) => {
  const webPlayer = {
    id: 'uk.scoty.splendid.webplayer',
    version: '0.1.0',
    filename: 'uk.scoty.splendid.webplayer_0.1.0_all.ipk',
    sha256: 'a'.repeat(64),
    size: 1234,
  };
  const pin = {
    tag: 'player-v0.12.0',
    version: '0.12.0',
    file: 'uk.scoty.splendid.player_0.12.0_arm.ipk',
    sha256: 'b'.repeat(64),
    size: 99,
  };
  const { packages } = buildCatalog({ version: '0.1.0', webPlayer, playerPin: pin });
  assert.deepEqual(
    packages.map((p) => [p.id, p.url, p.size]),
    [
      [
        'uk.scoty.splendid.player',
        'https://github.com/Scoty/Splendid/releases/download/player-v0.12.0/uk.scoty.splendid.player_0.12.0_arm.ipk',
        99,
      ],
      [
        'uk.scoty.splendid.webplayer',
        'https://github.com/Scoty/Splendid/releases/download/v0.1.0/uk.scoty.splendid.webplayer_0.1.0_all.ipk',
        1234,
      ],
    ],
  );
  assert.equal(buildCatalog({ version: '0.1.0', webPlayer, playerPin: null }).packages.length, 1);
  assert.throws(() => buildCatalog({ version: '0.1.0', webPlayer: { ...webPlayer, sha256: 'x' } }));

  const directory = await fs.mkdtemp(path.join(root, '.build', 'pin-test-'));
  t.after(() => fs.rm(directory, { recursive: true, force: true }));
  assert.equal(await readPlayerPin(directory), null);
  await fs.mkdir(path.join(directory, 'player'));
  const write = (value) =>
    fs.writeFile(path.join(directory, 'player/release.json'), JSON.stringify(value));
  await write(pin);
  assert.deepEqual(await readPlayerPin(directory), pin);
  for (const bad of [
    { ...pin, tag: 'v0.12.0' },
    { ...pin, file: '../evil.ipk' },
    { ...pin, sha256: 'B'.repeat(63) },
    { ...pin, size: 0 },
  ]) {
    await write(bad);
    await assert.rejects(readPlayerPin(directory), /does not describe/);
  }
});

test('a dev build names its own release in the catalog and build.json', () => {
  const webPlayer = {
    id: 'uk.scoty.splendid.webplayer',
    version: '0.1.0',
    filename: 'uk.scoty.splendid.webplayer_0.1.0_all.ipk',
    sha256: 'a'.repeat(64),
    size: 1234,
  };
  assert.equal(releaseTag('0.1.0', {}), 'v0.1.0');
  const tag = releaseTag('0.1.0', { SPLENDID_RELEASE_TAG: 'dev-b42-0ac5e76' });
  assert.equal(tag, 'dev-b42-0ac5e76');
  assert.throws(() => releaseTag('0.1.0', { SPLENDID_RELEASE_TAG: 'dev-b42-../x' }));
  assert.throws(() => releaseTag('0.1.0', { SPLENDID_RELEASE_TAG: 'player-v0.12.0' }));
  const { packages } = buildCatalog({ version: '0.1.0', tag, webPlayer, playerPin: null });
  assert.equal(
    packages[0].url,
    'https://github.com/Scoty/Splendid/releases/download/dev-b42-0ac5e76/uk.scoty.splendid.webplayer_0.1.0_all.ipk',
  );
  assert.deepEqual(buildInfo('0.1.0', tag, {}), {
    version: '0.1.0',
    tag,
    channel: 'dev',
    build: 42,
    commit: '0ac5e76',
  });
  assert.deepEqual(
    buildInfo('0.1.0', 'v0.1.0', { GITHUB_REF_TYPE: 'tag', GITHUB_SHA: 'f'.repeat(40) }),
    {
      version: '0.1.0',
      tag: 'v0.1.0',
      channel: 'release',
      commit: 'fffffff',
    },
  );
  assert.equal(buildInfo('0.1.0', 'v0.1.0', {}).channel, 'local');
});

test("a release's notes are its changelog section and how to install it", () => {
  const changelog = [
    '# splendid',
    '',
    '## 0.2.0',
    '',
    '- Newer.',
    '',
    '## 0.1.0-rc.1',
    '',
    '- Candidate.',
    '',
    '## 0.1.0',
    '',
    'First release.',
    '',
    '### Home',
    '',
    '- A row.',
    '',
  ].join('\n');
  assert.equal(changelogSection(changelog, '0.1.0'), 'First release.\n\n### Home\n\n- A row.');
  assert.equal(changelogSection(changelog, '0.2.0'), '- Newer.');
  assert.throws(() => changelogSection(changelog, '0.3.0'), /no "## 0.3.0" section/);
  const playerPin = { tag: 'player-v0.12.0', version: '0.12.0' };
  const notes = releaseNotes({ changelog, tag: 'v0.1.0', previous: 'v0.0.9', playerPin });
  assert.ok(notes.startsWith('First release.\n\n### Home\n\n- A row.\n\n## Install\n'));
  assert.ok(notes.includes('releases/download/v0.1.0/repo.json'));
  assert.ok(notes.includes('releases/latest/download/repo.json'));
  assert.ok(notes.includes('`uk.scoty.splendid_0.1.0_arm.ipk`'));
  assert.ok(
    notes.includes(
      '[Splendid Player 0.12.0](https://github.com/Scoty/Splendid/releases/tag/player-v0.12.0)',
    ),
  );
  assert.ok(notes.endsWith('compare/v0.0.9...v0.1.0\n'));
  assert.ok(!releaseNotes({ changelog, tag: 'v0.2.0' }).includes('compare/'));
  assert.throws(() => releaseNotes({ changelog, tag: 'dev-b1-0ac5e76' }), /Not a release tag/);
});
