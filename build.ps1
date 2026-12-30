Set-Location C:\Temp\zenbook-control
$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"
"BUILD START $(Get-Date)" | Out-File C:\Temp\zenbook-control\build.log -Encoding utf8
# lets the program see on GitHub whether it is the newest version
$env:ZC_COMMIT = $null
if (Test-Path .git) { $env:ZC_COMMIT = (git rev-parse HEAD) }
cmd /c "cargo build --release 2>&1" | Out-File C:\Temp\zenbook-control\build.log -Append -Encoding utf8
"EXIT $LASTEXITCODE $(Get-Date)" | Out-File C:\Temp\zenbook-control\build.log -Append -Encoding utf8
