Temperature and fan monitor for Dell G and Alienware laptops. It does not control the fans. In English, Brazilian Portuguese and Spanish.

**Fixed in 0.4.1:** the program now shows its logo in File Explorer, on shortcuts and on the taskbar.

**New since 0.3.0:** animated opening, summary of the last 24 hours, longer charts, a compact window that stays on top, full screen with F11, light and dark colors, and the temperature in the tray icon. FanSentry can also open with Windows and show in gold, without notifications, when the CPU passes the temperature you choose (both off by default). The window also shows CPU, graphics card and memory usage. Laptops without some sensors no longer look like they have a failed reading.

**Experimental:** colors for the laptop keyboard, by zone, and profiles that change the light, the Windows power mode and the compact window when a game opens. The keyboard light has seven effects, three speeds, twelve ready colors and up to four saved themes, and can dim or turn off on battery. It is off by default. The zones and colors were confirmed on the Dell G15 5515; the effects, the game profiles and other models were only tested in simulation. If FanSentry does not know the keyboard zones of the laptop, it sends nothing and says so. Keyboards with a light for each key are not supported.

**Install:** download the `.zip`, extract everything, open PowerShell in the extracted folder and run:

```powershell
powershell -ExecutionPolicy Bypass -File .\install.ps1
```

The executable is not digitally signed, so Windows may show "Unknown publisher". To check that the file came from this repository:

```powershell
gh attestation verify FanSentry-0.4.1-windows-x64.zip --repo RyanLucasC/FanSentry
```

Tested on real hardware only on the Dell G15 5515; other models only in simulation. Limits are in the [README](https://github.com/RyanLucasC/FanSentry#before-you-install).

Instruções em português: [README.pt-BR.md](https://github.com/RyanLucasC/FanSentry/blob/main/README.pt-BR.md)
