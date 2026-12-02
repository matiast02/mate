# Compila la version Rust y copia DolarWidgetRs.exe a la carpeta dolar-widget.
# Requiere rustup con el toolchain stable-x86_64-pc-windows-gnu.
$ErrorActionPreference = 'Stop'
$tc = "$env:USERPROFILE\.rustup\toolchains\stable-x86_64-pc-windows-gnu"
# dlltool viene incluido en el toolchain GNU, pero no esta en el PATH
$env:Path = "$env:USERPROFILE\.cargo\bin;$tc\lib\rustlib\x86_64-pc-windows-gnu\bin\self-contained;$env:Path"

Push-Location $PSScriptRoot
try {
    # cargo escribe el progreso en stderr: se ejecuta via cmd para que PowerShell 5.1 no lo tome como error
    cmd /c "cargo build --release 2>&1"
    if ($LASTEXITCODE -ne 0) { throw 'Fallo la compilacion' }
    $dest = Join-Path (Split-Path $PSScriptRoot) 'DolarWidgetRs.exe'
    Copy-Item 'target\release\DolarWidgetRs.exe' $dest -Force
    "OK -> $dest  ({0:N0} KB)" -f ((Get-Item $dest).Length / 1KB)
} finally { Pop-Location }
