// Exporta os .ico e .png a partir dos SVG. Uso: node docs/marca/icones.mjs [caminho do Chrome ou Edge]
import fs from 'node:fs';import os from 'node:os';import path from 'node:path';
import {execFileSync} from 'node:child_process';import {pathToFileURL} from 'node:url';
const M=import.meta.dirname+'/',navegador=process.argv[2]??['C:/Program Files/Google/Chrome/Application/chrome.exe','C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe'].find(f=>fs.existsSync(f));
const pedidos=[...[16,20,24,32,48,64,128,256,512].map(s=>[s<=24?'icone-pequeno':'icone',s]),...['normal','normal-claro','alerta'].flatMap(n=>[16,20,24,32,40,48].map(s=>['bandeja-'+n,s]))];
const itens=pedidos.map(([f,s])=>[s,Buffer.from(fs.readFileSync(`${M}${f}.svg`,'utf8').replace('<svg ',`<svg width="${s}" height="${s}" `)).toString('base64')]);
const pasta=fs.mkdtempSync(path.join(os.tmpdir(),'icones-')),pagina=path.join(pasta,'p.html');
fs.writeFileSync(pagina,`<script>const I=${JSON.stringify(itens)};onload=async()=>{const r=[];for(const [s,b] of I){const i=new Image;i.src='data:image/svg+xml;base64,'+b;await i.decode();const c=document.createElement('canvas');c.width=c.height=s;c.getContext('2d').drawImage(i,0,0,s,s);r.push(c.toDataURL().split(',')[1])}document.body.textContent='<<'+r.join()+'>>'}</script><body>`);
const dom=execFileSync(navegador,['--headless=new','--disable-gpu','--virtual-time-budget=10000',`--user-data-dir=${path.join(pasta,'perfil')}`,'--dump-dom',pathToFileURL(pagina).href],{encoding:'utf8',maxBuffer:1<<26,stdio:['ignore','pipe','ignore'],timeout:40000});
const pngs=dom.match(/&lt;&lt;([\w+/=,]+)&gt;&gt;/)[1].split(',').map(x=>Buffer.from(x,'base64'));
pngs.forEach((p,i)=>{if(p.readUInt32BE(16)!==pedidos[i][1])throw 'tamanho errado: '+pedidos[i]});
const pega=(f)=>pedidos.map(([n,s],i)=>[n,s,pngs[i]]).filter(([n])=>f(n));
const ico=L=>{let pos=6+16*L.length;const h=Buffer.alloc(pos);h.writeUInt16LE(1,2);h.writeUInt16LE(L.length,4);L.forEach(([,s,d],i)=>{const o=6+16*i;h[o]=h[o+1]=s%256;h.writeUInt16LE(1,o+4);h.writeUInt16LE(32,o+6);h.writeUInt32LE(d.length,o+8);h.writeUInt32LE(pos,o+12);pos+=d.length});return Buffer.concat([h,...L.map(x=>x[2])])};
const app=pega(n=>n.startsWith('icone'));
for(const [,s,d] of app)if(s>=256)fs.writeFileSync(`${M}icone-${s}.png`,d);
fs.writeFileSync(M+'fansentry.ico',ico(app.filter(([,s])=>s<=256)));
for(const n of ['bandeja-normal','bandeja-normal-claro','bandeja-alerta'])fs.writeFileSync(`${M}${n}.ico`,ico(pega(x=>x===n)));
fs.rmSync(pasta,{recursive:true,force:true,maxRetries:5,retryDelay:300});
