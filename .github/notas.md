Monitor de temperatura e ventoinhas para o Dell G15 5515. Só lê o notebook: não controla as ventoinhas.

**Instalar:** baixe o `.zip`, extraia tudo, abra o PowerShell na pasta extraída e rode:

```powershell
powershell -ExecutionPolicy Bypass -File .\instalar.ps1
```

O executável não tem assinatura digital, então o Windows mostra "Editor desconhecido". Para conferir se o arquivo saiu deste repositório:

```powershell
gh attestation verify FanSentry-0.3.0-windows-x64.zip --repo RyanLucasC/FanSentry
```

Testado só no Dell G15 5515. O aviso de ventoinha travada foi testado apenas em simulação.
