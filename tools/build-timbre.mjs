#!/usr/bin/env node
// Builds the computed sounds (timbre/, Rust) to WebAssembly and puts them where the app fetches them:
// public/timbre/timbre.wasm. Needs the Rust toolchain with its WebAssembly target.
import { spawnSync } from 'node:child_process';
import { copyFileSync, mkdirSync } from 'node:fs';

const target = 'wasm32-unknown-unknown';
// eslint-disable-next-line sonarjs/no-os-command-from-path -- cargo is the developer's own toolchain, found on PATH
const result = spawnSync('cargo', ['build', '--release', '--locked', '--target', target], {
  cwd: 'timbre', // so that timbre/.cargo/config.toml applies
  stdio: 'inherit',
});
if (result.error) {
  console.error(`cargo not found – install Rust (https://rustup.rs) and run: rustup target add ${target}`);
  process.exit(2);
}
if (result.status !== 0) process.exit(result.status ?? 1);
mkdirSync('public/timbre', { recursive: true });
copyFileSync(`timbre/target/${target}/release/wumble_timbre.wasm`, 'public/timbre/timbre.wasm');
