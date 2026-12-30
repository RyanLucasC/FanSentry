Temperature and fan monitor for Dell G and Alienware laptops. On the Dell G15 5515 it can also switch between Balanced, Custom and G-Mode, when you choose to, when a game you set up opens or closes, or when a fan or the heat needs it. On other models it only reads. In English, Brazilian Portuguese and Spanish.

**New in 0.8.0:**

- **Fan mode for each game**, on the G15 5515 only: choose Balanced, Custom or G-Mode for a game in the Games page. It comes on with the game. The previous mode comes back about 15 seconds after you leave the game, or right after the game closes. If you change the mode during the game, or FanSentry changes it for a stopped fan, that mode stays. Only tested in simulation.
- **The laptop in the page of the keyboard light was drawn again:** real keys with lit letters, and light that spreads over the metal and the screen.

**Added in 0.7.0:**

- **Choose the speed of Custom**, in the new Fans page: one slider for each fan, or both together, and three ready choices. On the G15 5515 only. The lowest choice still keeps the fans turning, and a warm laptop always gets more.
- **A new page for the keyboard light:** a drawing of the laptop, lit with your colors. Click a part of the keyboard to color only that part.

Speeds above 40% were only tested in simulation.

**Added in 0.6.1**, on the G15 5515 only:

- **Start in Custom**, a new option in Settings, below Open with Windows. Custom then comes on by itself when you turn the laptop on. It is off until you choose it.
- **Custom starts a stopped fan:** seen on the maintainer's laptop, right after turning it on, with both fans at 0 RPM.

**Added in 0.6.0**, all on the G15 5515 only:

- **Custom, a third mode**, next to Balanced and G-Mode, in the window and in the tray menu. It is the laptop's Balanced plus a boost, so the fans never stop: about 3,800 RPM, and about 4,200 while the laptop is warm. It is not the Custom profile of Alienware Command Center.
- **Why:** on the maintainer's laptop, Balanced stops both fans while the graphics card is cool.
- **A fan that stops in Balanced now turns Custom on**, which stays until you choose another mode. Before, FanSentry sent Balanced again, which never helped. If the fan stays at 0 RPM, G-Mode comes on.
- **After cooling a hot CPU with G-Mode**, FanSentry goes back to the mode you had, Balanced or Custom.

**What was tested:** the boost was measured on the real laptop with the graphics card between 44 and 54 °C, and no fan stopped.

**What was not tested:**

- Custom in a game or under heavy load, and whether the laptop adds its own speed to the boost when it is warm. FanSentry raises the boost itself for that reason.
- Whether the boost survives sleep. It is lost when the laptop is turned off. While FanSentry is running, it sets the boost again.

**Good to know:** closing FanSentry in Custom does not remove the boost, and nothing raises it while FanSentry is closed. Choose Balanced first to get the original behavior.

**Added in 0.5.3:** a cleaner home bar, a maximized window that keeps the taskbar in sight, "The CPU is hot" on the home screen at 90 °C or more, one switch for the automatic protection in Settings, and alerts that say which fan stopped.

**Added in 0.5.2**, all on the G15 5515 only:

- **Help for a stopped fan**, changed in 0.6.0 as described above. On the maintainer's laptop G-Mode got both fans going all 3 times.
- **A hot CPU or a slow fan turns G-Mode on.** Above 90 °C for 10 seconds, or with the alert for a slow CPU fan. The previous mode comes back after 30 seconds at 70 °C or less.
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
gh attestation verify FanSentry-0.8.0-windows-x64.zip --repo RyanLucasC/FanSentry
```

Tested on real hardware only on the Dell G15 5515; other models only in simulation. Limits are in the [README](https://github.com/RyanLucasC/FanSentry#install).

Instruções em português: [README.pt-BR.md](https://github.com/RyanLucasC/FanSentry/blob/main/README.pt-BR.md)
