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
  <a href="https://github.com/RyanLucasC/FanSentry/releases/latest"><img src="https://img.shields.io/github/v/release/RyanLucasC/FanSentry?label=release&color=e9b44c" alt="Latest version"></a>
  <a href="LICENSE"><img src="https://img.shields.io/github/license/RyanLucasC/FanSentry?label=license&color=e9b44c" alt="MIT license"></a>
</p>

<p align="center">
  <img src="docs/screenshots/demo.webp" alt="Animation: Alienware Command Center uses at least 340 MB of memory and 1.1 GB on disk, FanSentry uses 6 MB and 17 MB. Then the FanSentry window appears, with temperatures, fan speeds and charts, in the dark and light themes, and one click turns G-Mode on." width="800">
</p>

## What it does

![FanSentry window with simulated data](docs/screenshots/window.png)

![Keyboard light page: a drawing of the laptop with one color for each part of the keyboard](docs/screenshots/lights.png)

- **Balanced, Custom or G-Mode:** one click in the window or in the tray menu. Only on the Dell G15 5515. See [which one to use](#which-mode-to-use).
- **Temperature and fans:** CPU and graphics card, with charts and a summary of the last 24 hours. The history is a size-limited CSV that opens in Excel. After a few weeks, it also says if the laptop runs hotter than before for the same work, a sign that it may need cleaning.
- **Stuck fan alert:** tells you when the CPU is hot and its fan does not respond.
- **Keyboard lights:** colors by zone, on a drawing of the laptop where you click the part to color, seven effects and up to four saved themes. **Experimental** and off by default: the zones and colors were confirmed on the Dell G15 5515, and other models were only tested in simulation.
- **Games:** changes the fan mode, the keyboard light, the Windows power mode and the window when a game you chose opens, and puts them back afterwards. If you change the fan mode during the game, or FanSentry changes it for a stopped fan, that mode stays. The fan mode for games is only for the G15 5515 and was only tested in simulation.
- **Out of the way:** lives near the clock, with a compact window for games and a maximized window with F11.
- **PC usage:** CPU, graphics card and memory, read only while the window is open.
- **Three languages:** English, Brazilian Portuguese and Spanish.

**The mode changes only when you choose it, for now or for a game, or when the laptop needs help:** a stopped or slow fan, or a hot CPU. See [what it does in each case](#when-a-fan-stops-or-the-cpu-gets-hot). You can turn this off in Settings. Each change is checked, and a failure is shown. Switching between Balanced and G-Mode works on the real G15 5515 in both directions. On other models FanSentry only reads the fans.

The laptop keeps driving the fans in every mode, even if FanSentry closes. FanSentry never sets an exact fan speed: in Custom it only adds to the speed the laptop chose. It uses no network, collects no data and installs no driver.

## Which mode to use

| Mode | What it does | When to use it |
|---|---|---|
| **Balanced** | The laptop's own profile, untouched. It can stop both fans while the graphics card is cool | You want silence, and do not mind the fans stopping |
| **Custom** | Balanced plus a boost, so the fans never stop: about 3,800 RPM, and about 4,200 while the laptop is warm. You can change the speed of each fan | You want the fans always turning, without the noise of G-Mode |
| **G-Mode** | The laptop's strongest cooling, about 5,000 RPM | Games and heavy work |

"Warm" is the CPU at 80 °C or more, or the graphics card at 68 °C or more, for 10 seconds. The boost goes down again after 30 seconds with the CPU at 70 °C or less and the graphics card at 65 °C or less.

- **Your own speed:** the **Fans** page has a slider for each fan, from 20% to 100% of the boost. The default is 33%, chosen for the G15 5515 of the maintainer. The lowest choice still keeps the fans turning, and a warm laptop always gets more: at least 40%.
- **What was tested:** boosts of 10% to 40%. Above that, only in simulation. The boost was measured on the real G15 5515 with the graphics card between 44 and 54 °C, and the fans did not stop. **Custom was not tested in a game or under heavy load yet.**
- **If FanSentry closes,** the laptop keeps the last boost, but nothing raises it when the laptop warms up. To go back to the original behavior, choose Balanced before you close it.
- **It is not the Custom profile of Alienware Command Center,** which FanSentry never selects.

## Install

| | |
|---|---|
| Laptop | Tested on the **Dell G15 5515**, BIOS 1.32.0. See [other models](#other-models) |
| System | Windows 11, 64-bit |
| Permission | Administrator, because Windows only allows this reading that way |

FanSentry does not replace the laptop's own heat protection. If it gets too hot, shut it down.

1. Download the `.zip` from the [releases page](https://github.com/RyanLucasC/FanSentry/releases/latest) and extract everything.
2. Open PowerShell in the extracted folder and run:

   ```powershell
   powershell -ExecutionPolicy Bypass -File .\install.ps1
   ```

3. Accept the administrator prompt. The program is not digitally signed, so Windows may show "Unknown publisher".

The installer copies the program to `C:\Program Files\FanSentry`, creates a Start menu shortcut and opens the tray. FanSentry does not start with Windows by itself, but you can turn that on in Settings. On the G15 5515, **Start in Custom** then turns Custom on whenever you turn the laptop on. It is off until you choose it.

To check that the download really came from this repository, use the [GitHub CLI](https://cli.github.com) with the name of the file you downloaded:

```powershell
gh attestation verify FanSentry-VERSION-windows-x64.zip --repo RyanLucasC/FanSentry
```

To uninstall:

```powershell
powershell -ExecutionPolicy Bypass -File .\install.ps1 -Remove
```

If G-Mode or Custom is on, choose Balanced first: the laptop keeps the last mode.

The history stays in `%LOCALAPPDATA%\FanSentry`. Delete that folder if you do not want to keep it.

## When a fan stops or the CPU gets hot

On the G15 5515, FanSentry acts by itself in these cases. All of this is on by default and can be turned off in Settings.

| What happens | What FanSentry does | Seen on the real laptop? |
|---|---|---|
| Either fan stays at 0 RPM for 6 seconds in Balanced, even with a cool CPU | Turns Custom on and leaves it on. If the fan is still at 0 RPM about 10 seconds later, turns G-Mode on and leaves it on | In part. G-Mode got the fans going all 3 times. Custom got both fans going the one time it was needed |
| CPU at 85 °C or more with its fan below 3,000 RPM for 20 seconds | Shows an alert and turns G-Mode on. Goes back to the previous mode after 30 seconds at 70 °C or less | Yes, including the return to Balanced. The return to Custom, only in simulation |
| CPU above 90 °C for 10 seconds in Balanced or Custom | Turns G-Mode on, and goes back in the same way | Only in simulation |
| A fan at 0 RPM for 45 seconds with the laptop at 75 °C or more, or the CPU at 98 °C or more for 10 seconds | Opens the window, counts 60 seconds and **hibernates the laptop**, which keeps what is open. You can cancel, and it stops by itself if the problem ends | Only in simulation |

FanSentry only turns off a G-Mode you chose if you picked another mode for a game. It comes back after the game. If you close FanSentry while it is helping or during a game, the mode that is on stays on. While Alienware Command Center is running, FanSentry does not change the mode.

**It does not replace the laptop's own heat protection.** If the alert does not go away, save your work, shut down, unplug the charger and hold the power button for 30 seconds.

<details>
<summary>More about the fans and the alert</summary>

- **Fans that stop:** on the maintainer's laptop it happens in Balanced while the graphics card is cool. After leaving G-Mode, both fans stopped in 4 of 4 times with it at 41 to 45 °C, about 24 seconds later, even with a warm CPU. At 49 °C or more they kept turning in 30 of 30. Once stopped, they came back by themselves only with the graphics card near 64 °C. [Other owners report](https://www.dell.com/community/en/conversations/inspiron/dell-g15-5515-firmware-issues/6790fae60f992710fc06fedf) fans that only turn again after G-Mode is switched on and off. In 4.5 hours with Alienware Command Center in its own Custom profile they did not stop, so if that works for you, keep it.
- **Slow fan:** it showed up under heavy use, when Balanced took up to 3 minutes to speed the fan up. With G-Mode, it took about 10 seconds.
- **Graphics card fan:** it only raises an alert when it stops. Nobody measured yet how slow is too slow for it.
- **A boost set by another program** is left as it is until the mode changes.
- **If you go back to Balanced while the CPU is still hot,** FanSentry waits for it to cool to 80 °C before acting on the heat again.
- **Other models only get the alert.** The limit there is 40% of the maximum speed the laptop reports, or 1,000 RPM in quiet profiles. It avoids false alarms, but it can miss a fan that is stuck at a higher speed.
- **A stopped fan at 75 °C or more** also raises the alert, after 10 seconds.
- **To see the alert without risk,** run `fansentry-tray.exe --simulate stuck` and wait 20 seconds.

</details>

## Why it exists

Dell's official program for these laptops, Alienware Command Center, does a lot. For someone who only wants to follow temperature and fans, it is heavy. FanSentry does that part and stays out of the way.

**How the numbers were measured:** on a Dell G15 5515 on December 24, 2026, without counting the window of either program. Memory is the private memory of the background processes over 6 minutes, with both programs running: FanSentry 0.4.1 stayed at 4 MB and Command Center went from 343 to 956 MB. Version 0.5.1 also has a small process that opens FanSentry again after a crash: a test build stayed at 5.6 MB for 1 minute, with both processes. Disk space leaves out the installers that Command Center keeps. The comparison is about weight, not features: Command Center also has a fan curve, more thermal profiles and overclocking.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/brand/comparison-dark.svg">
    <img src="docs/brand/comparison-light.svg" alt="FanSentry uses 6 MB of memory in the background and 17 MB on disk. Alienware Command Center uses at least 340 MB of memory and 1.1 GB on disk." width="800">
  </picture>
</p>

## Other models

FanSentry asks the laptop which fans, sensors and profiles it has, so it should also read other models with Dell's AWCC interface. The [Linux driver](https://docs.kernel.org/wmi/devices/alienware-wmi.html) for the same interface lists the Dell G15, G16, G3 and G5, and the Alienware m15, m16, m17, m18, x15, x16, x17, Area-51 and Aurora.

**Only the G15 5515 was tested on real hardware.** The others were tested in simulation. Models with two CPU or GPU fans show the slowest one of each pair. If the laptop reports no graphics card items, the window says so. On these models FanSentry only reads the fans: switching modes is not offered.

**Keyboard lights:** many Dell and Alienware models share the same USB controller (`187C:0550`), but with other zones. FanSentry reads the zones from the description that Alienware Command Center leaves in `ProgramData`, or knows the G15 5515 by name. If neither gives four known zones, it sends nothing and the page says so. Keyboards with a light for each key are not supported.

Have one of them? Run this in a PowerShell window opened as administrator and send the result in a [model report](https://github.com/RyanLucasC/FanSentry/issues/new?template=model-report.yml):

```powershell
& "C:\Program Files\FanSentry\fansentry.exe" status
```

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

## How it was built

1. **Study and plan.** The work started with how Windows reads Dell's sensors, what other programs do and which calls are safe. The result is the [plan](PLAN.md), with safety rules written before the code.
2. **Simulation first.** A simulated laptop reproduces heat, a stuck fan and sensors that stop answering, so failures can be tested without risk.
3. **Real laptop.** Sensors, keyboard zones and colors were then checked on the Dell G15 5515.
4. **Automatic checks.** Tests run on GitHub Actions on every change. GitHub also builds each download and signs a proof of where it came from.

It is written in Rust, with the window in [Slint](https://slint.dev).

## Build

You need [Rust](https://rustup.rs) with Microsoft's C++ tools.

```powershell
cargo build --release --locked
```

Then `.\install.ps1` installs the version you built.

## Contributing

Reports from other Dell G and Alienware laptops are the most useful help. The [contributing guide](.github/CONTRIBUTING.md) explains how to send one and how to change the code.

## Security

Protections, known limits and sources are in [docs/SECURITY.md](docs/SECURITY.md). Please report security issues [privately](https://github.com/RyanLucasC/FanSentry/security/advisories/new).

## What is next

A test of Custom in a game, and of the keyboard light effects on the laptop. After that, a fan curve. Details are in the [plan](PLAN.md).

## License

[MIT](LICENSE). The window uses [Slint](https://slint.dev) under its royalty-free license. The download includes the licenses of the other libraries.

Unofficial project, not affiliated with Dell. Dell, G15 and Alienware are trademarks of Dell Inc.
