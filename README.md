<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/marca/logo-escuro.svg">
    <img src="docs/marca/logo-claro.svg" alt="FanSentry" width="320">
  </picture>
</p>

<p align="center">Monitor leve de temperatura e ventoinhas para o Dell G15 5515, com aviso de ventoinha travada.</p>

<p align="center">
  <a href="https://github.com/RyanLucasC/FanSentry/releases/latest"><b>Baixar para Windows</b></a>
  &nbsp;|&nbsp; <a href="#english">English</a>
</p>

<p align="center">
  <a href="https://github.com/RyanLucasC/FanSentry/actions/workflows/ci.yml"><img src="https://github.com/RyanLucasC/FanSentry/actions/workflows/ci.yml/badge.svg" alt="Resultado dos testes"></a>
</p>

![Janela do FanSentry com dados simulados](docs/telas/janela-simulada.png)

## O que faz

- Mostra a temperatura e a rotação do processador e da placa de vídeo.
- Fica na bandeja do Windows. A janela só abre quando você clica no ícone.
- Avisa quando o processador está quente e a ventoinha dele não acelera.
- Avisa quando as leituras param de chegar, em vez de deixar números velhos na tela.
- Guarda um histórico em CSV, que abre no Excel, com tamanho limitado.

O FanSentry **só lê** o notebook. Ele não muda a rotação, o perfil nem o G-Mode. Não usa internet, não coleta dados e não instala driver.

## Antes de instalar

| | |
|---|---|
| Notebook | Testado só no **Dell G15 5515**, com BIOS 1.32.0. Em outros modelos pode não ler nada |
| Sistema | Windows 11 de 64 bits |
| Permissão | Administrador, porque o Windows só libera esta leitura assim |
| Memória | Cerca de 32 MB na bandeja e 39 MB na janela, medidos no notebook |

- O aviso de ventoinha travada foi testado em simulação, não com uma ventoinha travada de verdade.
- A ventoinha da placa de vídeo é mostrada, mas ainda não gera aviso de travamento.
- O FanSentry não substitui a proteção de calor do notebook. Se ele esquentar demais, desligue.

## Instalar

1. Baixe o `.zip` na [página de downloads](https://github.com/RyanLucasC/FanSentry/releases/latest) e extraia tudo.
2. Abra o PowerShell na pasta extraída e rode:

   ```powershell
   powershell -ExecutionPolicy Bypass -File .\instalar.ps1
   ```

3. Aceite o pedido de administrador. O programa não tem assinatura digital, então o Windows mostra "Editor desconhecido".

O instalador copia o programa para `C:\Program Files\FanSentry`, cria o atalho no menu Iniciar, faz um teste e deixa a bandeja aberta. O FanSentry não inicia sozinho com o Windows.

Para conferir se o download saiu mesmo deste repositório, com o [GitHub CLI](https://cli.github.com):

```powershell
gh attestation verify FanSentry-0.3.0-windows-x64.zip --repo RyanLucasC/FanSentry
```

Para remover:

```powershell
powershell -ExecutionPolicy Bypass -File .\instalar.ps1 -Remover
```

O histórico fica em `%LOCALAPPDATA%\FanSentry`. Apague essa pasta se não quiser guardá-lo.

## Testar sem o notebook

O simulador funciona em qualquer PC com Windows, sem administrador:

```powershell
.\fansentry-tray.exe --simular travado
```

Situações disponíveis: `parado`, `carga`, `g-mode`, `travado`, `mudo` e `defeito`.

## Usar no terminal

```powershell
.\fansentry.exe status
```

`fansentry registrar` grava o histórico até você apertar Ctrl+C. `fansentry ajuda` mostra todas as opções.

## Compilar

Precisa do [Rust](https://rustup.rs) com as ferramentas C++ da Microsoft.

```powershell
cargo build --release --locked
```

Depois, `.\instalar.ps1` instala a versão compilada.

## Segurança

As proteções, os limites conhecidos e as fontes estão em [docs/SEGURANCA.md](docs/SEGURANCA.md). Falhas de segurança devem ser enviadas em [particular](https://github.com/RyanLucasC/FanSentry/security/advisories/new).

## Próximas etapas

Troca entre Balanced e G-Mode, com proteção contra travamento. Depois, curva de ventoinha e luzes do teclado. Os detalhes estão no [plano](PLANO.md).

## English

FanSentry is a lightweight temperature and fan monitor for the Dell G15 5515. It sits in the Windows tray, shows CPU and GPU temperature and fan speed, and warns you when the CPU is hot but its fan does not speed up. It is read-only: it does not control the fans, uses no network and installs no driver. It has only been tested on the G15 5515, and the app is in Brazilian Portuguese for now. [Download the latest version](https://github.com/RyanLucasC/FanSentry/releases/latest), extract it and run `instalar.ps1`.

## Licença

[MIT](LICENSE). A janela usa o [Slint](https://slint.dev) pela licença gratuita dele. O pacote de download traz as licenças das outras bibliotecas.

Projeto não oficial, sem ligação com a Dell. Dell, G15 e Alienware são marcas da Dell Inc.
