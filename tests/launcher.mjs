import path from 'node:path';

// The launcher build the smoke tests run: the dev build by default, or SPLENDID_SMOKE_PROFILE.
// CI uses "smoke" (Cargo.toml): optimised, with the debug assertions their preview switches need.
export const profile = process.env.SPLENDID_SMOKE_PROFILE || 'dev';

// smoke-parallel.sh builds once before starting the scripts: parallel cargo runs would only wait
// on each other's locks.
export const prebuilt = Boolean(process.env.SPLENDID_SMOKE_PREBUILT);

export const buildArgs = (...extra) => [
  'build',
  '--locked',
  '--package',
  'splendid',
  '--profile',
  profile,
  ...extra,
];

export const launcher = (root) =>
  path.resolve(
    root,
    process.env.CARGO_TARGET_DIR ?? 'target',
    profile === 'dev' ? 'debug' : profile,
    'splendid',
  );

// Settings' first list, top to bottom (SECTION_ORDER in src/state.rs). The smoke scripts walk to
// a section by its name, so a change of order is made here once.
const sections = [
  'Home screen',
  'Wallpaper',
  'Appearance',
  'Stacks',
  'Inputs',
  'Smart Home',
  'TV',
  'System',
];

/** The remote keys that open a section of Settings, from any page. */
export const openSection = (name) => {
  const at = sections.indexOf(name);
  if (at < 0) throw new Error(`Settings has no section named ${name}`);
  return `settings${',down'.repeat(at + 1)},enter`;
};
