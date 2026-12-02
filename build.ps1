# Compila Mate, le pone el icono y copia Mate.exe a esta carpeta.
# Requiere rustup con el toolchain stable-x86_64-pc-windows-gnu (ver README).
$ErrorActionPreference = 'Stop'
$env:Path = "$env:USERPROFILE\.cargo\bin;$env:Path"

Push-Location $PSScriptRoot
try {
    # cargo escribe el progreso en stderr: se ejecuta via cmd para que PowerShell 5.1 no lo tome como error
    cmd /c "cargo build --release 2>&1"
    if ($LASTEXITCODE -ne 0) { throw 'Fallo la compilacion' }
    # el toolchain GNU liviano no trae compilador de recursos: el icono se graba despues
    New-Item -ItemType Directory -Force 'assets' | Out-Null
    & 'target\release\icono.exe' 'assets\mate.ico' 'target\release\Mate.exe'
    if ($LASTEXITCODE -ne 0) { throw 'Fallo el icono' }
    Copy-Item 'target\release\Mate.exe' 'Mate.exe' -Force
    "OK -> $PSScriptRoot\Mate.exe  ({0:N0} KB)" -f ((Get-Item 'Mate.exe').Length / 1KB)
} finally { Pop-Location }
