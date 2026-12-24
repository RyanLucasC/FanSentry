<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/brand/logo-dark.svg">
    <img src="docs/brand/logo-light.svg" alt="FanSentry" width="320">
  </picture>
</p>

<p align="center">Monitor leve de temperatura e ventoinhas para notebooks Dell G e Alienware.</p>

<p align="center">
  <a href="https://github.com/RyanLucasC/FanSentry/releases/latest"><b>Baixar para Windows</b></a>
  &nbsp;|&nbsp; <a href="README.md">English</a>
</p>

<p align="center">
  <a href="https://github.com/RyanLucasC/FanSentry/actions/workflows/ci.yml"><img src="https://github.com/RyanLucasC/FanSentry/actions/workflows/ci.yml/badge.svg" alt="Resultado dos testes"></a>
</p>

![Janela do FanSentry com dados simulados](docs/screenshots/window-pt.png)

## O que faz

> O download é a versão 0.3.0. Esta página também descreve a versão 0.4.0, que está no código e ainda não foi publicada: luzes do teclado, jogos, uso do PC, janela compacta e resumo de 24 horas.

- Mostra a temperatura e a rotação do processador e da placa de vídeo.
- Fica na bandeja do Windows. A janela só abre quando você clica no ícone.
- Avisa quando algo precisa de atenção e fica quieto no resto do tempo.
- Guarda um histórico em CSV, que abre no Excel, com tamanho limitado.
- Funciona em português, inglês e espanhol. Segue o idioma do Windows, e você pode trocar em Configurações.
- Resume as últimas 24 horas: temperatura máxima, média e tempo em cada faixa.
- Ocupa a tela inteira pelo botão do canto ou com F11.
- Tem uma janela compacta que fica por cima, para jogos em janela ou sem borda.
- Pode mostrar a temperatura no ícone da bandeja e deixar o número dourado quando o processador esquenta demais, sem notificação para atrapalhar o jogo.
- Mostra quanto do processador, da placa de vídeo e da memória está em uso, também na janela compacta. Só lê isso com a janela aberta e não minimizada, e não guarda no histórico.
- Colore o teclado do notebook por zonas, com roda de cores, doze cores prontas, valores RGB e brilho. **Experimental** e desligado de fábrica: as zonas e as cores foram confirmadas no Dell G15 5515, e os outros modelos só foram testados em simulação.
- Tem sete efeitos para o teclado: fixo, respiração, piscar, duas cores, ciclo de cores, arco-íris pelas zonas e calor do processador. São três velocidades, nunca mais rápidas que uma troca por segundo.
- Apaga as luzes do teclado em um clique, diminui ou apaga na bateria e guarda até quatro temas com nome.
- Troca a luz do teclado, o modo de energia do Windows e a janela compacta quando abre um jogo que você escolheu, e desfaz tudo depois.
- Mostra a temperatura em °C ou °F, em cores claras ou escuras.

O FanSentry **nunca controla as ventoinhas**: não muda a rotação, o perfil nem o G-Mode. Ele só muda a luz do teclado e o modo de energia do Windows, e só se você escolher. Não usa internet, não coleta dados e não instala driver.

## Antes de instalar

| | |
|---|---|
| Notebook | Testado no **Dell G15 5515**, BIOS 1.32.0. Veja [outros modelos](#outros-modelos) |
| Sistema | Windows 11 de 64 bits |
| Permissão | Administrador, porque o Windows só libera esta leitura assim |
| Memória | Cerca de 32 MB na bandeja e 39 MB na janela, medidos no notebook |

O FanSentry não substitui a proteção de calor do notebook. Se ele esquentar demais, desligue.

<details>
<summary>E se uma ventoinha não acelerar?</summary>

No G15 5515, se o processador ficar a 85 °C ou mais, com a ventoinha dele abaixo de 3.000 RPM por 20 segundos, o FanSentry mostra um aviso com o que fazer: salvar o trabalho, desligar, tirar o carregador e segurar o botão de ligar por 30 segundos.

Em outros modelos, o limite é 40% da rotação máxima informada pelo notebook. Nos perfis silenciosos, é 1.000 RPM. Isso evita alarme falso, mas pode deixar passar uma ventoinha travada em rotação mais alta.

Esse aviso foi testado em simulação, não com uma ventoinha travada de verdade. A ventoinha da placa de vídeo é mostrada, mas ainda não gera esse aviso. Para ver como é, rode `fansentry-tray.exe --simulate stuck` e espere 20 segundos.

</details>

## Outros modelos

O FanSentry pergunta ao notebook quais ventoinhas, sensores e perfis ele tem. Por isso deve funcionar em outros modelos com a interface AWCC da Dell. O [driver do Linux](https://docs.kernel.org/wmi/devices/alienware-wmi.html) para essa mesma interface lista os Dell G15, G16, G3 e G5 e os Alienware m15, m16, m17, m18, x15, x16, x17, Area-51 e Aurora.

**Só o G15 5515 foi testado no aparelho de verdade.** Os outros foram testados em simulação. Modelos com duas ventoinhas de CPU ou de GPU mostram a mais lenta de cada par. Se o notebook não informa nada da placa de vídeo, a janela diz isso.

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

O instalador copia o programa para `C:\Program Files\FanSentry`, cria o atalho no menu Iniciar e abre a bandeja. O FanSentry não inicia sozinho com o Windows: desde a versão 0.4.0, você pode ligar isso em Configurações.

Para conferir se o download saiu mesmo deste repositório, com o [GitHub CLI](https://cli.github.com):

```powershell
gh attestation verify FanSentry-0.3.0-windows-x64.zip --repo RyanLucasC/FanSentry
```

Para remover:

```powershell
powershell -ExecutionPolicy Bypass -File .\install.ps1 -Remove
```

O histórico fica em `%LOCALAPPDATA%\FanSentry`. Apague essa pasta se não quiser guardá-lo.

## Testar sem o notebook

O simulador funciona em qualquer PC com Windows 11, sem administrador:

```powershell
.\fansentry-tray.exe --simulate load
```

Situações disponíveis: `idle` (parado), `load` (carga), `g-mode`, `stuck` (ventoinha travada), `silent` (sem resposta), `faulty` (números sem sentido) e `other-model` (outro modelo). Com `--lang pt`, `--lang en` ou `--lang es`, você escolhe o idioma só daquela vez.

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

Troca entre Balanced e G-Mode. Depois, curva de ventoinha. Os efeitos de luz do teclado ainda precisam de um teste no notebook. Os detalhes estão no [plano, em inglês](PLAN.md).

## Licença

[MIT](LICENSE). A janela usa o [Slint](https://slint.dev) pela licença gratuita dele. O pacote de download traz as licenças das outras bibliotecas.

Projeto não oficial, sem ligação com a Dell. Dell, G15 e Alienware são marcas da Dell Inc.
