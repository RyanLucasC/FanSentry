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
</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/brand/comparison-pt-dark.svg">
    <img src="docs/brand/comparison-pt-light.svg" alt="O FanSentry usa 6 MB de memória em segundo plano e 17 MB em disco. O Alienware Command Center usa pelo menos 340 MB de memória e 1,1 GB em disco." width="800">
  </picture>
</p>

![Janela do FanSentry com dados simulados](docs/screenshots/window-pt.png)

## Por que existe

O programa oficial da Dell para esses notebooks, o Alienware Command Center, faz muita coisa. Para quem só quer acompanhar temperatura e ventoinhas, ele é pesado. O FanSentry faz essa parte sem atrapalhar.

**Como os números foram medidos:** em um Dell G15 5515 em 24 de dezembro de 2026, sem contar a janela de nenhum dos dois. A memória é a privada dos processos em segundo plano, em 6 minutos com os dois programas abertos: o FanSentry 0.4.1 ficou em 4 MB e o Command Center variou de 343 a 956 MB. A versão 0.5.1 tem também um pequeno processo que reabre o FanSentry se ele falhar: uma versão de teste ficou em 5,6 MB durante 1 minuto, com os dois processos. O espaço em disco não conta os instaladores que o Command Center guarda. A comparação é de peso, não de funções: o Command Center também tem curva de ventoinha, mais perfis térmicos e overclock.

## O que faz

- **Equilibrado ou G-Mode:** um clique na janela ou no menu perto do relógio. Só no Dell G15 5515.
- **Temperatura e ventoinhas:** processador e placa de vídeo, com gráficos e resumo das últimas 24 horas. O histórico é um CSV de tamanho limitado, que abre no Excel. Depois de algumas semanas, ele também diz se o notebook está esquentando mais que antes no mesmo esforço, sinal de que pode precisar de limpeza.
- **Aviso de ventoinha travada:** avisa quando o processador está quente e a ventoinha dele não responde.
- **Luzes do teclado:** cores por zona, sete efeitos e até quatro temas salvos. **Experimental** e desligado de fábrica: as zonas e as cores foram confirmadas no Dell G15 5515, e os outros modelos só foram testados em simulação.
- **Jogos:** troca a luz do teclado, o modo de energia do Windows e a janela quando abre um jogo que você escolheu, e desfaz tudo depois.
- **Discreto:** fica perto do relógio, com janela compacta para jogos e tela cheia pelo botão de maximizar ou F11.
- **Uso do PC:** processador, placa de vídeo e memória, lidos só com a janela aberta.
- **Três idiomas:** português, inglês e espanhol.

**O modo só muda quando você escolhe, exceto para ajudar uma ventoinha do processador parada.** Dá para desligar isso em Configurações. Cada troca é conferida, e uma falha aparece na tela. A troca foi testada duas vezes no G15 5515 real, em 24 de dezembro de 2026, nos dois sentidos. Nos outros modelos, o FanSentry só lê as ventoinhas.

Os dois modos são do próprio notebook, que continua comandando as ventoinhas mesmo se o FanSentry fechar. O FanSentry nunca define a rotação por conta própria. Não usa internet, não coleta dados e não instala driver.

## Como foi feito

1. **Estudo e plano.** O trabalho começou por como o Windows lê os sensores da Dell, o que outros programas fazem e quais chamadas são seguras. O resultado é o [plano, em inglês](PLAN.md), com regras de segurança escritas antes do código.
2. **Simulação primeiro.** Um notebook simulado reproduz calor, ventoinha travada e sensores que param de responder, para testar falhas sem risco.
3. **Notebook real.** Depois, os sensores, as zonas e as cores do teclado foram conferidos no Dell G15 5515.
4. **Conferência automática.** Os testes rodam no GitHub Actions a cada mudança. O GitHub também monta cada download e assina uma prova da origem.

É escrito em Rust, com a janela em [Slint](https://slint.dev).

## Antes de instalar

| | |
|---|---|
| Notebook | Testado no **Dell G15 5515**, BIOS 1.32.0. Veja [outros modelos](#outros-modelos) |
| Sistema | Windows 11 de 64 bits |
| Permissão | Administrador, porque o Windows só libera esta leitura assim |

O FanSentry não substitui a proteção de calor do notebook. Se ele esquentar demais, desligue.

<details>
<summary>E se uma ventoinha não acelerar?</summary>

No G15 5515, se o processador ficar a 85 °C ou mais, com a ventoinha dele abaixo de 3.000 RPM por 20 segundos, o FanSentry mostra um aviso com o que fazer: salvar o trabalho, desligar, tirar o carregador e segurar o botão de ligar por 30 segundos.

Em outros modelos, o limite é 40% da rotação máxima informada pelo notebook. Nos perfis silenciosos, é 1.000 RPM. Isso evita alarme falso, mas pode deixar passar uma ventoinha travada em rotação mais alta.

No G15 5515, as ventoinhas podem parar sozinhas no Equilibrado: isso aconteceu no notebook do mantenedor depois de ligar, e [outros donos relatam](https://www.dell.com/community/en/conversations/inspiron/dell-g15-5515-firmware-issues/6790fae60f992710fc06fedf) ventoinhas que só voltam depois de ligar e desligar o G-Mode. Em 4 horas e meia com o Alienware Command Center no perfil Personalizado elas não pararam. Se ele funciona para você, continue com ele. Se qualquer uma das ventoinhas ficar em 0 RPM por 6 segundos, mesmo com o processador frio, o FanSentry reenvia o Equilibrado e, se não bastar, liga o G-Mode. O G-Mode então fica ligado até você escolher o Equilibrado. A 75 °C ou mais, 10 segundos em 0 RPM também geram o aviso. Isso só acontece no Equilibrado, vem ligado de fábrica e pode ser desligado em Configurações. No notebook do mantenedor, o G-Mode fez as duas ventoinhas voltarem em uns 6 segundos, duas vezes. Reenviar o Equilibrado não ajudou na única vez em que isso foi visto.

**Último recurso:** no G15 5515, se uma ventoinha ficar em 0 RPM por 45 segundos com o notebook a 75 °C ou mais, ou se o processador ficar a 98 °C ou mais por 10 segundos, o FanSentry abre a janela, conta 60 segundos e **hiberna o notebook**, o que guarda tudo o que está aberto. Dá para cancelar, e a opção pode ser desligada em Configurações. Se o problema passar, a contagem para sozinha. A hibernação de verdade ainda não foi testada.

No G15 5515, esse aviso apareceu em uso pesado, quando o Equilibrado levou até 3 minutos para acelerar a ventoinha, e sumiu sozinho. A ventoinha da placa de vídeo só gera aviso quando para: ninguém mediu ainda a partir de que rotação ela está lenta demais. Para ver como é, rode `fansentry-tray.exe --simulate stuck` e espere 20 segundos.

No G15 5515, se o processador ficar acima de 90 °C por 10 segundos no Equilibrado, o FanSentry liga o G-Mode para esfriar e volta ao Equilibrado quando ele ficar em 70 °C ou menos por 30 segundos. Ele nunca desliga um G-Mode que você escolheu. Se você voltar ao Equilibrado com o processador ainda quente, ele espera esfriar até 80 °C antes de agir de novo. Se você fechar o FanSentry no meio, o G-Mode continua ligado. Isso vem ligado de fábrica e pode ser desligado em Configurações. A volta em 70 °C só foi testada em simulação.

Outra opção em Configurações, ligada de fábrica, liga o G-Mode quando o aviso é de ventoinha do processador lenta e volta ao Equilibrado da mesma forma. No notebook do mantenedor, a ventoinha acelerou todas as vezes, em uns 10 segundos.

</details>

## Outros modelos

O FanSentry pergunta ao notebook quais ventoinhas, sensores e perfis ele tem. Por isso, também deve conseguir ler outros modelos com a interface AWCC da Dell. O [driver do Linux](https://docs.kernel.org/wmi/devices/alienware-wmi.html) para essa mesma interface lista os Dell G15, G16, G3 e G5 e os Alienware m15, m16, m17, m18, x15, x16, x17, Area-51 e Aurora.

**Só o G15 5515 foi testado no aparelho de verdade.** Os outros foram testados em simulação. Modelos com duas ventoinhas de CPU ou de GPU mostram a mais lenta de cada par. Se o notebook não informa nada da placa de vídeo, a janela diz isso. Nesses modelos o FanSentry só lê as ventoinhas: a troca de modo não aparece.

**Luzes do teclado:** muitos modelos Dell e Alienware usam o mesmo controlador USB (`187C:0550`), mas com outras zonas. O FanSentry lê as zonas na descrição que o Alienware Command Center deixa em `ProgramData`, ou reconhece o G15 5515 pelo nome. Se nenhum dos dois indicar quatro zonas conhecidas, ele não envia nada e a página avisa. Teclados com luz em cada tecla não são compatíveis.

Tem um deles? Rode isto em um PowerShell aberto como administrador e mande o resultado em um [relato de modelo](https://github.com/RyanLucasC/FanSentry/issues/new?template=model-report.yml):

```powershell
& "C:\Program Files\FanSentry\fansentry.exe" status
```

## Instalar

1. Baixe o `.zip` na [página de downloads](https://github.com/RyanLucasC/FanSentry/releases/latest) e extraia tudo.
2. Abra o PowerShell na pasta extraída e rode:

   ```powershell
   powershell -ExecutionPolicy Bypass -File .\install.ps1
   ```

3. Aceite o pedido de administrador. O programa não tem assinatura digital, então o Windows pode mostrar "Editor desconhecido".

O instalador copia o programa para `C:\Program Files\FanSentry`, cria o atalho no menu Iniciar e abre a bandeja. O FanSentry não inicia sozinho com o Windows, mas você pode ligar isso em Configurações.

Para conferir se o download saiu mesmo deste repositório, use o [GitHub CLI](https://cli.github.com) com o nome do arquivo que você baixou:

```powershell
gh attestation verify FanSentry-VERSAO-windows-x64.zip --repo RyanLucasC/FanSentry
```

Para remover:

```powershell
powershell -ExecutionPolicy Bypass -File .\install.ps1 -Remove
```

Se o G-Mode estiver ligado, escolha antes o Equilibrado: o notebook fica no último modo usado.

O histórico fica em `%LOCALAPPDATA%\FanSentry`. Apague essa pasta se não quiser guardá-lo.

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

## Compilar

Precisa do [Rust](https://rustup.rs) com as ferramentas C++ da Microsoft.

```powershell
cargo build --release --locked
```

Depois, `.\install.ps1` instala a versão compilada.

## Segurança

As proteções, os limites conhecidos e as fontes estão, em inglês, em [docs/SECURITY.md](docs/SECURITY.md). Falhas de segurança devem ser enviadas em [particular](https://github.com/RyanLucasC/FanSentry/security/advisories/new).

## Próximas etapas

Testar no notebook os efeitos de luz do teclado. Depois, a curva de ventoinha. Os detalhes estão no [plano, em inglês](PLAN.md).

## Licença

[MIT](LICENSE). A janela usa o [Slint](https://slint.dev) pela licença gratuita dele. O pacote de download traz as licenças das outras bibliotecas.

Projeto não oficial, sem ligação com a Dell. Dell, G15 e Alienware são marcas da Dell Inc.
