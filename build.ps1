# Builds the program into target\release. Works with both Rust toolchains, MSVC and GNU.
Set-Location $PSScriptRoot
$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"
$log = Join-Path $PSScriptRoot 'build.log'
"BUILD START $(Get-Date)" | Out-File $log -Encoding utf8
# GNU toolchain without MinGW: use Rust's own linker and tools\llvm-dlltool.exe
$dlltool = Join-Path $PSScriptRoot 'tools\llvm-dlltool.exe'
if (((rustc -vV) -match '^host: .*-gnu$') -and (Test-Path $dlltool)) {
  $env:CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER = "$(rustc --print sysroot)\lib\rustlib\x86_64-pc-windows-gnu\bin\rust-lld.exe"
  $env:CARGO_ENCODED_RUSTFLAGS = "-C$([char]0x1f)dlltool=$dlltool"
}
# lets the program see whether it is the newest version on GitHub
$env:ZC_COMMIT = $null
if (Test-Path .git) { $env:ZC_COMMIT = (git rev-parse HEAD) }
cmd /c "cargo build --release 2>&1" | Out-File $log -Append -Encoding utf8
"EXIT $LASTEXITCODE $(Get-Date)" | Out-File $log -Append -Encoding utf8
