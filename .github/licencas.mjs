// Junta as licenças das bibliotecas que entram no executável do Windows.
// Uso: node .github/licencas.mjs arquivo-de-saida
import { execFileSync } from 'node:child_process';
import { readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';

const cargo = (...a) => execFileSync('cargo', a, { encoding: 'utf8', maxBuffer: 1 << 28 });
const alvo = 'x86_64-pc-windows-msvc';
const usados = new Set(
  cargo('tree', '--workspace', '--locked', '-e', 'normal', '--target', alvo, '--prefix', 'none', '-f', '{p}')
    .split('\n').map((l) => l.split(' ').slice(0, 2).join(' ')).filter(Boolean),
);
const pacotes = JSON.parse(cargo('metadata', '--locked', '--format-version', '1', '--filter-platform', alvo)).packages
  .filter((p) => p.source && usados.has(`${p.name} v${p.version}`))
  .sort((a, b) => a.name.localeCompare(b.name));
if (pacotes.length < 10) throw new Error(`só ${pacotes.length} pacotes encontrados`);

const textos = new Map();
let saida = 'Bibliotecas usadas pelo FanSentry\n\n';
for (const p of pacotes) {
  saida += `${p.name} ${p.version} | ${p.license ?? 'ver arquivo de licença'} | ${p.repository ?? ''}\n`;
  const pasta = dirname(p.manifest_path);
  for (const nome of readdirSync(pasta, { withFileTypes: true })) {
    if (!nome.isFile() || !/^(licen[cs]e|copying|notice|copyright)/i.test(nome.name)) continue;
    const texto = readFileSync(join(pasta, nome.name), 'utf8').replace(/\r/g, '').trim();
    textos.set(texto, [...(textos.get(texto) ?? []), `${p.name} ${p.version}`]);
  }
}
for (const [texto, donos] of textos) saida += `\n${'='.repeat(72)}\n${donos.join(', ')}\n${'='.repeat(72)}\n\n${texto}\n`;
writeFileSync(process.argv[2], saida);
console.log(`${pacotes.length} bibliotecas, ${textos.size} textos de licença`);
