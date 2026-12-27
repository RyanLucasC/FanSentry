Temperature and fan monitor for Dell G and Alienware laptops. On the Dell G15 5515 it can also switch between Balanced and G-Mode, when you choose to. On other models it only reads. In English, Brazilian Portuguese and Spanish.

**New in 0.5.3:**

- **A cleaner home bar.** Summary, Games, Lights and Settings on the left, the compact window and maximize on the right. The two icons say their name under the mouse.
- **Maximize keeps the taskbar.** The maximize button and F11 now keep the title bar and the taskbar in sight, instead of covering the whole screen.
- **"The CPU is hot" on the home screen**, when it stays at 90 °C or more, even with the fans responding.
- **One switch for the automatic protection** in Settings, with the details of each one inside.
- **Clearer alerts:** the icon near the clock now says which fan stopped, instead of only that something is stuck.

The rules that control the fans did not change.

**Added in 0.5.2**, all on the G15 5515 only:

- **A stopped fan gets help.** If either fan stays at 0 RPM for 6 seconds in Balanced, FanSentry sends Balanced again and, if that is not enough, turns G-Mode on, which stays until you choose Balanced. On the maintainer's laptop G-Mode got both fans going, twice. The current rules were only tested in simulation.
- **A hot CPU or a slow fan turns G-Mode on.** Above 90 °C for 10 seconds, or with the alert for a slow CPU fan. Balanced comes back after 30 seconds at 70 °C or less.
- **Emergency hibernation.** If a fan stays stopped with the laptop hot, or the CPU stays at 98 °C or more, FanSentry counts 60 seconds and hibernates the laptop. You can cancel. **The real hibernation was not tested yet.**
- **An alert for the graphics card fan** when it stops.
- **A cooling report** in Summary. After about 14 days of use, it compares the temperature with the first days and says if the laptop may need cleaning.

The three protections are **on by default** and can be turned off in Settings. With Alienware Command Center open, FanSentry does not change the mode. It can still hibernate in an emergency.

**Added in 0.5.1:**

- Balanced and G-Mode, in the window and in the tray menu, only on the G15 5515. Each change is checked and a failure is shown. It was tested once on the real laptop, in both directions. The failures were only tested in simulation.
- A small process opens FanSentry again if it crashes.
- The maximize button of the title bar works.
- Fixes from a review of the whole project. FanSentry connects again by itself if Dell's interface restarts, and closes in an orderly way when updated or removed.

**Already in 0.4:** animated opening, summary of the last 24 hours, longer charts, a compact window that stays on top, a larger window with F11, light and dark colors, and the temperature in the tray icon. FanSentry can also open with Windows and show in gold, without notifications, when the CPU passes the temperature you choose (both off by default). The window also shows CPU, graphics card and memory usage. Laptops without some sensors no longer look like they have a failed reading.

**Experimental:** colors for the laptop keyboard, by zone, and profiles that change the light, the Windows power mode and the compact window when a game opens. The keyboard light has seven effects, three speeds, twelve ready colors and up to four saved themes, and can dim or turn off on battery. It is off by default. The zones and colors were confirmed on the Dell G15 5515; the effects, the game profiles and other models were only tested in simulation. If FanSentry does not know the keyboard zones of the laptop, it sends nothing and says so. Keyboards with a light for each key are not supported.

**Install:** download the `.zip`, extract everything, open PowerShell in the extracted folder and run:

```powershell
powershell -ExecutionPolicy Bypass -File .\install.ps1
```

The executable is not digitally signed, so Windows may show "Unknown publisher". To check that the file came from this repository:

```powershell
gh attestation verify FanSentry-0.5.3-windows-x64.zip --repo RyanLucasC/FanSentry
```

Tested on real hardware only on the Dell G15 5515; other models only in simulation. Limits are in the [README](https://github.com/RyanLucasC/FanSentry#install).

Instruções em português: [README.pt-BR.md](https://github.com/RyanLucasC/FanSentry/blob/main/README.pt-BR.md)
