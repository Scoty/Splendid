import assert from 'node:assert/strict';
import fs from 'node:fs/promises';
import test from 'node:test';
import { isVectorGeometry } from '../tools/ipk.mjs';

/** A LUMAVEC2 file of `levels` ([scale, vertex count]), coarsest first. */
function mesh(levels, { magic = 'LUMAVEC2', width = 24, height = 24 } = {}) {
  const vertices = levels.reduce((sum, [, count]) => sum + count, 0);
  const data = Buffer.alloc(20 + levels.length * 8 + vertices * 36);
  data.write(magic, 0, 'latin1');
  data.writeFloatLE(width, 8);
  data.writeFloatLE(height, 12);
  data.writeUInt32LE(levels.length, 16);
  levels.forEach(([scale, count], index) => {
    data.writeFloatLE(scale, 20 + index * 8);
    data.writeUInt32LE(count, 24 + index * 8);
  });
  return data;
}

test('packaged icon meshes are whole LUMAVEC2 files with their detail levels', () => {
  assert.ok(isVectorGeometry(mesh([[1.5, 3]])));
  assert.ok(
    isVectorGeometry(
      mesh([
        [1.5, 3],
        [11, 6],
      ]),
    ),
  );
  const good = mesh([
    [1.5, 3],
    [11, 6],
  ]);
  for (const [name, data] of [
    ['old format', mesh([[1.5, 3]], { magic: 'LUMAVEC1' })],
    ['short', good.subarray(0, 19)],
    ['truncated', good.subarray(0, good.length - 1)],
    ['trailing', Buffer.concat([good, Buffer.alloc(1)])],
    ['no levels', mesh([])],
    ['too many levels', mesh(Array.from({ length: 9 }, (_, i) => [i + 1, 3]))],
    [
      'finest first',
      mesh([
        [11, 3],
        [1.5, 3],
      ]),
    ],
    [
      'equal scales',
      mesh([
        [2, 3],
        [2, 3],
      ]),
    ],
    ['zero scale', mesh([[0, 3]])],
    ['no scale', mesh([[Number.NaN, 3]])],
    ['no vertices', mesh([[1.5, 0]])],
    ['not triangles', mesh([[1.5, 4]])],
    ['no width', mesh([[1.5, 3]], { width: 0 })],
    ['no height', mesh([[1.5, 3]], { height: Number.NaN })],
  ])
    assert.equal(isVectorGeometry(data), false, name);
});

test('generated icon meshes, when present, are all LUMAVEC2', async (t) => {
  const out = new URL('../.build/assets/', import.meta.url);
  let manifest;
  try {
    manifest = JSON.parse(await fs.readFile(new URL('vector-artwork.json', out), 'utf8'));
  } catch {
    t.skip('no generated assets (pnpm assets:vector)');
    return;
  }
  assert.ok(manifest.assets.length > 0);
  for (const name of manifest.assets)
    assert.ok(isVectorGeometry(await fs.readFile(new URL(name, out))), name);
});
