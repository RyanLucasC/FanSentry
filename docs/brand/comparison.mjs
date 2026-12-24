// Draws the comparison at the top of the README files: node docs/brand/comparison.mjs
// The numbers and how they were measured are explained in the README. Bars are in real proportion.
import fs from 'node:fs';

const COLORS = {
  light: { text: '#121314', soft: '#59636e', card: '#f6f8fa', rest: '#afb8c1', own: '#bd8420' },
  dark: { text: '#f4f4f2', soft: '#9198a1', card: '#1c1d1f', rest: '#5b6068', own: '#e9b44c' },
};
const TEXTS = {
  '': [
    ['Memory in the background', '6 MB', 6, 'at least 340 MB', 340],
    ['Disk space', '17 MB', 17, '1.1 GB', 1126],
  ],
  '-pt': [
    ['Memória em segundo plano', '6 MB', 6, 'pelo menos 340 MB', 340],
    ['Espaço em disco', '17 MB', 17, '1,1 GB', 1126],
  ],
};
const BAR = 328;

function card([title, own, ownSize, other, otherSize], i, c) {
  const small = Math.max(3, (BAR * ownSize) / otherSize).toFixed(1);
  return `<g transform="translate(${i * 408} 0)">
<rect width="392" height="246" rx="16" fill="${c.card}"/>
<text x="32" y="42" font-size="17" fill="${c.soft}">${title}</text>
<text x="32" y="102" font-size="52" font-weight="600" fill="${c.text}">${own}</text>
<text x="360" y="102" font-size="17" font-weight="600" text-anchor="end" fill="${c.text}">FanSentry</text>
<rect x="32" y="120" width="${small}" height="10" rx="1.5" fill="${c.own}"/>
<text x="32" y="194" font-size="19" fill="${c.text}">${other}</text>
<text x="32" y="168" font-size="15" fill="${c.soft}">Alienware Command Center</text>
<rect x="32" y="208" width="${BAR}" height="10" rx="1.5" fill="${c.rest}"/>
</g>`;
}

for (const [lang, cards] of Object.entries(TEXTS)) {
  for (const [theme, c] of Object.entries(COLORS)) {
    const body = cards.map((x, i) => card(x, i, c)).join('\n');
    const svg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 800 246" font-family="'Segoe UI', -apple-system, Helvetica, Arial, sans-serif">\n${body}\n</svg>\n`;
    fs.writeFileSync(new URL(`comparison${lang}-${theme}.svg`, import.meta.url), svg);
  }
}
