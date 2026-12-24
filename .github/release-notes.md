Temperature and fan monitor for the Dell G15 5515. Read-only: it does not control the fans. In English, Brazilian Portuguese and Spanish.

**Install:** download the `.zip`, extract everything, open PowerShell in the extracted folder and run:

```powershell
powershell -ExecutionPolicy Bypass -File .\install.ps1
```

The executable is not digitally signed, so Windows may show "Unknown publisher". To check that the file came from this repository:

```powershell
gh attestation verify FanSentry-0.3.0-windows-x64.zip --repo RyanLucasC/FanSentry
```

Tested only on the Dell G15 5515. The stuck fan alert was only tested in simulation.

Instruções em português: [README.pt-BR.md](https://github.com/RyanLucasC/FanSentry/blob/main/README.pt-BR.md)
