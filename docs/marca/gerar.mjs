// Gera os SVG da marca: node docs/marca/gerar.mjs
import fs from 'node:fs';import {simbolo,nome,COR} from './simbolo.mjs';
const d=new URL('./',import.meta.url),w=(f,s)=>fs.writeFileSync(new URL(f,d),s+'\n');
const svg=(vb,c)=>`<svg xmlns="http://www.w3.org/2000/svg" viewBox="${vb}">${c}</svg>`,Q='0 0 64 64';
const {claro,tinta,ouro,ouroEscuro,alerta}=COR;
w('simbolo-escuro.svg',svg(Q,simbolo(claro,ouro)));
w('simbolo-claro.svg',svg(Q,simbolo(tinta,ouroEscuro)));
w('simbolo-mono.svg',svg(Q,simbolo(tinta,tinta)));
w('bandeja-normal.svg',svg(Q,simbolo(claro,ouro)));
w('bandeja-normal-claro.svg',svg(Q,simbolo(tinta,ouroEscuro)));
w('bandeja-alerta.svg',svg(Q,simbolo(alerta,alerta)));
// Ícone do programa: fundo sólido; até 24 px o F ocupa mais espaço
const icone=e=>svg(Q,`<rect width="64" height="64" rx="14" fill="${tinta}"/><g transform="translate(32 32) scale(${e}) translate(-32.5 -32.5)">${simbolo(claro,ouro)}</g>`);
w('icone.svg',icone(.66));w('icone-pequeno.svg',icone(.8));
for(const [t,c,v] of [['escuro',claro,ouro],['claro',tinta,ouroEscuro]]){const n=nome(c);
  w(`logo-${t}.svg`,svg(`0 0 ${(110+n.largura*.9).toFixed(0)} 92`,`<g id="icon" transform="translate(2 -2) scale(1.4)">${simbolo(c,v)}</g><g id="wordmark" transform="translate(108 14) scale(.9)">${n.svg}</g>`))}
