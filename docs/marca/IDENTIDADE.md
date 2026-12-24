# Identidade visual do FanSentry

## Ideia

**Um F em movimento.** Duas peças com cortes afiados formam a inicial do nome e sugerem ar passando. A de cima é neutra e a de baixo leva a cor de destaque. O usuário escolheu este símbolo em 24/12/2026, por enquanto, com a peça de baixo em dourado.

Personalidade: atento, calmo e direto.

## O que veio de cada referência

| Referência | Aproveitado | Deixado de fora |
|---|---|---|
| Sujin K (aberturas animadas) | Forma feita de pontos, um passo por vez | Brilho e névoa coloridos |
| BenjaminUIX (skills contra visual genérico) | Um conceito próprio, uma cor de destaque, revisão por imagem | Instalar os dez pacotes |
| jackluos (bibliotecas de efeitos) | Seleção que desliza com leve mola | As bibliotecas: são para sites, e o programa será em Slint |
| Yuri Adriel (painel financeiro) | Cartões macios, número grande e fino, um item em destaque | Excesso de medidores e cartões |

Nenhum código ou arte das referências foi copiado.

## Logo

| Arquivo | Uso |
|---|---|
| `logo-escuro.svg`, `logo-claro.svg` | Símbolo com nome, para fundo escuro ou claro |
| `simbolo-escuro.svg`, `simbolo-claro.svg` | Só o símbolo |
| `simbolo-mono.svg` | Uma cor sólida, para impressão |
| `fansentry.ico`, `icone-256.png`, `icone-512.png` | Ícone do programa |
| `bandeja-normal`, `bandeja-normal-claro`, `bandeja-alerta` | Bandeja escura, bandeja clara e aviso de travamento |

- Deixar em volta um espaço de pelo menos um quarto da altura do símbolo.
- Não girar, esticar, contornar nem trocar as cores das duas peças.
- Não usar marcas ou símbolos da Dell e da Alienware.

`node docs/marca/gerar.mjs` refaz os SVG e `node docs/marca/icones.mjs` exporta deles os `.ico` e `.png` (precisa do Chrome ou Edge).

## Cores

| Nome | Escuro | Claro | Uso |
|---|---|---|---|
| Fundo | `#121314` | `#eeefed` | Janela |
| Cartão | `#1c1d1f` | `#ffffff` | Superfícies |
| Texto | `#f4f4f2` | `#121314` | Leitura, números e botão principal |
| Texto calmo | `#b3b5b8` | `#54575b` | Apoio |
| Ouro | `#e9b44c` | `#8a5a00` | O destaque da logo e o dado atual |
| Alerta | `#ff5147` | `#c1121f` | Só problema com a ventoinha |

Nos arquivos da logo para fundo claro, o dourado é `#bd8420`; o tom mais escuro é para textos e dados.

O vermelho nunca aparece como enfeite: se o mostrador ficou vermelho, algo precisa de atenção. O aviso sempre traz texto além da cor.

## Letra

Segoe UI Variable, que já vem no Windows 11. No Windows 10, Segoe UI.

- Número principal: 64, fino. Números secundários: 42, fino.
- Título da tela: 28. Texto: 14. Nota: 12.
- O nome na logo é desenho próprio, inclinado como o símbolo. Não é uma fonte.

## Formas

Cartão com canto de 20, janela com 14, botões e seletores totalmente redondos. Sem sombra, degradê ou vidro.

## Movimento

| Momento | Duração |
|---|---|
| Passar o mouse, clicar | 0,16 s |
| Trocar de tela | 0,28 s |
| Seletor deslizando | 0,34 s, com leve mola |
| Número mudando | 0,6 s |
| Pontos da abertura | 1 s |

A velocidade do mostrador acompanha a rotação. Tudo para com a janela oculta e respeita a opção do Windows de reduzir animações.

## Texto

Frases curtas que dizem o que está acontecendo: "Ventoinhas respondendo", "Ventoinha travada?". Nunca dizer que está fresco quando a temperatura está alta.
