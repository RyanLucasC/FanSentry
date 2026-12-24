Temperature and fan monitor for Dell G and Alienware laptops. On the Dell G15 5515 it can also switch between Balanced and G-Mode, when you choose to. On other models it only reads. In English, Brazilian Portuguese and Spanish.

**New in 0.5.1:**

- Balanced and G-Mode, in the window and in the tray menu, only on the G15 5515. Each change is checked and a failure is shown. It was tested once on the real laptop, in both directions. The failures were only tested in simulation.
- An option, off by default, to turn G-Mode on once if the CPU fan gets stuck. Only tested in simulation.
- A small process opens FanSentry again if it crashes.
- The maximize button opens full screen.
- Fixes from a review of the whole project. FanSentry connects again by itself if Dell's interface restarts, and closes in an orderly way when updated or removed.

**Already in 0.4:** animated opening, summary of the last 24 hours, longer charts, a compact window that stays on top, full screen with F11, light and dark colors, and the temperature in the tray icon. FanSentry can also open with Windows and show in gold, without notifications, when the CPU passes the temperature you choose (both off by default). The window also shows CPU, graphics card and memory usage. Laptops without some sensors no longer look like they have a failed reading.

**Experimental:** colors for the laptop keyboard, by zone, and profiles that change the light, the Windows power mode and the compact window when a game opens. The keyboard light has seven effects, three speeds, twelve ready colors and up to four saved themes, and can dim or turn off on battery. It is off by default. The zones and colors were confirmed on the Dell G15 5515; the effects, the game profiles and other models were only tested in simulation. If FanSentry does not know the keyboard zones of the laptop, it sends nothing and says so. Keyboards with a light for each key are not supported.

**Install:** download the `.zip`, extract everything, open PowerShell in the extracted folder and run:

```powershell
powershell -ExecutionPolicy Bypass -File .\install.ps1
```

The executable is not digitally signed, so Windows may show "Unknown publisher". To check that the file came from this repository:

```powershell
gh attestation verify FanSentry-0.5.1-windows-x64.zip --repo RyanLucasC/FanSentry
```

Tested on real hardware only on the Dell G15 5515; other models only in simulation. Limits are in the [README](https://github.com/RyanLucasC/FanSentry#before-you-install).

Instruções em português: [README.pt-BR.md](https://github.com/RyanLucasC/FanSentry/blob/main/README.pt-BR.md)
