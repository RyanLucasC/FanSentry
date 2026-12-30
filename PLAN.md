# FanSentry: plan

Lightweight open source temperature and fan monitor for Dell G and Alienware laptops, tested on the Dell G15 5515. Later, thermal profile switching with stuck fan protection.

**Status (2026-12-24):** Stages 1 to 3 work on the real laptop: terminal, tray and window, in English, Brazilian Portuguese and Spanish. One day of normal use is still missing. Stage 4 works in the simulator, and switching to G-Mode and back was tested once on the real laptop. AWCC was uninstalled from the maintainer's laptop on this date. On 2026-12-28 the maintainer approved a third mode, Custom, after measuring its boost on the laptop. Protections are in `docs/SECURITY.md`.

Name search on 2026-12-24: no program called FanSentry on the web or on GitHub. The Brazilian trademark office (INPI) was not checked yet (there is a software company called Sentry).

## 1. Goal

- Show temperature and fan speed using little memory and CPU.
- Warn when the fans get stuck.
- Offer the main Alienware Command Center features (section 10), one at a time and with protection.

**Out of scope:** overclocking, custom driver, direct access to the fan chip (EC), telemetry and network access.

No program can guarantee zero bugs. The goal is that a FanSentry failure never makes cooling worse.

## 2. What we know about the laptop

Measured in November 2026, with BIOS 1.32.0:

| Item | Value |
|---|---|
| Interface | WMI `root\WMI`, class `AWCCWmiMethodFunction` (requires administrator) |
| Fans | `0x32` (CPU) and `0x33` (GPU) |
| Sensors | `0x01` (CPU) and `0x06` (GPU) |
| Profiles | Only `0x97` (Balanced). G-Mode is `0xAB` and is not listed |
| Custom profile | `0x00`, used by AWCC |
| G-Mode | 5,000 / 4,700 RPM within 10 s |
| Balanced under load | 3,100 to 3,400 RPM, rises slowly |
| AWCC Custom under load | 4,100 / 3,700 RPM within 10 s |
| **Stuck** | 2,800 / 2,500 RPM fixed, with the CPU at 91 °C |

Restarting did not free the fans. Shutting down, unplugging the charger and holding the power button for 30 s did. Other owners freed theirs by toggling G-Mode, but that was not tested on this laptop.

## 3. Stack

| Part | Choice | Reason |
|---|---|---|
| Language | Stable Rust, MSVC target | Light, no runtime |
| WMI | `windows` crate (Microsoft) | Direct access, without PowerShell |
| Window | Slint 1.x | Native screens, no embedded browser, software rendering. Royalty-free license (requires crediting Slint in "About"); our code stays MIT |
| Tray | `windows` crate, directly | No other dependency needed |
| Settings | Windows registry, current user | Language, unit, appearance, alerts, lights, saved themes and game rules |
| History | Size-limited CSV | Opens in Excel, no database |
| Tests | `cargo test` + simulated hardware | Tests failures without touching the laptop |
| CI | GitHub Actions on Windows | Tests every change and builds the download |

## 4. Structure

```
fansentry/
  crates/
    fansentry-core/   plain rules: readings, validation, stuck fan detector, language
    fansentry-wmi/    the only part that talks to the hardware
    fansentry-lights/ keyboard light, the only part that talks to its controller
    fansentry-games/  game rules and the Windows power mode
    fansentry-sim/    simulated laptop for tests
    fansentry-cli/    terminal command
    fansentry-tray/   tray icon
    fansentry-ui/     Slint window, opened by the tray in another process
  docs/               security, brand and screenshots
```

The core depends on a reading interface (`trait`), not on WMI. So the same tests run on the simulator.

## 5. Safety rules

1. **Closed lists.** Up to Stage 3 the program only reads. The allowed readings are these method + operation pairs:
   - `Thermal_Information`: `0x02`, `0x03`, `0x04`, `0x05`, `0x09`, `0x0B`, `0x0C`
   - `GameShiftStatus`: only `0x02`. **Operation `0x01` of the same method toggles G-Mode**, so allowing by method name is not enough.

   From Stage 4 on, and only after the maintainer's approval, there are three commands, in a list of their own:
   - `Thermal_Control` `0x01`: only with the Balanced code the firmware lists, or `0xAB` (G-Mode).
   - `GameShiftStatus` `0x01`: at most once in each direction (going, and back to Balanced if that fails), always right after reading the state.
   - `Thermal_Control` `0x02`: the boost of one fan, only 0 or one of 13 steps of 17, from 51 to 255. Approved on 2026-12-28 with 85 and 102; on 2026-12-29 the maintainer asked for a choice for each fan. It adds to the speed the firmware chose, according to the [Linux documentation](https://docs.kernel.org/admin-guide/laptops/alienware-wmi.html).

   Writing an exact fan speed and selecting profile `0x00` (the Custom of AWCC) do not exist in the code.
2. **Validate every reading.** `0xFFFFFFFF` is an error. Impossible values show as "no reading", never as a number.
3. **Profiles come from the firmware.** Never assume `0xA0` exists.
4. **Errors are shown to the user.** No failure is silently ignored.
5. **Time limit** on WMI calls, outside the UI thread.
6. **Unknown model:** always read-only.
7. **Only the tray sends commands.** The window asks it through a Windows message, never through the registry. The mode of a game is the exception: the tray reads it from the saved rules, and only accepts one of the three modes.
8. **Every switch is read back.** If going to G-Mode stops halfway, it goes back to Balanced once. If the interface does not reply, nothing else is sent.
9. **No command** while an AWCC process runs, while the laptop sleeps, or in the first 10 s after it wakes up.

### Other models

Fans, sensors and profiles come from the firmware, with codes from the public Linux documentation. A missing G-Mode or GPU item is not an error; a missing CPU item is. With two fans for the same part, the slowest counts. Tested only in simulation (`crates/fansentry-sim/tests/models.rs`), until owners send reports.

## 6. Stuck fan detector

Initial values, to be calibrated with the real history:

- **Suspected:** CPU at 85 °C or more **and** CPU fan below 3,000 RPM for 20 s. Once suspected, only cooling below 80 °C or the fan speeding up restarts the count.
- **Stopped (G15 5515 only):** CPU at 75 °C or more **and** CPU fan at 0 RPM for 10 s. Once suspected, only cooling below 70 °C or the fan turning restarts the count.
- **Not stuck:** fan stopped while the laptop is cool.
- **No reading** for several attempts also raises an alert.

On other models the speed limit is 40% of the maximum the firmware reports (1,000 RPM if it reports none). This is a guess against false alarms, not a measurement. With two CPU fans, the smaller maximum counts. In Quiet, Cool, Low power and the Custom of AWCC (`0x00`) the limit is 1,000 RPM, because those profiles slow the fan on purpose.

Up to Stage 3 it **only warns and records**. For what it does about a slow or stopped fan, see Stage 4. Whether that frees the fan was not tested on this laptop.

## 7. Stages

### Stage 1: terminal reading
- [x] Core, simulator and tests first
- [x] `fansentry status` and `fansentry record`, on the simulator and on the laptop
- [x] Compare with AWCC, idle and under load (CPU only; a game is still missing)

Measured on 2026-12-24, with the AWCC Custom profile:

| Situation | FanSentry | AWCC |
|---|---|---|
| Light use | CPU 70 °C, GPU 55 °C, 3,800 / 3,300 RPM | 70 °C, 55 °C, 90% / 84% |
| CPU under load | CPU 91 °C, GPU 59 °C, 3,800 / 3,200 RPM | 91 °C, 59 °C, 90% / 82% |

The firmware reports maximums of 4,200 / 3,900 RPM, and AWCC computes its percentage from them. G-Mode goes beyond that (5,000 / 4,700).

### Stage 2: tray
- [x] Temperature and speed in the tray, alerts and history, on the simulator and on the laptop (stuck fan alert only on the simulator)
- [ ] Handle suspend, resume and screen lock (tested with simulated messages; a real suspend is missing)
- [x] Simulated week: 302,400 readings, 56 stuck fans reported within 30 s, no false alarm (`crates/fansentry-sim/tests/week.rs`)
- [ ] One day of use alongside AWCC, with a game and a suspend

Goals: CPU near 0% and less than 20 MB of RAM. The real tray uses 32 MB, of which 3.4 MB are private to the program.

### Stage 3: window
- [x] Home screen in Slint, still read-only (simulator and laptop)
- [x] Animations paused while the window is minimized (0 ms of CPU in 5 s)
- [x] English, Brazilian Portuguese and Spanish, following Windows, with a choice in Settings
- [x] Settings: language, °C or °F, history folder and detected model
- [x] Open with Windows, off by default (the task was only checked by Windows without creating it; turning it on in the installed copy is missing)
- [x] Stress: 60 s of full CPU on the real laptop (91 °C at most, 4,000 RPM, no false alarm) and 1,632 setting changes in a minute with no memory growth
- [x] Summary of the last 24 hours, and chart of 10 minutes, 1 hour or 24 hours
- [x] High temperature warning with no notification and no sound: the number turns gold in the tray icon and in the window. Off by default
- [x] Automatic, light or dark colors, and optional temperature in the tray icon
- [x] Maximized window, with the title bar and the taskbar in sight: maximize button, the button in the corner or F11, in the simulator (it covered the whole screen until 0.5.2)
- [x] Compact window, always on top. A stuck fan brings the full window back
- [x] Home bar in two groups, pages and window controls, filled and with no outline, in the simulator
- [x] The stuck fan is explained only in a closed card in Settings, so it does not look like a common event. A real alert still shows at once, on the home screen
- [ ] Respect the Windows option to reduce animations (done, not verified)

### Stage 4: modes, only after the maintainer's approval

The items below are written and pass in the simulator (`crates/fansentry-sim/tests/modes.rs` and `monitor.rs`). A box is ticked only after the check it describes. The maintainer approved the first two commands on 2026-12-24 and made the first switch on the laptop, both ways:

| Moment | Result |
|---|---|
| Balanced, before | 3,100 / 2,800 RPM, CPU at 78 °C |
| G-Mode | Confirmed by the next reading; 4,000 RPM after 10 s and 5,000 after 16 s; GPU fan at 4,700 after 26 s |
| Back to Balanced | Confirmed by the next reading; 3,100 / 2,900 RPM after 24 s |

For about 6 s after each switch the firmware reports 0 RPM for both fans. The next numbers (4,900 RPM on the way back) suggest that they did not stop.

- [x] Balanced and G-Mode, checking the result after each switch. G-Mode also checks that the CPU fan reaches 4,000 RPM within 20 s
- [x] Measure the boost on the laptop, with the maintainer watching (2026-12-28, table below)
- [x] Custom mode: the firmware's Balanced with a boost of 85, or 102 while the laptop is warm (CPU at 80 °C or more, or graphics card at 68 °C or more, for 10 s), and 85 again after 30 s with the CPU at 70 °C or less and the graphics card at 65 °C or less (seen on the laptop on 2026-12-28, raised by the CPU; the graphics card limit only passes in the simulator)
- [ ] Custom in a game and under heavy load, on the laptop. To find out: whether the firmware adds its own speed to the boost when warm
- [ ] Start in Custom: an option, off by default. When the tray opens up to 5 minutes after the sign-in, Custom comes on at the first reading, over Balanced or G-Mode, once. Not after a crash, nor when FanSentry is opened later (passes in the simulator)
- [ ] Speed of Custom chosen by the person, for each fan, from 51 to 255 (default 85). While warm, one step more and at least 102. A fan at 0 RPM is started with at least 85 (passes in the simulator)
- [ ] Boosts above 102 on the laptop
- [ ] The boost after sleep, on the laptop. While FanSentry runs in Custom, it sets the boost again if it is gone (passes in the simulator)
- [ ] A failure shows in the window, in the tray menu and in a notification
- [ ] No command while AWCC is open. It still matters to other users, although this laptop no longer has AWCC
- [ ] Option to turn G-Mode on if a fan stays slow, on by default since 2026-12-24, back to the previous mode when the CPU cools down (on the laptop on 2026-12-25 the fan sped up all three times; going back to Custom only passes in the simulator)
- [ ] Cool a hot CPU: above 90 °C for 10 s in Balanced or Custom, turn G-Mode on; at 70 °C or less for 30 s, go back to the previous mode. On by default, asked for by the maintainer on 2026-12-24 (passes in the simulator, not seen on the laptop)
- [ ] Get a stopped CPU fan going again: after 6 s at 0 RPM in Balanced, turn Custom on and, if it stays at 0 RPM, G-Mode. The one that came on stays until the person chooses another mode. At any temperature, on by default (G-Mode worked all 3 times on the laptop; Custom first passes in the simulator)
- [ ] Graphics card fan at 0 RPM: same help as the CPU fan, and an alert of its own. In 15,000 readings it never went below 1,900 RPM while the CPU fan was turning. No limit for a slow one yet: the card never passed 71 °C in the history (passes in the simulator)
- [ ] Emergency hibernation, on by default: a fan at 0 RPM for 45 s at 75 °C or more, or the CPU at 98 °C or more for 10 s, then a 60 s countdown with a button to cancel. Asked for by the maintainer on 2026-12-24 (countdown and cancel pass in the simulator; the real hibernation is missing)
- [ ] Cooling report: compares the CPU temperature of the last 14 days with the first 14 days of use, for the same mode and CPU use, plugged in and with the graphics card idle. 7 °C hotter suggests a cleaning. "I cleaned it" starts over. The room temperature is not known and may change it (needs weeks on the laptop)
- [ ] Watchdog in a separate process, which opens the tray again if it crashes, at most 3 times per hour
- [ ] Leave the Custom profile (`0x00`) that AWCC may have left on, by choosing Balanced
- [x] Test on the laptop, with the maintainer present
- [x] Do not show those 0 RPM as if the fans had stopped: for at most 10 s the speed reads "adjusting" (simulator)
- [x] Measure the background memory again with the watchdog (3.5 + 2.1 MB for 1 minute on the installed copy) and correct the comparison in the READMEs

**Balanced is slow to react (2026-12-24):** with the CPU between 85 and 93 °C, the fan stayed at 2,800 RPM for about 3 minutes before going to 3,100, and at 2,000 RPM for about 1 minute earlier that day. FanSentry showed the stuck fan alert each time, and it went away by itself. To decide with more days of history: whether the 20 s limit is too short for this laptop. Until then the option that turns G-Mode on by itself would also act in these cases.

**Fans at 0 RPM after turning the laptop on (2026-12-24):** twice that day, in Balanced, both fans read 0 RPM for almost 3 minutes and came back by themselves.

| Laptop turned on | 0 RPM | CPU | GPU |
|---|---|---|---|
| 16:23:52 | 16:25:07 to 16:27:57 | 65 °C, up to 87 | 48 to 63 °C |
| 21:06:33 | 21:08:11 to 21:10:53 | 66 °C, up to 91 | 50 to 65 °C |

Both times Windows had started through Fast Startup, about 75 to 100 s earlier. [Owners report something similar](https://www.dell.com/community/en/conversations/inspiron/dell-g15-5515-firmware-issues/6790fae60f992710fc06fedf): the fan drops to 0 RPM or a low speed, stops following the temperature, and only G-Mode on and off gets it going. In 15,000 readings Balanced never went below 2,000 RPM otherwise, so FanSentry now acts after 6 s at 0 RPM from 60 °C, before the alert.

They most likely really stopped: the graphics card warmed up the whole time, and the CPU fell from 91 to 80 °C in about 13 s when the fans came back. The maintainer noticed the heat too. The cause is not known. FanSentry had sent no command. The old rule took 2.5 minutes to alert, so there is now a rule for a stopped fan. Replayed over the 14,000 readings of that day, it matches only those two periods.

**Third start with stopped fans (2026-12-25):** again after Fast Startup. The fans stopped at 02:17:48 with the CPU at 66 °C. Balanced sent again at 02:17:54 did not help; G-Mode at 02:18:05 got them going in about 6 s. Balanced came back at 02:18:54 and they stopped 24 s later, at 53 °C, until G-Mode came on at 02:20:19. The CPU had gone from 56 to 78 °C in 4 s. So the maintainer approved acting at any temperature and not going back to Balanced by itself after a stopped fan. It was not known then whether 0 RPM in Balanced on a cool laptop is normal for this firmware. The measurements of 2026-12-28 below suggest that it is.

**With AWCC the fans never stopped (checked on 2026-12-25):** the maintainer pointed this out, and the history agrees. In about 8,000 readings with the AWCC Custom profile, on 2026-12-24 from 08:40 to 13:11, the CPU fan stayed between 3,400 and 4,000 RPM, even at 55 °C, and never read 0. AWCC was uninstalled around 13:14, and every stop came later, in Balanced. So Balanced without AWCC is the likely trigger, not a broken fan. AWCC most likely kept them turning with a boost, but that was not seen. Limits: those 4.5 hours have no start of the laptop.

**Why the fans stop in Balanced (2026-12-28):** it follows the graphics card, not the start of the laptop. In the history from 2026-12-24 to 2026-12-28, after leaving G-Mode for Balanced:

| Graphics card | Both fans |
|---|---|
| 41 to 45 °C | Stopped in 4 of 4 times |
| 49 °C or more | Kept turning in 30 of 30 |

They stop about 24 s after the switch, even if the CPU is warm, and came back by themselves only with the graphics card near 64 °C. So 0 RPM with a cool graphics card looks like how this Balanced works. Dell does not document it, and nothing between 45 and 49 °C was seen.

**Boost measured on the laptop (2026-12-28),** with the maintainer watching. Each trial ended in G-Mode.

| Profile | Boost, out of 255 | CPU / graphics card fan |
|---|---|---|
| `0x00` (Custom of AWCC) | 0 | Both at 0 RPM after 24 s, graphics card at 43 °C |
| `0x00`, then Balanced: same speeds | 102 | 4,200 / 3,900 RPM |
| | 77 | 3,200 / 3,000 RPM |
| | 51 | 2,100 / 1,900 RPM |
| | 26 | 1,000 / 1,000 RPM |

No fan stopped with a boost, with the graphics card between 44 and 54 °C. The boost works the same over Balanced, so the app never needs profile `0x00`. The 85 of Custom was chosen between 77 and 102 for about 3,500 RPM.

**Custom in the app (2026-12-28):** the first time on the laptop, from G-Mode with the graphics card at 48 °C, the fans slowed down in about 20 s and held 3,800 / 3,600 RPM, 300 more than expected. No stop in 35 minutes. While the CPU was busy with a build and at 85 to 89 °C, the app raised the boost to 102 by itself (4,200 / 3,900 RPM), and brought 85 back about 30 s after the CPU cooled down.

Not tested:
- Custom in a game or under heavy load.
- Whether the firmware adds its own speed to the boost on a warm laptop. That is why FanSentry raises the boost itself.
- Whether the boost survives sleep.

**Turned on with Fast Startup (2026-12-28, 18:22):** the boost was gone and both fans were at 0 RPM in Balanced, with the graphics card at 39 °C. After 6 s FanSentry turned Custom on, and both fans were at 2,600 RPM within 6 s and at 3,500 / 3,300 RPM after 15 s. So a boost starts a stopped fan, and does not survive turning the laptop off. The maintainer then asked for Custom to come on by itself at every start.

**Help for a stopped fan:** the maintainer asked for the program to get the fans going by itself, with G-Mode only as the second option. The first option was sending Balanced again, which never helped. Since 0.6.0 it is Custom. If the fan stops again within 10 minutes, G-Mode comes at once, and after 4 tries there is only one every 10 minutes.

**Change to the watchdog:** the first plan had it turn G-Mode on if the main program died. In Stage 4 the firmware drives the fans in every mode, so a crash leaves the mode as it was. In Custom the boost also stays at its last level, over the firmware's Balanced, and is not raised until the tray is open again. The watchdog only reopens the tray, and the tray acts on a stuck fan if the option is on. This way a single process sends commands. Stage 5 must review this, because a custom curve depends on the program being alive.

**Known limit:** if Dell's own interface stops replying, the watchdog cannot act either. In that case it warns to shut down.

### Stage 5: custom curve, the riskiest part

The Custom mode of Stage 4 is not this: it has one boost chosen by the person, and a higher one while the laptop is warm. A full curve, chosen by the person, is still in the future.

- [ ] A new approval, after Stage 4 has run well for at least two weeks
- [ ] A minimum speed the curve never goes below, calibrated on the laptop
- [ ] Back to Balanced on exit, suspend, screen lock or error
- [ ] Review the watchdog: if the program dies with a curve on, reopening it is not enough

### Stage 6: lights, games and extras
- [x] Keyboard lights (`187C:0550`) by zone, off by default: color wheel, RGB, brightness and effects, in the simulator
- [x] More for the keyboard, in the simulator: seven effects, three speeds (at most one change per second), twelve ready colors, button to turn the lights off, dim or off on battery, and up to four named themes
- [x] Keyboard zones of other models, in the simulator: read from the description AWCC leaves in `ProgramData`, or the G15 5515 by name. Without four known zones, nothing is sent and the page says so. Per-key keyboards are not supported
- [x] CPU, graphics card and memory usage, in the simulator: standard Windows counters, only while the window is open and not minimized. The tray does not measure it and the history does not keep it
- [x] A laptop that reports no graphics card items says so in the window, in the simulator
- [x] First run on the laptop, with the maintainer watching: order of the zones and colors (`cargo run -p fansentry-lights --example identify_zones -- --yes`)
- [ ] On the laptop: flicker and conflict with AWCC
- [x] On the laptop: which zone ids the controller uses. Confirmed on the 5515 on 2026-12-24: 0x08 to 0x0B, from left to right; 0x00 to 0x03 and 0x10 to 0x13 change nothing
- [x] A drawing of the laptop to choose the part of the keyboard, in the simulator
- [ ] On the laptop: the new effects, lights on battery, and usage numbers compared with Task Manager. Zones of other models need reports from owners
- [x] Per-game rules: light, Windows power mode and compact window, in the simulator
- [x] Fan mode for each game, with the previous mode back after it, in the simulator (asked for by the maintainer on 2026-12-29)
- [ ] Fan mode with a real game
- [ ] Per-game rules with a real game and the real power mode (it needs the Balanced power plan)
- [x] Temperatures over the game: compact window that does not take the focus. It may not appear over exclusive full screen
- [ ] G key

Ideas from AWCC, set aside for now:
- [ ] Time played and session summary
- [ ] Keyboard shortcut for the compact window
- [ ] Launch a game from FanSentry
- [ ] FPS (needs a separate study)

### Publishing
- [x] README with risks and tested models
- [x] Executable built by GitHub Actions, with SHA-256 and provenance attestation
- [ ] Check the name at INPI
- [ ] Sign the executable

## 8. Relation to other projects

**No code is copied.** Some ideas came from studying nullware and were rewritten from scratch: direct WMI from Rust and not writing fan speeds. FanSentry differs in taking profiles from the firmware, showing errors, having a simulator and tests from the start, and never disabling Dell services.

## 9. Open source

- **License:** MIT.
- No code from tcc-g15, which is GPL-3.0.
- "Dell" and "Alienware" only appear in descriptions, always as "unofficial".

## 10. AWCC features in FanSentry

| AWCC feature | In FanSentry | Stage |
|---|---|---|
| Temperature and speed | Home screen, with history | 1 to 3 |
| Thermal profiles and G-Mode | Three modes in one click: Balanced, Custom and G-Mode | 4 |
| Fan curve | Editor with a safe minimum | 5 |
| Lights (AlienFX) | Color per zone, brightness, effects and saved themes | 6 |
| Library and per-game profiles | List of rules: game and mode | 6 |
| In-game information (overlay) | Temperature and speed | 6 |
| Power | Optional switch of the Windows power mode | 6 |
| Overclocking | **No:** high risk and little gain on a laptop that already runs hot | – |
| Macros and Alienware peripherals | **No** | – |
| Stuck fan alert | **New** | 2 |

## 11. Languages

English, Brazilian Portuguese and Spanish. The history file and the command names are always in English.

## 12. Screens

- **The first screen answers one question:** is the cooling fine?
- **A problem comes with an action:** the stuck fan alert says what to do.
- **One accent color (gold) for the current value and another (red) only for a problem.** No neon, gradient or ornament.
- **Animations have a purpose:** the opening shows the mark becoming the dial, the dial spins with the fan speed, numbers run up to the new value and the contents of a page slide in from the right, away from the back arrow, over a background that covers the previous page at once.
- **Keyboard and screen reader** work on every control.

## References

- https://github.com/seerge/g-helper
- https://github.com/Rem0o/FanControl.Releases
- https://github.com/BartoszCichecki/LenovoLegionToolkit
- https://docs.kernel.org/wmi/devices/alienware-wmi.html
- https://github.com/T-Troll/alien-tools/issues/485
- https://github.com/AlexIII/tcc-g15
- https://github.com/Raiden1718x/nullware
