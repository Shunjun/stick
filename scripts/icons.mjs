import { execFileSync } from 'node:child_process';
import { cpSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

const cli = fileURLToPath(import.meta.resolve('@tauri-apps/cli/tauri.js'));
const source = fileURLToPath(new URL('../docs/brand/stick-rounded.png', import.meta.url));
const output = fileURLToPath(new URL('../src-tauri/icons/', import.meta.url));
const png = readFileSync(source, 'base64');
const work = mkdtempSync(join(tmpdir(), 'stick-icons-'));

function generate(input, destination, ...args) {
  execFileSync(process.execPath, [cli, 'icon', input, '-o', destination, ...args], { stdio: 'pipe' });
}

// The red tile in the 1254px artwork is centered at (623, 629). Extend its
// edge colors under the system mask, keeping the original folds and shadows.
function launcher(name, size) {
  const dir = join(work, name);
  const svg = join(work, name + '.svg');
  const x = 623 - size / 2;
  const y = 629 - size / 2;
  writeFileSync(svg, `<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink"
    width="1024" height="1024" viewBox="${x} ${y} ${size} ${size}">
    <linearGradient id="edge" gradientUnits="userSpaceOnUse" x2="0" y1="129" y2="1129">
      <stop stop-color="#f7555b"/>
      <stop offset=".5" stop-color="#d12c45"/>
      <stop offset="1" stop-color="#b91339"/>
    </linearGradient>
    <rect x="${x}" y="${y}" width="${size}" height="${size}" fill="url(#edge)"/>
    <image width="1254" height="1254" xlink:href="data:image/png;base64,${png}"/>
  </svg>`);
  generate(svg, dir, '--png', '1024');
  return join(dir, '1024x1024.png');
}

// Tauri emits the same ICNS entries in random order. Keep each legacy mask
// with its image so repeated exports don't change the tracked binary.
function orderMacIcons(path) {
  const data = readFileSync(path);
  const entries = [];
  for (let start = 8; start < data.length;) {
    const end = start + data.readUInt32BE(start + 4);
    if (end < start + 8 || end > data.length) throw Error('Invalid ICNS entry');
    entries.push(data.subarray(start, end));
    start = end;
  }
  const types = ['il32', 'l8mk', 'is32', 's8mk', 'ic07', 'ic08', 'ic09', 'ic10', 'ic11', 'ic12', 'ic13', 'ic14'];
  const rank = entry => types.indexOf(entry.toString('ascii', 0, 4));
  if (entries.some(entry => rank(entry) < 0)) return;
  entries.sort((a, b) => rank(a) - rank(b));
  writeFileSync(path, Buffer.concat([data.subarray(0, 8), ...entries]));
}

try {
  const manifest = join(work, 'icons.json');
  // Android displays the central 72 dp of a 108 dp adaptive icon layer.
  writeFileSync(manifest, JSON.stringify({
    default: source, android_fg: launcher('android', 1500), bg_color: '#d12c45',
  }));
  const icons = join(work, 'icons');
  generate(manifest, icons);
  orderMacIcons(join(icons, 'icon.icns'));
  const apple = join(work, 'apple');
  generate(launcher('ios', 1000), apple);
  cpSync(join(apple, 'ios'), join(icons, 'ios'), { recursive: true });
  cpSync(icons, output, { recursive: true });
  console.log('Updated application icons in src-tauri/icons');
} finally {
  rmSync(work, { recursive: true, force: true });
}
