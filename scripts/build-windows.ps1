# Build workbench.exe with its UI embedded. wbd, in WSL, is built and installed on its own.
$ErrorActionPreference = 'Stop'
Push-Location (Join-Path $PSScriptRoot '..')
try {
    npm.cmd --prefix app/ui run build
    if ($LASTEXITCODE) { throw 'UI build failed' }
    cargo build --release --locked -p workbench --target x86_64-pc-windows-msvc
    if ($LASTEXITCODE) { throw 'Windows build failed' }
} finally {
    Pop-Location
}
