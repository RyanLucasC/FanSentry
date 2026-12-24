Temperature and fan monitor for Dell G and Alienware laptops. Read-only: it does not control the fans. In English, Brazilian Portuguese and Spanish.

**New:** Settings can open FanSentry with Windows (off by default), and About has a button to see new versions.

**Install:** download the `.zip`, extract everything, open PowerShell in the extracted folder and run:

```powershell
powershell -ExecutionPolicy Bypass -File .\install.ps1
```

The executable is not digitally signed, so Windows may show "Unknown publisher". To check that the file came from this repository:

```powershell
gh attestation verify FanSentry-0.4.0-windows-x64.zip --repo RyanLucasC/FanSentry
```

Tested on real hardware only on the Dell G15 5515; other models only in simulation. Limits are in the [README](https://github.com/RyanLucasC/FanSentry#before-you-install).

Instruções em português: [README.pt-BR.md](https://github.com/RyanLucasC/FanSentry/blob/main/README.pt-BR.md)
