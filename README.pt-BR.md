<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/brand/logo-dark.svg">
    <img src="docs/brand/logo-light.svg" alt="FanSentry" width="320">
  </picture>
</p>

<p align="center">Uma alternativa leve ao Alienware Command Center para acompanhar temperatura e ventoinhas em notebooks Dell G e Alienware.</p>

<p align="center">
  <a href="https://github.com/RyanLucasC/FanSentry/releases/latest"><b>Baixar para Windows</b></a>
  &nbsp;|&nbsp; <a href="README.md">English</a>
</p>

<p align="center">
  <a href="https://github.com/RyanLucasC/FanSentry/actions/workflows/ci.yml"><img src="https://github.com/RyanLucasC/FanSentry/actions/workflows/ci.yml/badge.svg" alt="Resultado dos testes"></a>
  <a href="https://github.com/RyanLucasC/FanSentry/releases/latest"><img src="https://img.shields.io/github/v/release/RyanLucasC/FanSentry?label=vers%C3%A3o&color=e9b44c" alt="Versão mais recente"></a>
  <a href="LICENSE"><img src="https://img.shields.io/github/license/RyanLucasC/FanSentry?label=licen%C3%A7a&color=e9b44c" alt="Licença MIT"></a>
</p>

<p align="center">
  <img src="docs/screenshots/demo.webp" alt="Animação em inglês: o Alienware Command Center usa pelo menos 340 MB de memória e 1,1 GB em disco, o FanSentry usa 6 MB e 17 MB. Depois aparece a janela do FanSentry, com temperaturas, ventoinhas e gráficos, nos temas escuro e claro, e um clique liga o G-Mode." width="800">
</p>

## O que faz

![Janela do FanSentry com dados simulados](docs/screenshots/window-pt.png)

![Página da luz do teclado: um desenho do notebook com uma cor para cada parte do teclado](docs/screenshots/lights-pt.png)

- **Equilibrado, Personalizado ou G-Mode:** um clique na janela ou no menu perto do relógio. Só no Dell G15 5515. Veja [qual usar](#qual-modo-usar).
- **Temperatura e ventoinhas:** processador e placa de vídeo, com gráficos e resumo das últimas 24 horas. O histórico é um CSV de tamanho limitado, que abre no Excel. Depois de algumas semanas, ele também diz se o notebook está esquentando mais que antes no mesmo esforço, sinal de que pode precisar de limpeza.
- **Aviso de ventoinha travada:** avisa quando o processador está quente e a ventoinha dele não responde.
- **Luzes do teclado:** cores por zona, em um desenho do notebook onde você clica na parte que quer colorir, sete efeitos e até quatro temas salvos. **Experimental** e desligado de fábrica: as zonas e as cores foram confirmadas no Dell G15 5515, e os outros modelos só foram testados em simulação.
- **Jogos:** troca o modo das ventoinhas, a luz do teclado, o modo de energia do Windows e a janela quando abre um jogo que você escolheu, e desfaz tudo depois. Se você trocar o modo das ventoinhas durante o jogo, ou o FanSentry trocar por causa de uma ventoinha parada, esse modo continua. O modo das ventoinhas por jogo é só para o G15 5515 e só foi testado em simulação.
- **Discreto:** fica perto do relógio, com janela compacta para jogos e janela maximizada com F11.
- **Uso do PC:** processador, placa de vídeo e memória, lidos só com a janela aberta.
- **Três idiomas:** português, inglês e espanhol.

**O modo só muda quando você escolhe, para agora ou para um jogo, ou quando o notebook precisa de ajuda:** ventoinha parada ou lenta, ou processador quente. Veja [o que ele faz em cada caso](#quando-uma-ventoinha-para-ou-o-processador-esquenta). Dá para desligar isso em Configurações. Cada troca é conferida, e uma falha aparece na tela. A troca entre Equilibrado e G-Mode funciona no G15 5515 real, nos dois sentidos. Nos outros modelos, o FanSentry só lê as ventoinhas.

O notebook continua comandando as ventoinhas em todos os modos, mesmo se o FanSentry fechar. O FanSentry nunca define uma rotação exata: no Personalizado, ele só soma um reforço à rotação que o notebook escolheu. Não usa internet, não coleta dados e não instala driver.

## Qual modo usar

| Modo | O que faz | Quando usar |
|---|---|---|
| **Equilibrado** | O perfil do próprio notebook, sem alteração. Pode parar as duas ventoinhas enquanto a placa de vídeo está fria | Você quer silêncio e não se importa que as ventoinhas parem |
| **Personalizado** | O Equilibrado com um reforço, para as ventoinhas nunca pararem: cerca de 3.800 RPM, e cerca de 4.200 com o notebook quente. Você pode mudar a velocidade de cada ventoinha | Você quer as ventoinhas sempre girando, sem o barulho do G-Mode |
| **G-Mode** | A refrigeração mais forte do notebook, cerca de 5.000 RPM | Jogos e uso pesado |

"Quente" é o processador a 80 °C ou mais, ou a placa de vídeo a 68 °C ou mais, por 10 segundos. O reforço diminui depois de 30 segundos com o processador a 70 °C ou menos e a placa de vídeo a 65 °C ou menos.

- **Sua própria velocidade:** a página **Ventoinhas** tem um controle para cada uma, de 20% a 100% do reforço. O padrão é 33%, escolhido para o G15 5515 do mantenedor. A menor opção ainda mantém as ventoinhas girando, e o notebook quente sempre recebe mais: pelo menos 40%.
- **O que foi testado:** reforços de 10% a 40%. Acima disso, só em simulação. O reforço foi medido no G15 5515 real com a placa de vídeo entre 44 e 54 °C, e as ventoinhas não pararam. **O Personalizado ainda não foi testado em jogo nem em uso pesado.**
- **Se o FanSentry fechar,** o notebook mantém o último reforço, mas nada o aumenta quando o notebook esquenta. Para voltar ao comportamento original, escolha Equilibrado antes de fechar.
- **Não é o perfil Personalizado do Alienware Command Center,** que o FanSentry nunca seleciona.

## Instalar

| | |
|---|---|
| Notebook | Testado no **Dell G15 5515**, BIOS 1.32.0. Veja [outros modelos](#outros-modelos) |
| Sistema | Windows 11 de 64 bits |
| Permissão | Administrador, porque o Windows só libera esta leitura assim |

O FanSentry não substitui a proteção de calor do notebook. Se ele esquentar demais, desligue.

1. Baixe o `.zip` na [página de downloads](https://github.com/RyanLucasC/FanSentry/releases/latest) e extraia tudo.
2. Abra o PowerShell na pasta extraída e rode:

   ```powershell
   powershell -ExecutionPolicy Bypass -File .\install.ps1
   ```

3. Aceite o pedido de administrador. O programa não tem assinatura digital, então o Windows pode mostrar "Editor desconhecido".

O instalador copia o programa para `C:\Program Files\FanSentry`, cria o atalho no menu Iniciar e abre a bandeja. O FanSentry não inicia sozinho com o Windows, mas você pode ligar isso em Configurações. No G15 5515, a opção **Começar no Personalizado** liga o Personalizado sempre que você liga o notebook. Ela vem desligada.

Para conferir se o download saiu mesmo deste repositório, use o [GitHub CLI](https://cli.github.com) com o nome do arquivo que você baixou:

```powershell
gh attestation verify FanSentry-VERSAO-windows-x64.zip --repo RyanLucasC/FanSentry
```

Para remover:

```powershell
powershell -ExecutionPolicy Bypass -File .\install.ps1 -Remove
```

Se o G-Mode ou o Personalizado estiver ligado, escolha antes o Equilibrado: o notebook fica no último modo usado.

O histórico fica em `%LOCALAPPDATA%\FanSentry`. Apague essa pasta se não quiser guardá-lo.

## Quando uma ventoinha para ou o processador esquenta

No G15 5515, o FanSentry age sozinho nestes casos. Tudo isso vem ligado de fábrica e pode ser desligado em Configurações.

| O que acontece | O que o FanSentry faz | Já visto no notebook real? |
|---|---|---|
| Qualquer ventoinha fica em 0 RPM por 6 segundos no Equilibrado, mesmo com o processador frio | Liga o Personalizado e o deixa ligado. Se a ventoinha continuar em 0 RPM uns 10 segundos depois, liga o G-Mode e o deixa ligado | Em parte. O G-Mode fez as ventoinhas voltarem nas 3 vezes. O Personalizado fez as duas voltarem na única vez em que foi preciso |
| Processador a 85 °C ou mais, com a ventoinha dele abaixo de 3.000 RPM por 20 segundos | Mostra um aviso e liga o G-Mode. Volta ao modo anterior depois de 30 segundos a 70 °C ou menos | Sim, inclusive a volta ao Equilibrado. A volta ao Personalizado, só em simulação |
| Processador acima de 90 °C por 10 segundos no Equilibrado ou no Personalizado | Liga o G-Mode e volta da mesma forma | Só em simulação |
| Uma ventoinha em 0 RPM por 45 segundos com o notebook a 75 °C ou mais, ou o processador a 98 °C ou mais por 10 segundos | Abre a janela, conta 60 segundos e **hiberna o notebook**, o que guarda tudo o que está aberto. Dá para cancelar, e a contagem para sozinha se o problema passar | Só em simulação |

O FanSentry só desliga um G-Mode que você escolheu se você definiu outro modo para um jogo. Ele volta depois do jogo. Se você fechar o FanSentry enquanto ele ajuda ou durante um jogo, o modo que estiver ligado continua ligado. Com o Alienware Command Center em execução, o FanSentry não troca o modo.

**Ele não substitui a proteção de calor do notebook.** Se o aviso não sumir, salve o trabalho, desligue, tire o carregador e segure o botão de ligar por 30 segundos.

<details>
<summary>Mais sobre as ventoinhas e o aviso</summary>

- **Ventoinhas que param:** no notebook do mantenedor, isso acontece no Equilibrado enquanto a placa de vídeo está fria. Ao sair do G-Mode, as duas pararam em 4 de 4 vezes com ela entre 41 e 45 °C, uns 24 segundos depois, mesmo com o processador quente. Com 49 °C ou mais, continuaram girando em 30 de 30. Depois de paradas, só voltaram sozinhas com a placa de vídeo perto de 64 °C. [Outros donos relatam](https://www.dell.com/community/en/conversations/inspiron/dell-g15-5515-firmware-issues/6790fae60f992710fc06fedf) ventoinhas que só voltam depois de ligar e desligar o G-Mode. Em 4 horas e meia com o Alienware Command Center no perfil Personalizado dele elas não pararam. Se ele funciona para você, continue com ele.
- **Ventoinha lenta:** apareceu em uso pesado, quando o Equilibrado levou até 3 minutos para acelerar a ventoinha. Com o G-Mode, levou uns 10 segundos.
- **Ventoinha da placa de vídeo:** só gera aviso quando para. Ninguém mediu ainda a partir de que rotação ela está lenta demais.
- **O reforço definido por outro programa** fica como está até o modo mudar.
- **Se você voltar ao Equilibrado com o processador ainda quente,** o FanSentry espera esfriar até 80 °C antes de agir de novo por causa do calor.
- **Outros modelos só recebem o aviso.** Neles, o limite é 40% da rotação máxima informada pelo notebook, ou 1.000 RPM nos perfis silenciosos. Isso evita alarme falso, mas pode deixar passar uma ventoinha travada em rotação mais alta.
- **Ventoinha parada a 75 °C ou mais** também gera o aviso, depois de 10 segundos.
- **Para ver o aviso sem risco,** rode `fansentry-tray.exe --simulate stuck` e espere 20 segundos.

</details>

## Por que existe

O programa oficial da Dell para esses notebooks, o Alienware Command Center, faz muita coisa. Para quem só quer acompanhar temperatura e ventoinhas, ele é pesado. O FanSentry faz essa parte sem atrapalhar.

**Como os números foram medidos:** em um Dell G15 5515 em 24 de dezembro de 2026, sem contar a janela de nenhum dos dois. A memória é a privada dos processos em segundo plano, em 6 minutos com os dois programas abertos: o FanSentry 0.4.1 ficou em 4 MB e o Command Center variou de 343 a 956 MB. A versão 0.5.1 tem também um pequeno processo que reabre o FanSentry se ele falhar: uma versão de teste ficou em 5,6 MB durante 1 minuto, com os dois processos. O espaço em disco não conta os instaladores que o Command Center guarda. A comparação é de peso, não de funções: o Command Center também tem curva de ventoinha, mais perfis térmicos e overclock.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/brand/comparison-pt-dark.svg">
    <img src="docs/brand/comparison-pt-light.svg" alt="O FanSentry usa 6 MB de memória em segundo plano e 17 MB em disco. O Alienware Command Center usa pelo menos 340 MB de memória e 1,1 GB em disco." width="800">
  </picture>
</p>

## Outros modelos

O FanSentry pergunta ao notebook quais ventoinhas, sensores e perfis ele tem. Por isso, também deve conseguir ler outros modelos com a interface AWCC da Dell. O [driver do Linux](https://docs.kernel.org/wmi/devices/alienware-wmi.html) para essa mesma interface lista os Dell G15, G16, G3 e G5 e os Alienware m15, m16, m17, m18, x15, x16, x17, Area-51 e Aurora.

**Só o G15 5515 foi testado no aparelho de verdade.** Os outros foram testados em simulação. Modelos com duas ventoinhas de CPU ou de GPU mostram a mais lenta de cada par. Se o notebook não informa nada da placa de vídeo, a janela diz isso. Nesses modelos o FanSentry só lê as ventoinhas: a troca de modo não aparece.

**Luzes do teclado:** muitos modelos Dell e Alienware usam o mesmo controlador USB (`187C:0550`), mas com outras zonas. O FanSentry lê as zonas na descrição que o Alienware Command Center deixa em `ProgramData`, ou reconhece o G15 5515 pelo nome. Se nenhum dos dois indicar quatro zonas conhecidas, ele não envia nada e a página avisa. Teclados com luz em cada tecla não são compatíveis.

Tem um deles? Rode isto em um PowerShell aberto como administrador e mande o resultado em um [relato de modelo](https://github.com/RyanLucasC/FanSentry/issues/new?template=model-report.yml):

```powershell
& "C:\Program Files\FanSentry\fansentry.exe" status
```

## Testar sem o notebook

O simulador funciona em qualquer PC com Windows 11, sem administrador:

```powershell
.\fansentry-tray.exe --simulate load
```

Situações disponíveis: `idle` (parado), `load` (carga), `g-mode`, `stuck` (ventoinha travada), `stopped` (ventoinha parada), `gpu-stopped` (só a da placa de vídeo parada), `emergency` (emergência, que nunca hiberna de verdade), `hot` (quente demais), `silent` (sem resposta), `faulty` (números sem sentido), `other-model` (outro modelo) e `mode-fails` (a troca de modo falha). Com `--lang pt`, `--lang en` ou `--lang es`, você escolhe o idioma só daquela vez.

## Usar no terminal

```powershell
.\fansentry.exe status
```

`fansentry record` grava o histórico até você apertar Ctrl+C. `fansentry help` mostra todas as opções.

## Como foi feito

1. **Estudo e plano.** O trabalho começou por como o Windows lê os sensores da Dell, o que outros programas fazem e quais chamadas são seguras. O resultado é o [plano, em inglês](PLAN.md), com regras de segurança escritas antes do código.
2. **Simulação primeiro.** Um notebook simulado reproduz calor, ventoinha travada e sensores que param de responder, para testar falhas sem risco.
3. **Notebook real.** Depois, os sensores, as zonas e as cores do teclado foram conferidos no Dell G15 5515.
4. **Conferência automática.** Os testes rodam no GitHub Actions a cada mudança. O GitHub também monta cada download e assina uma prova da origem.

É escrito em Rust, com a janela em [Slint](https://slint.dev).

## Compilar

Precisa do [Rust](https://rustup.rs) com as ferramentas C++ da Microsoft.

```powershell
cargo build --release --locked
```

Depois, `.\install.ps1` instala a versão compilada.

## Contribuir

Relatos de outros notebooks Dell G e Alienware são a ajuda mais útil. O [guia de contribuição, em inglês](.github/CONTRIBUTING.md), explica como enviar um e como mudar o código.

## Segurança

As proteções, os limites conhecidos e as fontes estão, em inglês, em [docs/SECURITY.md](docs/SECURITY.md). Falhas de segurança devem ser enviadas em [particular](https://github.com/RyanLucasC/FanSentry/security/advisories/new).

## Próximas etapas

Testar o Personalizado em um jogo e os efeitos de luz do teclado no notebook. Depois, a curva de ventoinha. Os detalhes estão no [plano, em inglês](PLAN.md).

## Licença

[MIT](LICENSE). A janela usa o [Slint](https://slint.dev) pela licença gratuita dele. O pacote de download traz as licenças das outras bibliotecas.

Projeto não oficial, sem ligação com a Dell. Dell, G15 e Alienware são marcas da Dell Inc.
