// Gathers the licenses of the libraries that go into the Windows executable.
// Usage: node .github/licenses.mjs output-file
import { execFileSync } from 'node:child_process';
import { readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';

const cargo = (...a) => execFileSync('cargo', a, { encoding: 'utf8', maxBuffer: 1 << 28 });
const target = 'x86_64-pc-windows-msvc';
const used = new Set(
  cargo('tree', '--workspace', '--locked', '-e', 'normal', '--target', target, '--prefix', 'none', '-f', '{p}')
    .split('\n').map((l) => l.split(' ').slice(0, 2).join(' ')).filter(Boolean),
);
const packages = JSON.parse(cargo('metadata', '--locked', '--format-version', '1', '--filter-platform', target)).packages
  .filter((p) => p.source && used.has(`${p.name} v${p.version}`))
  .sort((a, b) => a.name.localeCompare(b.name));
if (packages.length < 10) throw new Error(`only ${packages.length} packages found`);

const texts = new Map();
let output = 'Libraries used by FanSentry\n\n';
for (const p of packages) {
  output += `${p.name} ${p.version} | ${p.license ?? 'see license file'} | ${p.repository ?? ''}\n`;
  const folder = dirname(p.manifest_path);
  for (const name of readdirSync(folder, { withFileTypes: true })) {
    if (!name.isFile() || !/^(licen[cs]e|copying|notice|copyright)/i.test(name.name)) continue;
    const text = readFileSync(join(folder, name.name), 'utf8').replace(/\r/g, '').trim();
    texts.set(text, [...(texts.get(text) ?? []), `${p.name} ${p.version}`]);
  }
}
for (const [text, owners] of texts) output += `\n${'='.repeat(72)}\n${owners.join(', ')}\n${'='.repeat(72)}\n\n${text}\n`;
writeFileSync(process.argv[2], output);
console.log(`${packages.length} libraries, ${texts.size} license texts`);
