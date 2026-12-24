# FanSentry security

Windows only allows administrators to read the fans. So the main risk is not the internet (the program uses no network): it is another program on the computer using FanSentry to gain administrator rights.

## Protections

| Risk | Protection |
|---|---|
| Sending a command to the fans by mistake | The code only knows 8 readings. The control commands do not exist in it |
| Damaging the keyboard light | Off by default. Only temporary colors exist in the code: no command that saves to the controller, resets it or changes its firmware. The device must match by maker, model, usage and report sizes. After three failures it stops, and there are at least 30 seconds between attempts after a failure |
| Forged keyboard description in `ProgramData` | Any user can add files to that folder. FanSentry only reads a real file, not a link, that belongs to Windows or to the administrators. It can only choose one of the fixed zone sets in the code, and has a size limit. Without four known zones, nothing is sent |
| Another program changing the saved settings | Any program of the same user can write them, so they are read with size limits and in a strict format, including the keyboard themes. Nothing saved is opened or run. Such a program could turn the keyboard light on or change its colors, and nothing more |
| Anti-cheat of games | FanSentry asks Windows which program is in front, which ones are running and the path of each. It never reads the memory of a game or changes it. The name shown in Games comes from the `.exe` file, when you add it |
| Swapping the `.exe` for another one | Installed in `Program Files` (`install.ps1`). While it runs, the file is locked against swapping |
| Fake library next to the program | Libraries are only loaded from `System32` |
| Link that redirects the history file | The FanSentry folder and the file must not be links, and the folder is held while the file is open |
| Tampered or huge history | At most the last 3 MB of each file are read, row by row, and invalid rows are ignored. The file is limited to 3 MB, plus one previous file |
| Opening the history folder as administrator | Opened through Windows Explorer, with a full path |
| Opening with Windows without a prompt | Off by default. Only the copy in `Program Files` can turn it on, through a scheduled task that only administrators can change |
| Opening the download page | Done by the Windows desktop, as the regular user. FanSentry itself makes no connection |
| Hooks from other programs | Legacy Windows extension points are disabled in the process |
| Memory flaw | Rust, with CFG, CET, ASLR and DEP. `unsafe` only in calls to Windows |
| Dell's interface frozen | 5 s limit per call; new attempts are spaced further and further apart |
| Monitor stopped with old numbers on screen | A watchdog replaces the numbers with "No reading" within about 1 minute |

## Known limits

- The executable is not digitally signed: Windows may show "Unknown publisher".
- The window also runs as administrator. Ideally only the reader would.
- The installer runs from the folder you extracted. Download it only from this repository. A malicious program already running as your user could swap the files before you confirm the administrator prompt. Only a signed executable solves this.
- A program of the same user can hold the name FanSentry uses to know it is already open, and so keep it from opening.
- A malicious program that is already administrator can do anything, including fooling FanSentry.
- If the firmware reports numbers that are wrong but possible, FanSentry cannot tell.
- The alert is only an alert. The laptop still depends on Dell's own heat protection.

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
