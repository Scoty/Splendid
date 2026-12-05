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
