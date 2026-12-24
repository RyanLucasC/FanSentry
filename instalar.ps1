# Instala o FanSentry em Arquivos de Programas, onde só administrador altera os arquivos.
#   .\instalar.ps1            instala, testa no notebook de verdade e deixa a bandeja aberta
#   .\instalar.ps1 -Remover   remove o programa (o histórico fica)
# Só lê o notebook. Não mexe nas ventoinhas, no AWCC nem em serviços.
param([switch]$Remover)
$ErrorActionPreference = 'Stop'
$eu = [Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()
if (-not $eu.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    $a = "-NoProfile -ExecutionPolicy Bypass -File `"$PSCommandPath`""
    if ($Remover) { $a += ' -Remover' }
    Start-Process "$env:SystemRoot\System32\WindowsPowerShell\v1.0\powershell.exe" -Verb RunAs -ArgumentList $a
    return
}
$destino = Join-Path ([Environment]::GetFolderPath('ProgramFiles')) 'FanSentry'
$atalho = Join-Path ([Environment]::GetFolderPath('CommonPrograms')) 'FanSentry.lnk'
$bandeja = Join-Path $destino 'fansentry-tray.exe'
$relatorio = Join-Path $PSScriptRoot 'resultado-real.txt'
# No download, os programas ficam ao lado deste arquivo; no código-fonte, em target\release.
$origem = if (Test-Path (Join-Path $PSScriptRoot 'fansentry-tray.exe')) { $PSScriptRoot } else { Join-Path $PSScriptRoot 'target\release' }
$linhas = New-Object Collections.Generic.List[string]
function Anotar($texto) { $linhas.Add($texto); Write-Host $texto }
function Ver($nome, $ok, $extra) { Anotar ("{0}  {1}  {2}" -f $(if ($ok) { 'ok    ' } else { 'FALHOU' }), $nome, $extra) }

# Só fecha cópias do próprio FanSentry.
Get-Process fansentry-tray, fansentry -ErrorAction SilentlyContinue | Stop-Process -Force
Start-Sleep 1
if ($Remover) {
    foreach ($f in $bandeja, (Join-Path $destino 'fansentry.exe'), $atalho) { if (Test-Path $f) { Remove-Item $f } }
    if ((Test-Path $destino) -and -not (Get-ChildItem $destino)) { Remove-Item $destino }
    Write-Host 'FanSentry removido.'; Start-Sleep 3; return
}
try {
    Anotar "FanSentry, teste no notebook: $(Get-Date -Format 'yyyy-MM-dd HH:mm:ss')"
    New-Item -ItemType Directory -Force $destino | Out-Null
    foreach ($f in 'fansentry-tray.exe', 'fansentry.exe') {
        $de = Join-Path $origem $f; $para = Join-Path $destino $f
        Copy-Item $de $para -Force
        Ver "copiou $f" ((Get-FileHash $de).Hash -eq (Get-FileHash $para).Hash)
    }
    $s = (New-Object -ComObject WScript.Shell).CreateShortcut($atalho); $s.TargetPath = $bandeja; $s.Save()

    [Console]::OutputEncoding = [Text.Encoding]::UTF8
    $status = & (Join-Path $destino 'fansentry.exe') status 2>&1 | Out-String
    Ver 'leitura no terminal' ($LASTEXITCODE -eq 0); Anotar $status.Trim()

    Add-Type @'
using System;using System.Text;using System.Runtime.InteropServices;
public class F{public delegate bool E(IntPtr h,IntPtr l);
[DllImport("user32.dll")]static extern bool EnumWindows(E f,IntPtr l);
[DllImport("user32.dll")]static extern uint GetWindowThreadProcessId(IntPtr h,out uint p);
[DllImport("user32.dll",CharSet=CharSet.Unicode)]static extern int GetClassNameW(IntPtr h,StringBuilder s,int n);
[DllImport("user32.dll")]public static extern bool PostMessageW(IntPtr h,uint m,IntPtr w,IntPtr l);
[DllImport("user32.dll")]public static extern bool PrintWindow(IntPtr h,IntPtr d,uint f);
[DllImport("user32.dll")]public static extern bool SetProcessDPIAware();
[DllImport("user32.dll")]public static extern bool GetWindowRect(IntPtr h,out R r);
[StructLayout(LayoutKind.Sequential)]public struct R{public int l,t,r,b;}
public static IntPtr Janela(uint pid){IntPtr a=IntPtr.Zero;EnumWindows((h,l)=>{uint p;GetWindowThreadProcessId(h,out p);if(p==pid){var s=new StringBuilder(99);GetClassNameW(h,s,99);if(s.ToString()=="FanSentryBandeja"){a=h;return false;}}return true;},IntPtr.Zero);return a;}}
'@
    [void][F]::SetProcessDPIAware()
    $p = Start-Process $bandeja -PassThru; Start-Sleep 15
    $h = [F]::Janela($p.Id)
    Ver 'bandeja aberta' ((-not $p.HasExited) -and $h -ne [IntPtr]::Zero)
    $csv = Join-Path $env:LOCALAPPDATA 'FanSentry\historico.csv'
    $c = (Get-Content $csv -Tail 1 -Encoding UTF8) -split ';'
    $idade = ((Get-Date) - [datetime]::ParseExact($c[0], 'yyyy-MM-dd HH:mm:ss', $null)).TotalSeconds
    Ver 'historico gravando' (($idade -lt 10) -and $c[1] -and $c[2] -and $c[3] -and $c[4]) ($c -join ';')
    [void][F]::PostMessageW($h, 0x8001, [IntPtr]::Zero, [IntPtr]0x202); Start-Sleep 7
    $j = @(Get-CimInstance Win32_Process -Filter "ParentProcessId=$($p.Id)")
    Ver 'janela aberta' ($j.Count -eq 1)
    if ($j.Count -eq 1) {
        $w = Get-Process -Id $j[0].ProcessId
        Add-Type -AssemblyName System.Drawing
        $r = New-Object F+R; [void][F]::GetWindowRect($w.MainWindowHandle, [ref]$r)
        $b = New-Object Drawing.Bitmap ($r.r - $r.l), ($r.b - $r.t); $g = [Drawing.Graphics]::FromImage($b)
        $dc = $g.GetHdc(); [void][F]::PrintWindow($w.MainWindowHandle, $dc, 2); $g.ReleaseHdc($dc)
        $b.Save((Join-Path $PSScriptRoot 'resultado-real.png'))
        $fora = @($p, $w | ForEach-Object { $_.Modules } | Where-Object { $_.FileName -notlike "$env:SystemRoot\*" -and $_.FileName -ne $bandeja } |
            # O antivírus do Windows entra nos programas para examiná-los; vale só com assinatura da Microsoft.
            Where-Object { $a = Get-AuthenticodeSignature $_.FileName; -not ($a.Status -eq 'Valid' -and $a.SignerCertificate.Subject -like '*O=Microsoft Corporation*') })
        Ver 'so bibliotecas da Microsoft' ($fora.Count -eq 0) ($fora.FileName -join ', ')
    }
    $m = Get-ProcessMitigation -Id $p.Id
    Anotar "protecoes: System32 primeiro=$($m.ImageLoad.PreferSystem32) sem rede=$($m.ImageLoad.BlockRemoteImageLoads) sem ganchos=$($m.ExtensionPoint.DisableExtensionPoints)"
    $p.Refresh(); Anotar ("bandeja: {0:n1} MB" -f ($p.WorkingSet64 / 1MB))
    Anotar 'Pronto. A bandeja ficou aberta.'
} catch { Anotar "FALHOU  $_" }
$linhas | Set-Content $relatorio -Encoding UTF8
Start-Sleep 5
