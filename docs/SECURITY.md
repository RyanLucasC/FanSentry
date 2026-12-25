# FanSentry security

This page describes the code in this repository. Switching modes exists since version 0.5.1; older ones only read the fans. It was tested once on a real Dell G15 5515, in both directions. The failures were only tested in simulation.

Windows only allows administrators to read the fans. So the main risk is not the internet (the program uses no network): it is another program on the computer using FanSentry to gain administrator rights.

## Protections

| Risk | Protection |
|---|---|
| Sending a command to the fans by mistake | Closed list in the code: 8 readings and 2 commands, "activate a profile" (only the Balanced the firmware lists, or G-Mode) and "toggle Game Shift". No command writes a fan speed or selects Custom, so the firmware always drives the fans. Only on the tested model |
| Toggling G-Mode the wrong way | The firmware only offers a toggle. It is sent right after reading the current state, at most once in each direction: going, and back to Balanced if that fails |
| A switch that fails or stops halfway | Every switch is read back, and a failure is shown. A switch to G-Mode that stops halfway goes back to Balanced, once. "Exit" waits up to 10 s for a switch to end, and a Windows shutdown up to 4 s. If Dell's interface does not reply, nothing else is sent, not even later, until the late command ends. G-Mode also shows a warning if the CPU fan does not reach 4,000 RPM within 20 s |
| Another program asking for a mode | Only the tray sends commands. The window asks it through a Windows message, which Windows blocks from programs that are not running as administrator. The request never goes through the registry. The window only talks to the tray that opened it, so another program cannot pose as the tray |
| Two programs commanding the fans | No command while any Alienware Command Center process is running |
| Commands while the laptop sleeps or wakes up | None is sent while it sleeps or in the first 10 s after it wakes up. A switch under way stops before its next command; the window then shows that the change was not confirmed |
| Damaging the keyboard light | Off by default. Only temporary colors exist in the code: no command that saves to the controller, resets it or changes its firmware. The device must match by maker, model, usage and report sizes. After three failures it stops until you choose another light or the laptop wakes up. There are at least 30 seconds between attempts after a failure, except right after waking up |
| Forged keyboard description in `ProgramData` | Any user can add files to that folder. Its place is asked from Windows, not read from a variable. FanSentry only reads a real file, not a link, that belongs to Windows or to the administrators. It can only choose one of the fixed zone sets in the code, and has a size limit. Without four known zones, nothing is sent |
| Another program changing the saved settings | Any program of the same user can write them, so they are read with size limits and in a strict format, including the keyboard themes. Nothing saved is opened or run. Such a program could change the language, the unit, the heat warning or the keyboard light, add a game rule that changes the Windows power mode or opens the compact window, or turn on or off the four options that act on a slow or stopped fan or on a hot CPU, including the emergency hibernation. At worst, the fans get louder or that help does not come. The alert still shows |
| Hibernating without need | Only on the tested model, after a new reading confirms the danger at the end of a 60 s countdown with a button to cancel. Without readings it never hibernates. Canceling holds for 10 minutes. It never shuts down or restarts, so nothing open is lost |
| Tampered cooling file | `health.csv` has the same care with links as the history, a size limit, and rows with impossible values are ignored. At worst, the hint to clean the fans is wrong |
| Anti-cheat of games | FanSentry asks Windows which program is in front, which ones are running and the path of each. It never reads the memory of a game or changes it. The name shown in Games comes from the `.exe` file, when you add it |
| Swapping the `.exe` for another one | Installed in `Program Files` (`install.ps1`). While it runs, the file is locked against swapping |
| Fake library next to the program | Libraries are only loaded from `System32` |
| Redirecting the history file | The place comes from the user profile Windows keeps, not from `LOCALAPPDATA`, which any program of the same user can change. The FanSentry folder and the file must not be links, and the folder is held while the file is open |
| Tampered or huge history | At most the last 3 MB of each file are read, row by row, and invalid rows are ignored. The file is limited to 3 MB, plus one previous file. It can reach twice that while another program keeps it open |
| Opening the history folder as administrator | Opened through Windows Explorer, with a full path |
| Opening with Windows without a prompt | Off by default. Only the copy in `Program Files` can turn it on, through a scheduled task that only administrators can change |
| Opening the download page | Done by the Windows desktop, as the regular user. FanSentry itself makes no connection |
| Hooks from other programs | Legacy Windows extension points are disabled in the process |
| Memory flaw | Rust, with CFG, CET, ASLR and DEP. `unsafe` only in calls to Windows |
| Dell's interface frozen | 5 s limit per call; new attempts are spaced further and further apart |
| FanSentry crashes | A separate process opens the tray again, at most 3 times per hour, and then says so. It sends no command to the fans, which stay with the firmware. A crash in the middle of a switch can leave the laptop between the two modes: choosing one of them again fixes it |
| Monitor stopped with old numbers on screen | A watchdog replaces the numbers with "No reading" within about 1 minute |

## Known limits

- The executable is not digitally signed: Windows may show "Unknown publisher".
- The window also runs as administrator. Ideally only the reader would.
- The installer runs from the folder you extracted. Download it only from this repository. A malicious program already running as your user could swap the files before you confirm the administrator prompt. Only a signed executable solves this.
- A program of the same user can hold the name FanSentry uses to know it is already open, and so keep it from opening.
- A malicious program that is already administrator can do anything, including fooling FanSentry.
- If the firmware reports numbers that are wrong but possible, FanSentry cannot tell.
- For a slow CPU fan on the G15 5515, FanSentry turns G-Mode on and goes back to Balanced when the CPU cools down. For either fan at 0 RPM on the G15 5515, in Balanced, FanSentry sends Balanced again and then G-Mode, which stays on until the person chooses Balanced. Both can be turned off in Settings. On the real laptop G-Mode got the fans going twice; Balanced did not, the one time it was seen. The laptop still depends on Dell's own heat protection.
- Above 90 °C in Balanced on the G15 5515, FanSentry turns G-Mode on, and Balanced again at 70 °C, unless this is turned off in Settings. If it is closed or crashes in between, G-Mode stays on: louder, but not hotter.
- If Dell's interface stops replying, FanSentry can neither read nor switch.
- If the interface stops replying in the middle of a switch, the mode is unknown until the next reading.

## Publishing

- [x] Run `cargo audit` on every change, in GitHub Actions
- [x] Build with `--locked` on GitHub's servers and publish the SHA-256 and the provenance attestation
- [ ] Sign the executable
- [ ] Split the reader (administrator) from the window (regular user)

## Sources

- [Library security, Microsoft](https://learn.microsoft.com/windows/win32/dlls/dynamic-link-library-security)
- [How Microsoft triages planted libraries](https://www.microsoft.com/en-us/msrc/blog/2018/04/triaging-a-dll-planting-vulnerability)
- [RedirectionGuard, Microsoft](https://www.microsoft.com/en-us/msrc/blog/2025/06/redirectionguard-mitigating-unsafe-junction-traversal-in-windows)
- [Link attacks, Zero Day Initiative](https://www.zerodayinitiative.com/blog/2024/7/29/breaking-barriers-and-assumptions-techniques-for-privilege-escalation-on-windows-part-1)
- [AWCC flaws fixed in 2026, Dell](https://dell.com/support/kbdoc/en-us/000501384/dsa-2026-334-security-update-for-dell-alienware-command-center-6-x-for-multiple-vulnerabilities)
