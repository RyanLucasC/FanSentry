<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/brand/logo-dark.svg">
    <img src="docs/brand/logo-light.svg" alt="FanSentry" width="320">
  </picture>
</p>

<p align="center">Lightweight temperature and fan monitor for Dell G and Alienware laptops.</p>

<p align="center">
  <a href="https://github.com/RyanLucasC/FanSentry/releases/latest"><b>Download for Windows</b></a>
  &nbsp;|&nbsp; <a href="README.pt-BR.md">Português</a>
</p>

<p align="center">
  <a href="https://github.com/RyanLucasC/FanSentry/actions/workflows/ci.yml"><img src="https://github.com/RyanLucasC/FanSentry/actions/workflows/ci.yml/badge.svg" alt="Test results"></a>
</p>

![FanSentry window with simulated data](docs/screenshots/window.png)

## What it does

> The download is version 0.3.0. This page also describes version 0.4.0, which is in the source code and not released yet: keyboard lights, games, PC usage, the compact window and the 24-hour summary.

- Shows the temperature and fan speed of the CPU and the graphics card.
- Stays in the Windows tray. The window only opens when you click the icon.
- Tells you when something needs attention, and stays quiet the rest of the time.
- Keeps a size-limited CSV history that opens in Excel.
- Works in English, Brazilian Portuguese and Spanish. It follows the Windows language, and you can change it in Settings.
- Sums up the last 24 hours: highest and average temperature, and time spent in each range.
- Fills the screen with the button in the corner or F11.
- Has a compact window that stays on top, for games in a window or borderless.
- Can show the temperature in the tray icon and turn it gold when the CPU is too hot, with no notification to interrupt a game.
- Shows how much of the CPU, graphics card and memory is in use, also in the compact window. It is read only while the window is open and not minimized, and is not saved in the history.
- Colors the laptop keyboard by zone, with a color wheel, twelve ready colors, RGB values and brightness. **Experimental** and off by default: the zones and colors were confirmed on the Dell G15 5515, and other models were only tested in simulation.
- Has seven keyboard effects: fixed, breathing, blink, two colors, color cycle, rainbow across the zones and CPU heat. There are three speeds, never faster than one change per second.
- Turns the keyboard lights off in one click, dims them or turns them off on battery, and saves up to four themes with a name.
- Switches the keyboard light, the Windows power mode and the compact window when a game you chose opens, and puts them back afterwards.
- Shows temperatures in °C or °F, in light or dark colors.

FanSentry **never controls the fans**: it does not change fan speed, thermal profile or G-Mode. It only changes the keyboard light and the Windows power mode, and only if you choose to. It uses no network, collects no data and installs no driver.

## Before you install

| | |
|---|---|
| Laptop | Tested on the **Dell G15 5515**, BIOS 1.32.0. See [other models](#other-models) |
| System | Windows 11, 64-bit |
| Permission | Administrator, because Windows only allows this reading that way |
| Memory | About 32 MB for the tray and 39 MB for the window, measured on the laptop |

FanSentry does not replace the laptop's own heat protection. If it gets too hot, shut it down.

<details>
<summary>What if a fan does not speed up?</summary>

On the G15 5515, if the CPU stays at 85 °C or more with its fan below 3,000 RPM for 20 seconds, FanSentry shows an alert with what to do: save your work, shut down, unplug the charger and hold the power button for 30 seconds.

On other models the limit is 40% of the maximum speed the laptop reports. In quiet profiles it is 1,000 RPM. It avoids false alarms, but it can miss a fan that is stuck at a higher speed.

This alert was tested in simulation, not with a fan that was really stuck. The graphics card fan is shown, but does not raise this alert yet. To see it, run `fansentry-tray.exe --simulate stuck` and wait 20 seconds.

</details>

## Other models

FanSentry asks the laptop which fans, sensors and profiles it has, so it should also read other models with Dell's AWCC interface. The [Linux driver](https://docs.kernel.org/wmi/devices/alienware-wmi.html) for the same interface lists the Dell G15, G16, G3 and G5, and the Alienware m15, m16, m17, m18, x15, x16, x17, Area-51 and Aurora.

**Only the G15 5515 was tested on real hardware.** The others were tested in simulation. Models with two CPU or GPU fans show the slowest one of each pair. If the laptop reports no graphics card items, the window says so.

**Keyboard lights:** many Dell and Alienware models share the same USB controller (`187C:0550`), but with other zones. FanSentry reads the zones from the description that Alienware Command Center leaves in `ProgramData`, or knows the G15 5515 by name. If neither gives four known zones, it sends nothing and the page says so. Keyboards with a light for each key are not supported.

Have one of them? Run this in a PowerShell window opened as administrator and send the result in a [model report](https://github.com/RyanLucasC/FanSentry/issues/new?template=model-report.yml):

```powershell
& "C:\Program Files\FanSentry\fansentry.exe" status
```

## Install

1. Download the `.zip` from the [releases page](https://github.com/RyanLucasC/FanSentry/releases/latest) and extract everything.
2. Open PowerShell in the extracted folder and run:

   ```powershell
   powershell -ExecutionPolicy Bypass -File .\install.ps1
   ```

3. Accept the administrator prompt. The program is not digitally signed, so Windows may show "Unknown publisher".

The installer copies the program to `C:\Program Files\FanSentry`, creates a Start menu shortcut and opens the tray. FanSentry does not start with Windows by itself: since version 0.4.0, you can turn that on in Settings.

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
.\fansentry-tray.exe --simulate load
```

Scenarios: `idle`, `load`, `g-mode`, `stuck`, `silent`, `faulty` and `other-model`. Add `--lang en`, `--lang pt` or `--lang es` to choose the language for that run.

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

Switching between Balanced and G-Mode. After that, a fan curve. The keyboard light effects still need a test on the laptop. Details are in the [plan](PLAN.md).

## License

[MIT](LICENSE). The window uses [Slint](https://slint.dev) under its royalty-free license. The download includes the licenses of the other libraries.

Unofficial project, not affiliated with Dell. Dell, G15 and Alienware are trademarks of Dell Inc.
