# Installs FanSentry in Program Files, where only administrators can change the files.
#   .\install.ps1            installs and opens the tray
#   .\install.ps1 -Remove    removes the program (the history stays)
# It does not touch the fans, AWCC or any service.
param([switch]$Remove)
# Only Windows' own modules: a program of the same user could leave a false one in the user's folder.
$env:PSModulePath = "$PSHOME\Modules"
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
$programs = 'fansentry-tray.exe', 'fansentry.exe'
# In the download, the programs sit next to this file; in the source code, in target\release.
$source = if (Test-Path (Join-Path $PSScriptRoot 'fansentry-tray.exe')) { $PSScriptRoot } else { Join-Path $PSScriptRoot 'target\release' }
$locks = @()
try {
    if (-not $Remove) {
        # Held open until the end: from here on nobody swaps them.
        $locks = @($programs | ForEach-Object { [IO.File]::Open((Join-Path $source $_), 'Open', 'Read', 'Read') })
    }
    # Only closes copies of FanSentry itself.
    Get-Process fansentry-tray, fansentry -ErrorAction SilentlyContinue | Stop-Process -Force
    Start-Sleep 1
    if ($Remove) {
        # The task that opens the tray at sign-in, if it was turned on in Settings.
        Get-ScheduledTask -TaskName FanSentry -TaskPath '\' -ErrorAction SilentlyContinue | Unregister-ScheduledTask -Confirm:$false
        foreach ($f in @($programs | ForEach-Object { Join-Path $target $_ }) + $shortcut) { if (Test-Path $f) { Remove-Item $f } }
        if ((Test-Path $target) -and -not (Get-ChildItem $target)) { Remove-Item $target }
        Write-Host 'FanSentry removed.'
    } else {
        New-Item -ItemType Directory -Force $target | Out-Null
        foreach ($f in $programs) { Copy-Item (Join-Path $source $f) (Join-Path $target $f) -Force }
        $s = (New-Object -ComObject WScript.Shell).CreateShortcut($shortcut); $s.TargetPath = $tray; $s.Save()
        Start-Process $tray
        Write-Host 'FanSentry installed. Its icon is in the tray, near the clock.'
    }
    Start-Sleep 3
} catch {
    Write-Host "It did not work: $_" -ForegroundColor Red
    Read-Host 'Press Enter to close'
    exit 1
} finally {
    $locks | ForEach-Object { $_.Dispose() }
}
