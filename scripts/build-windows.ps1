# Build workbench.exe with only the daemon's identity, plus the daemon sidecar.
$ErrorActionPreference = 'Stop'
if (!$env:WBD_BUNDLE) { throw 'Set WBD_BUNDLE to the release Linux wbd before building.' }
$env:WBD_BUNDLE = (Resolve-Path -LiteralPath $env:WBD_BUNDLE).Path
$elf = [IO.File]::ReadAllBytes($env:WBD_BUNDLE)
if ($elf.Length -lt 64 -or [BitConverter]::ToString($elf, 0, 6) -ne '7F-45-4C-46-02-01' -or [BitConverter]::ToUInt16($elf, 18) -ne 62) {
    throw 'WBD_BUNDLE must be an x86-64 Linux executable.'
}
Push-Location (Join-Path $PSScriptRoot '..')
try {
    npm.cmd --prefix app/ui run build
    if ($LASTEXITCODE) { throw 'UI build failed' }
    cargo build --release --locked -p workbench --target x86_64-pc-windows-msvc
    if ($LASTEXITCODE) { throw 'Windows build failed' }
    Copy-Item -LiteralPath $env:WBD_BUNDLE -Destination target/x86_64-pc-windows-msvc/release/wbd
} finally {
    Pop-Location
}
