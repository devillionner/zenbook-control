# Installs Zenbook Control for the current user (no admin): exe to %LOCALAPPDATA%\ZenbookControl, Start menu shortcut.
$src = 'C:\Temp\zenbook-control\target\release\zenbook-control.exe'
$dir = Join-Path $env:LOCALAPPDATA 'ZenbookControl'
New-Item -ItemType Directory -Force $dir | Out-Null
Get-Process zenbook-control -ErrorAction SilentlyContinue | Stop-Process
Start-Sleep 1
Copy-Item $src (Join-Path $dir 'zenbook-control.exe') -Force
$lnk = Join-Path ([Environment]::GetFolderPath('Programs')) 'Zenbook Control.lnk'
$sh = New-Object -ComObject WScript.Shell
$s = $sh.CreateShortcut($lnk); $s.TargetPath = Join-Path $dir 'zenbook-control.exe'; $s.WorkingDirectory = $dir; $s.Description = 'Zenbook Control'; $s.Save()
"installed $dir; shortcut $lnk"

# copy source + exe to the restore SSD (new folder inside the restore folder)
$d = 'D:\Zenbook-Restore-2026-12-18\zenbook-control'
if (Test-Path 'D:\Zenbook-Restore-2026-12-18') {
  New-Item -ItemType Directory -Force "$d\src", "$d\.cargo", "$d\tools" | Out-Null
  Copy-Item C:\Temp\zenbook-control\Cargo.toml, C:\Temp\zenbook-control\Cargo.lock, C:\Temp\zenbook-control\build.ps1, C:\Temp\zenbook-control\install-app.ps1 $d -Force
  Copy-Item C:\Temp\zenbook-control\src\* "$d\src" -Force
  Copy-Item C:\Temp\zenbook-control\.cargo\config.toml "$d\.cargo" -Force
  Copy-Item C:\Temp\zenbook-control\tools\llvm-dlltool.exe "$d\tools" -Force
  Copy-Item $src "$d\zenbook-control.exe" -Force
  "copied to $d"
}
