# Installs FanSentry in Program Files, where only administrators can change the files.
#   .\install.ps1            installs, tests on the real laptop and leaves the tray open
#   .\install.ps1 -Remove    removes the program (the history stays)
# It only reads the laptop. It does not touch the fans, AWCC or any service.
param([switch]$Remove)
$ErrorActionPreference = 'Stop'
$me = [Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()
if (-not $me.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    $a = "-NoProfile -ExecutionPolicy Bypass -File `"$PSCommandPath`""
    if ($Remove) { $a += ' -Remove' }
    Start-Process "$env:SystemRoot\System32\WindowsPowerShell\v1.0\powershell.exe" -Verb RunAs -ArgumentList $a
    return
}
$target = Join-Path ([Environment]::GetFolderPath('ProgramFiles')) 'FanSentry'
$shortcut = Join-Path ([Environment]::GetFolderPath('CommonPrograms')) 'FanSentry.lnk'
$tray = Join-Path $target 'fansentry-tray.exe'
$report = Join-Path $PSScriptRoot 'real-test.txt'
# In the download, the programs sit next to this file; in the source code, in target\release.
$source = if (Test-Path (Join-Path $PSScriptRoot 'fansentry-tray.exe')) { $PSScriptRoot } else { Join-Path $PSScriptRoot 'target\release' }
$lines = New-Object Collections.Generic.List[string]
function Write-Note($text) { $lines.Add($text); Write-Host $text }
function Write-Check($name, $ok, $extra) { Write-Note ("{0}  {1}  {2}" -f $(if ($ok) { 'ok    ' } else { 'FAILED' }), $name, $extra) }

# Only closes copies of FanSentry itself.
Get-Process fansentry-tray, fansentry -ErrorAction SilentlyContinue | Stop-Process -Force
Start-Sleep 1
if ($Remove) {
    # The task that opens the tray at sign-in, if it was turned on in Settings.
    Get-ScheduledTask -TaskName FanSentry -TaskPath '\' -ErrorAction SilentlyContinue | Unregister-ScheduledTask -Confirm:$false
    foreach ($f in $tray, (Join-Path $target 'fansentry.exe'), $shortcut) { if (Test-Path $f) { Remove-Item $f } }
    if ((Test-Path $target) -and -not (Get-ChildItem $target)) { Remove-Item $target }
    Write-Host 'FanSentry removed.'; Start-Sleep 3; return
}
try {
    Write-Note "FanSentry, test on this laptop: $(Get-Date -Format 'yyyy-MM-dd HH:mm:ss')"
    New-Item -ItemType Directory -Force $target | Out-Null
    foreach ($f in 'fansentry-tray.exe', 'fansentry.exe') {
        $from = Join-Path $source $f; $to = Join-Path $target $f
        Copy-Item $from $to -Force
        Write-Check "copied $f" ((Get-FileHash $from).Hash -eq (Get-FileHash $to).Hash)
    }
    $s = (New-Object -ComObject WScript.Shell).CreateShortcut($shortcut); $s.TargetPath = $tray; $s.Save()

    [Console]::OutputEncoding = [Text.Encoding]::UTF8
    $status = & (Join-Path $target 'fansentry.exe') status 2>&1 | Out-String
    Write-Check 'terminal reading' ($LASTEXITCODE -eq 0); Write-Note $status.Trim()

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
public static IntPtr FindTray(uint pid){IntPtr a=IntPtr.Zero;EnumWindows((h,l)=>{uint p;GetWindowThreadProcessId(h,out p);if(p==pid){var s=new StringBuilder(99);GetClassNameW(h,s,99);if(s.ToString()=="FanSentryTray"){a=h;return false;}}return true;},IntPtr.Zero);return a;}}
'@
    [void][F]::SetProcessDPIAware()
    $p = Start-Process $tray -PassThru; Start-Sleep 15
    $h = [F]::FindTray($p.Id)
    Write-Check 'tray open' ((-not $p.HasExited) -and $h -ne [IntPtr]::Zero)
    $csv = Join-Path $env:LOCALAPPDATA 'FanSentry\history.csv'
    $c = (Get-Content $csv -Tail 1 -Encoding UTF8) -split ';'
    $age = ((Get-Date) - [datetime]::ParseExact($c[0], 'yyyy-MM-dd HH:mm:ss', $null)).TotalSeconds
    Write-Check 'history being recorded' (($age -lt 10) -and $c[1] -and $c[2] -and $c[3] -and $c[4]) ($c -join ';')
    [void][F]::PostMessageW($h, 0x8001, [IntPtr]::Zero, [IntPtr]0x202); Start-Sleep 7
    $j = @(Get-CimInstance Win32_Process -Filter "ParentProcessId=$($p.Id)")
    Write-Check 'window open' ($j.Count -eq 1)
    if ($j.Count -eq 1) {
        $w = Get-Process -Id $j[0].ProcessId
        Add-Type -AssemblyName System.Drawing
        $r = New-Object F+R; [void][F]::GetWindowRect($w.MainWindowHandle, [ref]$r)
        $b = New-Object Drawing.Bitmap ($r.r - $r.l), ($r.b - $r.t); $g = [Drawing.Graphics]::FromImage($b)
        $dc = $g.GetHdc(); [void][F]::PrintWindow($w.MainWindowHandle, $dc, 2); $g.ReleaseHdc($dc)
        $b.Save((Join-Path $PSScriptRoot 'real-test.png'))
        $foreign = @($p, $w | ForEach-Object { $_.Modules } | Where-Object { $_.FileName -notlike "$env:SystemRoot\*" -and $_.FileName -ne $tray } |
            # Windows antivirus loads into programs to scan them; accepted only when signed by Microsoft.
            Where-Object { $a = Get-AuthenticodeSignature $_.FileName; -not ($a.Status -eq 'Valid' -and $a.SignerCertificate.Subject -like '*O=Microsoft Corporation*') })
        Write-Check 'only Microsoft libraries' ($foreign.Count -eq 0) ($foreign.FileName -join ', ')
    }
    $m = Get-ProcessMitigation -Id $p.Id
    Write-Note "protections: System32 first=$($m.ImageLoad.PreferSystem32) no remote=$($m.ImageLoad.BlockRemoteImageLoads) no hooks=$($m.ExtensionPoint.DisableExtensionPoints)"
    $p.Refresh(); Write-Note ("tray: {0:n1} MB" -f ($p.WorkingSet64 / 1MB))
    Write-Note 'Done. The tray was left open.'
} catch { Write-Note "FAILED  $_" }
$lines | Set-Content $report -Encoding UTF8
Start-Sleep 5
