<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/brand/logo-dark.svg">
    <img src="docs/brand/logo-light.svg" alt="FanSentry" width="320">
  </picture>
</p>

<p align="center">Lightweight temperature and fan monitor for the Dell G15 5515, with a stuck fan alert.</p>

<p align="center">
  <a href="https://github.com/RyanLucasC/FanSentry/releases/latest"><b>Download for Windows</b></a>
  &nbsp;|&nbsp; <a href="README.pt-BR.md">Português</a>
</p>

<p align="center">
  <a href="https://github.com/RyanLucasC/FanSentry/actions/workflows/ci.yml"><img src="https://github.com/RyanLucasC/FanSentry/actions/workflows/ci.yml/badge.svg" alt="Test results"></a>
</p>

![FanSentry window with simulated data](docs/screenshots/window.png)

## What it does

- Shows the temperature and fan speed of the CPU and the graphics card.
- Stays in the Windows tray. The window only opens when you click the icon.
- Warns you when the CPU is hot and its fan does not speed up.
- Warns you when readings stop arriving, instead of leaving old numbers on screen.
- Keeps a size-limited CSV history that opens in Excel.
- Works in English, Brazilian Portuguese and Spanish. It follows the Windows language, and the buttons in the window switch it.

FanSentry is **read-only**. It does not change fan speed, thermal profile or G-Mode. It uses no network, collects no data and installs no driver.

## Before you install

| | |
|---|---|
| Laptop | Tested only on the **Dell G15 5515**, BIOS 1.32.0. Other models may show no readings |
| System | Windows 11, 64-bit |
| Permission | Administrator, because Windows only allows this reading that way |
| Memory | About 32 MB for the tray and 39 MB for the window, measured on the laptop |

- The stuck fan alert was tested in simulation, not with a fan that was really stuck.
- The graphics card fan is shown, but it does not raise a stuck fan alert yet.
- FanSentry does not replace the laptop's own heat protection. If it gets too hot, shut it down.

## Install

1. Download the `.zip` from the [releases page](https://github.com/RyanLucasC/FanSentry/releases/latest) and extract everything.
2. Open PowerShell in the extracted folder and run:

   ```powershell
   powershell -ExecutionPolicy Bypass -File .\install.ps1
   ```

3. Accept the administrator prompt. The program is not digitally signed, so Windows may show "Unknown publisher".

The installer copies the program to `C:\Program Files\FanSentry`, creates a Start menu shortcut, runs a test and leaves the tray open. FanSentry does not start with Windows.

To check that the download really came from this repository, use the [GitHub CLI](https://cli.github.com):

```powershell
gh attestation verify FanSentry-0.3.0-windows-x64.zip --repo RyanLucasC/FanSentry
```

To uninstall:

```powershell
powershell -ExecutionPolicy Bypass -File .\install.ps1 -Remove
```

The history stays in `%LOCALAPPDATA%\FanSentry`. Delete that folder if you do not want to keep it.

## Try it without the laptop

The simulator runs on any Windows 11 PC, without administrator rights:

```powershell
.\fansentry-tray.exe --simulate stuck
```

Scenarios: `idle`, `load`, `g-mode`, `stuck`, `silent` and `faulty`. Add `--lang en`, `--lang pt` or `--lang es` to choose the language for that run.

## Use it in the terminal

```powershell
.\fansentry.exe status
```

`fansentry record` records the history until you press Ctrl+C. `fansentry help` lists every option.

## Build

You need [Rust](https://rustup.rs) with Microsoft's C++ tools.

```powershell
cargo build --release --locked
```

Then `.\install.ps1` installs the version you built.

## Security

Protections, known limits and sources are in [docs/SECURITY.md](docs/SECURITY.md). Please report security issues [privately](https://github.com/RyanLucasC/FanSentry/security/advisories/new).

## What is next

Switching between Balanced and G-Mode, with stuck fan protection. After that, a fan curve and keyboard lights. Details are in the [plan](PLAN.md).

## License

[MIT](LICENSE). The window uses [Slint](https://slint.dev) under its royalty-free license. The download includes the licenses of the other libraries.

Unofficial project, not affiliated with Dell. Dell, G15 and Alienware are trademarks of Dell Inc.
