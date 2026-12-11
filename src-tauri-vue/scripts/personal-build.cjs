const { spawnSync } = require('node:child_process');
const { existsSync } = require('node:fs');
const path = require('node:path');

const [command, ...args] = process.argv.slice(2);
if (!['tauri', 'cargo', 'vite-dev', 'vite-build', 'vite-preview'].includes(command)) {
  throw new Error('Unsupported personal build command.');
}
const executable = command === 'cargo' ? 'cargo' : process.execPath;
let nativeArgs = args;
if (command === 'tauri') {
  nativeArgs = [require.resolve('@tauri-apps/cli/tauri.js'), ...args];
} else if (command.startsWith('vite-')) {
  const vite = path.join(path.dirname(require.resolve('vite/package.json')), 'bin', 'vite.js');
  nativeArgs = [vite, command.slice(5), ...args];
}
const customDriver = (process.env.DANHUANG_BUILD_DRIVER || '').trim();
const result = process.platform === 'win32' && customDriver && existsSync(customDriver)
  ? require(customDriver)('DanhuangProduct', path.resolve(__dirname, '..'), command, executable, nativeArgs)
  : spawnSync(executable, nativeArgs, { stdio: 'inherit' });
if (result.error) throw result.error;
process.exitCode = result.status ?? 1;
