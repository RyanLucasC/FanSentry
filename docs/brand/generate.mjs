// Generates the brand SVGs: node docs/brand/generate.mjs
import fs from 'node:fs';import {mark,name,COLOR} from './mark.mjs';
const d=new URL('./',import.meta.url),w=(f,s)=>fs.writeFileSync(new URL(f,d),s+'\n');
const svg=(vb,c)=>`<svg xmlns="http://www.w3.org/2000/svg" viewBox="${vb}">${c}</svg>`,Q='0 0 64 64';
const {light,ink,gold,goldDark,alert}=COLOR;
w('mark-dark.svg',svg(Q,mark(light,gold)));
w('mark-light.svg',svg(Q,mark(ink,goldDark)));
w('mark-mono.svg',svg(Q,mark(ink,ink)));
w('tray-normal.svg',svg(Q,mark(light,gold)));
w('tray-normal-light.svg',svg(Q,mark(ink,goldDark)));
w('tray-alert.svg',svg(Q,mark(alert,alert)));
// Program icon: solid background; up to 24 px the F takes more space
const icon=e=>svg(Q,`<rect width="64" height="64" rx="14" fill="${ink}"/><g transform="translate(32 32) scale(${e}) translate(-32.5 -32.5)">${mark(light,gold)}</g>`);
w('icon.svg',icon(.66));w('icon-small.svg',icon(.8));
for(const [t,c,v] of [['dark',light,gold],['light',ink,goldDark]]){const n=name(c);
  w(`logo-${t}.svg`,svg(`0 0 ${(110+n.width*.9).toFixed(0)} 92`,`<g id="icon" transform="translate(2 -2) scale(1.4)">${mark(c,v)}</g><g id="wordmark" transform="translate(108 14) scale(.9)">${n.svg}</g>`))}
