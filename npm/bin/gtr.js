#!/usr/bin/env node
// Starts the native gtr binary packed next to this file. It downloads nothing.
'use strict';
const { spawnSync } = require('child_process');
const path = require('path');

const names = { 'linux-x64': 'gtr-linux-x64', 'win32-x64': 'gtr-win32-x64.exe' };
const name = names[`${process.platform}-${process.arch}`];
if (!name) {
  console.error(`gtr: no binary for ${process.platform}-${process.arch}; build with cargo`);
  process.exit(1);
}
const r = spawnSync(path.join(__dirname, name), process.argv.slice(2), { stdio: 'inherit' });
if (r.error) {
  console.error(`gtr: ${r.error.message}`);
  process.exit(1);
}
process.exit(r.status === null ? 1 : r.status);
