# Installs Zenbook Control for the current user (no admin): exe to %LOCALAPPDATA%\ZenbookControl, Start menu shortcut.
# -Backup <folder>: also copy the source and the exe there.
param([string]$Backup)
$src = Join-Path $PSScriptRoot 'target\release\zenbook-control.exe'
# an exe downloaded from Releases next to this script works too
if (-not (Test-Path $src)) { $src = Join-Path $PSScriptRoot 'zenbook-control.exe' }
if (-not (Test-Path $src)) { throw 'zenbook-control.exe not found: run build.ps1 first' }
$dir = Join-Path $env:LOCALAPPDATA 'ZenbookControl'
New-Item -ItemType Directory -Force $dir | Out-Null
Get-Process zenbook-control -ErrorAction SilentlyContinue | Stop-Process
Start-Sleep 1
Copy-Item $src (Join-Path $dir 'zenbook-control.exe') -Force
$lnk = Join-Path ([Environment]::GetFolderPath('Programs')) 'Zenbook Control.lnk'
$sh = New-Object -ComObject WScript.Shell
$s = $sh.CreateShortcut($lnk); $s.TargetPath = Join-Path $dir 'zenbook-control.exe'; $s.WorkingDirectory = $dir; $s.Description = 'Zenbook Control'; $s.Save()
"installed $dir; shortcut $lnk"

if ($Backup) {
  New-Item -ItemType Directory -Force $Backup | Out-Null
  foreach ($f in 'Cargo.toml', 'Cargo.lock', 'LICENSE', 'README.md', 'build.ps1', 'install-app.ps1', 'src', 'tools') {
    $p = Join-Path $PSScriptRoot $f
    if (Test-Path $p) { Copy-Item $p $Backup -Recurse -Force }
  }
  Copy-Item $src (Join-Path $Backup 'zenbook-control.exe') -Force
  "copied to $Backup"
}
