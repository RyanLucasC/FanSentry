// Desenho do símbolo e do nome do FanSentry. Usado por gerar.mjs.
export const COR={ouro:'#e9b44c',ouroEscuro:'#bd8420',alerta:'#ff5147',claro:'#f4f4f2',tinta:'#121314'};
/** O F em duas peças, em tela de 64. A de cima usa a cor do corpo; a de baixo, o destaque. */
export const simbolo=(corpo,destaque)=>`<path d="M63 7H33C19 7 14.500 15 11.500 26L2 58C12 41 19 23 35 23H48Z" fill="${corpo}"/><path d="M54 29H38C27 29 21 38 13 57C23 48 30 44 38 44H41Z" fill="${destaque}"/>`;
// Nome: hastes de 16.25 a 63.75 e curvas de raio 20, espessura 7.5, cortes retos, inclinado como o símbolo.
const e=7.5,h=e/2,sobe=20-h,base=60+h,d=+(h*1.076).toFixed(2);
const L={F:[`M0 ${base}V0H33M0 30H28`,33],a:[`M40 40A20 20 0 1 0 0 40A20 20 0 1 0 40 40M40 ${sobe}V${base}`,40],n:[`M0 ${base}V${sobe}M0 38A18 18 0 0 1 36 38V${base}`,36],
 S:['M36 13C33 5 27 0 18.500 0C8.500 0 1.500 6 1.500 14.500C1.500 24 9.500 26.800 18.500 29C29 31.600 36.500 35.500 36.500 45C36.500 54 29 60 18.500 60C9 60 2 55 0 46.500',37],
 e:['M0 40H40A20 20 0 1 0 34.900 53.350',40],t:[`M10 3V48A12 12 0 0 0 22 60H28M-1 20H27`,27],r:[`M0 ${base}V${sobe}M0 40A20 20 0 0 1 20 20H23`,23],y:[null,37]};
const Y=`M${-d} ${sobe}H${d}L${18.5+d} ${base}H${18.5-d}ZM${37-d} ${sobe}H${37+d}L${11.2+d} 82H${11.2-d}Z`;
export function nome(cor){let x=0;const vao={F:9,a:18,S:15,t:11,r:9};
  const g=[...'FanSentry'].map((c,i,a)=>{const [p,w]=L[c],s=`<path transform="translate(${x} 0)" d="${p??Y}"${p?'':` fill="${cor}" stroke="none"`}/>`;x+=w+(a[i+1]==='t'?11:vao[c]??16);return s}).join('');
  return{svg:`<g transform="translate(10 0) skewX(-9)" fill="none" stroke="${cor}" stroke-width="${e}">${g}</g>`,largura:x-4}}
