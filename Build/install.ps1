# terminal-code installer
# Usage:
#   install.ps1              install (Start Menu + Desktop shortcut, add to PATH)
#   install.ps1 -Uninstall   remove everything the installer created
param(
    [switch]$Uninstall
)

$ErrorActionPreference = 'Stop'

$AppDir     = Join-Path $env:LOCALAPPDATA 'Programs\TerminalCode'
$ExeDest    = Join-Path $AppDir 'terminal-code.exe'
$ExeSource  = Join-Path $PSScriptRoot 'terminal-code.exe'
$StartMenu  = [Environment]::GetFolderPath('StartMenu') + '\Programs\TerminalCode'
$Desktop    = [Environment]::GetFolderPath('Desktop')
$UserPath   = [Environment]::GetEnvironmentVariable('Path', 'User')

if ($Uninstall) {
    Write-Host "Uninstalling terminal-code..." -ForegroundColor Cyan
    foreach ($lnk in @(
        (Join-Path $StartMenu 'TerminalCode.lnk'),
        (Join-Path $Desktop   'TerminalCode.lnk'))) {
        if (Test-Path $lnk) { Remove-Item $lnk -Force; Write-Host "  removed $lnk" }
    }
    if (Test-Path $StartMenu) { Remove-Item $StartMenu -Force }
    if ($UserPath -and ($UserPath -split ';' ) -contains $AppDir) {
        $newPath = ($UserPath -split ';' | Where-Object { $_ -ne $AppDir }) -join ';'
        [Environment]::SetEnvironmentVariable('Path', $newPath, 'User')
        Write-Host "  removed $AppDir from user PATH"
    }
    if (Test-Path $AppDir) { Remove-Item $AppDir -Recurse -Force; Write-Host "  removed $AppDir" }
    Write-Host "Done." -ForegroundColor Green
    exit 0
}

if (-not (Test-Path $ExeSource)) {
    Write-Error "terminal-code.exe not found next to install.ps1 ($ExeSource). Build it first: cargo build --release"
}

# 1. Copy the binary.
New-Item -ItemType Directory -Path $AppDir -Force | Out-Null
Copy-Item $ExeSource $ExeDest -Force
Write-Host "Installed $ExeDest" -ForegroundColor Green

# 2. Shortcuts (double-click opens the exe -> it relays into Windows Terminal).
$shell = New-Object -ComObject WScript.Shell

$smDir = New-Item -ItemType Directory -Path $StartMenu -Force
$lnk = $shell.CreateShortcut((Join-Path $StartMenu 'TerminalCode.lnk'))
$lnk.TargetPath = $ExeDest
$lnk.WorkingDirectory = $env:USERPROFILE
$lnk.Description = 'Terminal IDE'
$lnk.Save()

$lnk2 = $shell.CreateShortcut((Join-Path $Desktop 'TerminalCode.lnk'))
$lnk2.TargetPath = $ExeDest
$lnk2.WorkingDirectory = $env:USERPROFILE
$lnk2.Description = 'Terminal IDE'
$lnk2.Save()
Write-Host "Created Start Menu and Desktop shortcuts" -ForegroundColor Green

# 3. Add install dir to the user PATH so `terminal-code` works in any shell.
if ($UserPath -and ($UserPath -split ';') -contains $AppDir) {
    Write-Host "PATH already contains $AppDir"
} else {
    [Environment]::SetEnvironmentVariable('Path', ($UserPath.TrimEnd(';') + ';' + $AppDir), 'User')
    Write-Host "Added $AppDir to user PATH (restart your terminal to use 'terminal-code')" -ForegroundColor Green
}

Write-Host ""
Write-Host "Install complete. Double-click the Desktop 'TerminalCode' shortcut to launch." -ForegroundColor Cyan
