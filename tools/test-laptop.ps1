# For developers: tests the installed FanSentry on the real laptop. Run install.ps1 first.
# It asks for no change itself, but it opens the installed tray with your saved options: if you
# turned them on, the keyboard light and "G-Mode if the CPU fan gets stuck" also work during the
# test. It does not touch AWCC or any service. It needs administrator rights, and leaves the result in real-test.txt and real-test.png, next to install.ps1.
# Only Windows' own modules: a program of the same user could leave a false one in the user's folder.
$env:PSModulePath = "$PSHOME\Modules"
$ErrorActionPreference = 'Stop'
$me = [Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()
if (-not $me.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    $a = "-NoProfile -ExecutionPolicy Bypass -File `"$PSCommandPath`""
    Start-Process "$env:SystemRoot\System32\WindowsPowerShell\v1.0\powershell.exe" -Verb RunAs -ArgumentList $a
    return
}
$target = Join-Path ([Environment]::GetFolderPath('ProgramFiles')) 'FanSentry'
$tray = Join-Path $target 'fansentry-tray.exe'
$root = Split-Path $PSScriptRoot
$lines = New-Object Collections.Generic.List[string]
function Write-Note($text) { $lines.Add($text); Write-Host $text }
function Write-Check($name, $ok, $extra) { Write-Note ("{0}  {1}  {2}" -f $(if ($ok) { 'ok    ' } else { 'FAILED' }), $name, $extra) }

# Only closes copies of FanSentry itself.
Get-Process fansentry-tray, fansentry -ErrorAction SilentlyContinue | Stop-Process -Force
Start-Sleep 1
try {
    Write-Note "FanSentry, test on this laptop: $(Get-Date -Format 'yyyy-MM-dd HH:mm:ss')"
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
    Write-Check 'history being recorded' (($age -lt 10) -and $c[1]) ($c -join ';')
    [void][F]::PostMessageW($h, 0x8001, [IntPtr]::Zero, [IntPtr]0x202); Start-Sleep 7
    $j = @(Get-CimInstance Win32_Process -Filter "ParentProcessId=$($p.Id) AND CommandLine LIKE '%--window%'")
    Write-Check 'window open' ($j.Count -eq 1)
    if ($j.Count -eq 1) {
        $w = Get-Process -Id $j[0].ProcessId
        Add-Type -AssemblyName System.Drawing
        $r = New-Object F+R; [void][F]::GetWindowRect($w.MainWindowHandle, [ref]$r)
        $b = New-Object Drawing.Bitmap ($r.r - $r.l), ($r.b - $r.t); $g = [Drawing.Graphics]::FromImage($b)
        $dc = $g.GetHdc(); [void][F]::PrintWindow($w.MainWindowHandle, $dc, 2); $g.ReleaseHdc($dc)
        $b.Save((Join-Path $root 'real-test.png'))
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
$lines | Set-Content (Join-Path $root 'real-test.txt') -Encoding UTF8
Start-Sleep 5
