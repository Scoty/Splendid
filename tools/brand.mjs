// Renders Splendid's own artwork (assets/brand/*.svg, original, MIT) into every place an app
// icon or splash is needed: the launcher, the web player, Aerials and Splendid Player.
// Run after changing the artwork: `node tools/brand.mjs`. The outputs are committed.
import fs from 'node:fs/promises';
import path from 'node:path';
import sharp from 'sharp';

const root = path.resolve(import.meta.dirname, '..');
const brand = (name) => path.join(root, 'assets/brand', `${name}.svg`);
// The night tile's darkest colour (assets/brand/*.svg): splash background and opaque icon corners.
// Splendid Player's appinfo.json iconColor (player/patches/0001) uses it too.
const night = '#0a1114';

async function png(svg, size, out, background) {
  await fs.mkdir(path.dirname(out), { recursive: true });
  let image = sharp(svg, { density: Math.max(72, (72 * size) / 128) * 2 }).resize(size, size);
  if (background) image = image.flatten({ background });
  await image.png({ compressionLevel: 9 }).toFile(out);
}

// A 1920x1080 splash: the mark centred on the night tile colour, with a soft glow in the
// middle of the Citrus accent (#ffe94a to #3fd3ff, the launcher's default accent).
async function splash(svg, out) {
  const glow = Buffer.from(
    `<svg xmlns="http://www.w3.org/2000/svg" width="1920" height="1080">
      <defs><radialGradient id="g" cx="960" cy="540" r="520" gradientUnits="userSpaceOnUse">
        <stop stop-color="#9fdea4" stop-opacity=".2"/><stop offset="1" stop-color="#9fdea4" stop-opacity="0"/>
      </radialGradient></defs>
      <rect width="1920" height="1080" fill="${night}"/><rect width="1920" height="1080" fill="url(#g)"/>
    </svg>`,
  );
  const mark = await sharp(svg, { density: 432 }).resize(256, 256).png().toBuffer();
  await fs.mkdir(path.dirname(out), { recursive: true });
  await sharp(glow)
    .composite([{ input: mark, left: 832, top: 412 }])
    .png({ compressionLevel: 9 })
    .toFile(out);
}

// The launcher's tile comes from assets/app-icon.svg (tools/assets.mjs renders it).
await fs.copyFile(brand('splendid'), path.join(root, 'assets/app-icon.svg'));
await fs.copyFile(brand('splendid'), path.join(root, 'assets/mark.svg'));

// The Homebrew Channel listing shows this one (tools/repository.mjs links it from main).
await png(brand('splendid'), 130, path.join(root, 'assets/app-icon-large.png'));
await png(brand('player'), 80, path.join(root, 'extras/player/app/icon.png'));
await png(brand('aerials'), 80, path.join(root, 'extras/aerials/icon.png'));
await png(brand('aerials'), 130, path.join(root, 'extras/aerials/largeIcon.png'));

// Splendid Player (player/branding replaces JellyRust's artwork, which its trademark notice
// reserves). Same file names and sizes as upstream's pkg/.
const out = path.join(root, 'player/branding');
for (const [file, size] of [
  ['icon.png', 80],
  ['icon160.png', 160],
  ['icon320.png', 320],
  ['icon400.png', 400],
  ['largeIcon.png', 130],
]) {
  // Upstream's icons are opaque RGB: flatten on the tile colour.
  await png(brand('player'), size, path.join(out, file), night);
}
for (const flavour of ['dev', 'nightly']) {
  await png(brand('player'), 80, path.join(out, flavour, 'icon.png'), night);
  await png(brand('player'), 130, path.join(out, flavour, 'largeIcon.png'), night);
}
await splash(brand('player'), path.join(out, 'splash.png'));
console.log('brand artwork written');
