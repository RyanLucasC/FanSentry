<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/brand/logo-dark.svg">
    <img src="docs/brand/logo-light.svg" alt="FanSentry" width="320">
  </picture>
</p>

<p align="center">Monitor leve de temperatura e ventoinhas para o Dell G15 5515, com aviso de ventoinha travada.</p>

<p align="center">
  <a href="https://github.com/RyanLucasC/FanSentry/releases/latest"><b>Baixar para Windows</b></a>
  &nbsp;|&nbsp; <a href="README.md">English</a>
</p>

<p align="center">
  <a href="https://github.com/RyanLucasC/FanSentry/actions/workflows/ci.yml"><img src="https://github.com/RyanLucasC/FanSentry/actions/workflows/ci.yml/badge.svg" alt="Resultado dos testes"></a>
</p>

![Janela do FanSentry com dados simulados](docs/screenshots/window-pt.png)

## O que faz

- Mostra a temperatura e a rotação do processador e da placa de vídeo.
- Fica na bandeja do Windows. A janela só abre quando você clica no ícone.
- Avisa quando o processador está quente e a ventoinha dele não acelera.
- Avisa quando as leituras param de chegar, em vez de deixar números velhos na tela.
- Guarda um histórico em CSV, que abre no Excel, com tamanho limitado.
- Funciona em português, inglês e espanhol. Segue o idioma do Windows, e os botões da janela trocam.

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
   powershell -ExecutionPolicy Bypass -File .\install.ps1
   ```

3. Aceite o pedido de administrador. O programa não tem assinatura digital, então o Windows pode mostrar "Editor desconhecido".

O instalador copia o programa para `C:\Program Files\FanSentry`, cria o atalho no menu Iniciar, faz um teste e deixa a bandeja aberta. O FanSentry não inicia sozinho com o Windows.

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
.\fansentry-tray.exe --simulate stuck
```

Situações disponíveis: `idle` (parado), `load` (carga), `g-mode`, `stuck` (ventoinha travada), `silent` (sem resposta) e `faulty` (números sem sentido). Com `--lang pt`, `--lang en` ou `--lang es`, você escolhe o idioma só daquela vez.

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

Troca entre Balanced e G-Mode, com proteção contra travamento. Depois, curva de ventoinha e luzes do teclado. Os detalhes estão no [plano, em inglês](PLAN.md).

## Licença

[MIT](LICENSE). A janela usa o [Slint](https://slint.dev) pela licença gratuita dele. O pacote de download traz as licenças das outras bibliotecas.

Projeto não oficial, sem ligação com a Dell. Dell, G15 e Alienware são marcas da Dell Inc.
