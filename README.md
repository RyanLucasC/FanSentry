<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/brand/logo-dark.svg">
    <img src="docs/brand/logo-light.svg" alt="FanSentry" width="320">
  </picture>
</p>

<p align="center">A lightweight alternative to Alienware Command Center for watching temperature and fans on Dell G and Alienware laptops.</p>

<p align="center">
  <a href="https://github.com/RyanLucasC/FanSentry/releases/latest"><b>Download for Windows</b></a>
  &nbsp;|&nbsp; <a href="README.pt-BR.md">Português</a>
</p>

<p align="center">
  <a href="https://github.com/RyanLucasC/FanSentry/actions/workflows/ci.yml"><img src="https://github.com/RyanLucasC/FanSentry/actions/workflows/ci.yml/badge.svg" alt="Test results"></a>
</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/brand/comparison-dark.svg">
    <img src="docs/brand/comparison-light.svg" alt="FanSentry uses 6 MB of memory in the background and 17 MB on disk. Alienware Command Center uses at least 340 MB of memory and 1.1 GB on disk." width="800">
  </picture>
</p>

![FanSentry window with simulated data](docs/screenshots/window.png)

## Why it exists

Dell's official program for these laptops, Alienware Command Center, does a lot. For someone who only wants to follow temperature and fans, it is heavy. FanSentry does that part and stays out of the way.

**How the numbers were measured:** on a Dell G15 5515 on December 24, 2026, without counting the window of either program. Memory is the private memory of the background processes over 6 minutes, with both programs running: FanSentry 0.4.1 stayed at 4 MB and Command Center went from 343 to 956 MB. Version 0.5.1 also has a small process that opens FanSentry again after a crash: a test build stayed at 5.6 MB for 1 minute, with both processes. Disk space leaves out the installers that Command Center keeps. The comparison is about weight, not features: Command Center also has a fan curve, more thermal profiles and overclocking.

## What it does

- **Balanced or G-Mode:** one click in the window or in the tray menu. Only on the Dell G15 5515.
- **Temperature and fans:** CPU and graphics card, with charts and a summary of the last 24 hours. The history is a size-limited CSV that opens in Excel. After a few weeks, it also says if the laptop runs hotter than before for the same work, a sign that it may need cleaning.
- **Stuck fan alert:** tells you when the CPU is hot and its fan does not respond.
- **Keyboard lights:** colors by zone, seven effects and up to four saved themes. **Experimental** and off by default: the zones and colors were confirmed on the Dell G15 5515, and other models were only tested in simulation.
- **Games:** changes the keyboard light, the Windows power mode and the window when a game you chose opens, and puts them back afterwards.
- **Out of the way:** lives near the clock, with a compact window for games and full screen with the maximize button or F11.
- **PC usage:** CPU, graphics card and memory, read only while the window is open.
- **Three languages:** English, Brazilian Portuguese and Spanish.

**It only changes the mode when you choose to, except to help a stopped CPU fan.** You can turn that off in Settings. Each change is checked, and a failure is shown. The switch was tested twice on the real G15 5515, on December 24, 2026, in both directions. On other models FanSentry only reads the fans.

Both modes belong to the laptop, which keeps driving the fans even if FanSentry closes. FanSentry never sets a fan speed itself. It uses no network, collects no data and installs no driver.

## How it was built

1. **Study and plan.** The work started with how Windows reads Dell's sensors, what other programs do and which calls are safe. The result is the [plan](PLAN.md), with safety rules written before the code.
2. **Simulation first.** A simulated laptop reproduces heat, a stuck fan and sensors that stop answering, so failures can be tested without risk.
3. **Real laptop.** Sensors, keyboard zones and colors were then checked on the Dell G15 5515.
4. **Automatic checks.** Tests run on GitHub Actions on every change. GitHub also builds each download and signs a proof of where it came from.

It is written in Rust, with the window in [Slint](https://slint.dev).

## Before you install

| | |
|---|---|
| Laptop | Tested on the **Dell G15 5515**, BIOS 1.32.0. See [other models](#other-models) |
| System | Windows 11, 64-bit |
| Permission | Administrator, because Windows only allows this reading that way |

FanSentry does not replace the laptop's own heat protection. If it gets too hot, shut it down.

<details>
<summary>What if a fan does not speed up?</summary>

On the G15 5515, if the CPU stays at 85 °C or more with its fan below 3,000 RPM for 20 seconds, FanSentry shows an alert with what to do: save your work, shut down, unplug the charger and hold the power button for 30 seconds.

On other models the limit is 40% of the maximum speed the laptop reports. In quiet profiles it is 1,000 RPM. It avoids false alarms, but it can miss a fan that is stuck at a higher speed.

On the G15 5515 the fans can stop by themselves in Balanced: it happened on the maintainer's laptop after turning it on, and [other owners report](https://www.dell.com/community/en/conversations/inspiron/dell-g15-5515-firmware-issues/6790fae60f992710fc06fedf) fans that only turn again after G-Mode is switched on and off. In 4.5 hours with Alienware Command Center in its Custom profile they did not stop, so if that works for you, keep it. If either fan stays at 0 RPM for 6 seconds, even with a cool CPU, FanSentry sends Balanced again and, if that is not enough, turns G-Mode on. G-Mode then stays on until you choose Balanced. At 75 °C or more, 10 seconds at 0 RPM also raise the alert. This only happens in Balanced, is on by default and can be turned off in Settings. On the maintainer's laptop, G-Mode got both fans going in about 6 seconds, twice. Sending Balanced again did not help the one time it was seen.

**Last resort:** on the G15 5515, if a fan stays at 0 RPM for 45 seconds with the laptop at 75 °C or more, or the CPU stays at 98 °C or more for 10 seconds, FanSentry opens its window, counts 60 seconds and **hibernates the laptop**, which keeps what is open. You can cancel, and it can be turned off in Settings. The countdown ends by itself if the problem does. The real hibernation was not tested yet.

On the G15 5515 this alert showed up under heavy use, when Balanced took up to 3 minutes to speed the fan up, and went away by itself. The graphics card fan only raises an alert when it stops: nobody measured yet how slow is too slow for it. To see it, run `fansentry-tray.exe --simulate stuck` and wait 20 seconds.

On the G15 5515, if the CPU stays above 90 °C for 10 seconds in Balanced, FanSentry turns G-Mode on to cool it, and goes back to Balanced once it stays at 70 °C or less for 30 seconds. It never turns off a G-Mode you chose. If you go back to Balanced while the CPU is still hot, it waits for it to cool to 80 °C before acting again. If you close FanSentry in the middle, G-Mode stays on. This is on by default and can be turned off in Settings. The return at 70 °C was only tested in simulation.

Another option in Settings, on by default, turns G-Mode on when the alert is for a slow CPU fan, and goes back to Balanced in the same way. On the maintainer's laptop the fan sped up every time, in about 10 seconds.

</details>

## Other models

FanSentry asks the laptop which fans, sensors and profiles it has, so it should also read other models with Dell's AWCC interface. The [Linux driver](https://docs.kernel.org/wmi/devices/alienware-wmi.html) for the same interface lists the Dell G15, G16, G3 and G5, and the Alienware m15, m16, m17, m18, x15, x16, x17, Area-51 and Aurora.

**Only the G15 5515 was tested on real hardware.** The others were tested in simulation. Models with two CPU or GPU fans show the slowest one of each pair. If the laptop reports no graphics card items, the window says so. On these models FanSentry only reads the fans: switching modes is not offered.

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

The installer copies the program to `C:\Program Files\FanSentry`, creates a Start menu shortcut and opens the tray. FanSentry does not start with Windows by itself, but you can turn that on in Settings.

To check that the download really came from this repository, use the [GitHub CLI](https://cli.github.com) with the name of the file you downloaded:

```powershell
gh attestation verify FanSentry-VERSION-windows-x64.zip --repo RyanLucasC/FanSentry
```

To uninstall:

```powershell
powershell -ExecutionPolicy Bypass -File .\install.ps1 -Remove
```

If G-Mode is on, choose Balanced first: the laptop keeps the last mode.

The history stays in `%LOCALAPPDATA%\FanSentry`. Delete that folder if you do not want to keep it.

## Try it without the laptop

The simulator runs on any Windows 11 PC, without administrator rights:

```powershell
.\fansentry-tray.exe --simulate load
```

Scenarios: `idle`, `load`, `g-mode`, `stuck`, `stopped`, `gpu-stopped`, `emergency` (it never hibernates for real), `hot`, `silent`, `faulty`, `other-model` and `mode-fails`. Add `--lang en`, `--lang pt` or `--lang es` to choose the language for that run.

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

A test of the keyboard light effects on the laptop. After that, a fan curve. Details are in the [plan](PLAN.md).

## License

[MIT](LICENSE). The window uses [Slint](https://slint.dev) under its royalty-free license. The download includes the licenses of the other libraries.

Unofficial project, not affiliated with Dell. Dell, G15 and Alienware are trademarks of Dell Inc.
