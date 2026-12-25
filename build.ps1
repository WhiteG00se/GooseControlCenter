#Requires -PSEdition Desktop
param(
    [ValidateSet('Debug', 'Release', 'Check', 'Test')]
    [string]$Mode = 'Release'
)

$ErrorActionPreference = 'Stop'

$cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { 'D:\AI\Tools\Rust\cargo' }
$rustupHome = if ($env:RUSTUP_HOME) { $env:RUSTUP_HOME } else { 'D:\AI\Tools\Rust\rustup' }
$mingwHome = if ($env:LLVM_MINGW_HOME) { $env:LLVM_MINGW_HOME } else {
    Get-ChildItem 'D:\AI\Tools\LLVM-MinGW' -Directory -ErrorAction SilentlyContinue |
        Select-Object -First 1 -ExpandProperty FullName
}

if (-not (Test-Path (Join-Path $cargoHome 'bin\cargo.exe'))) {
    throw "cargo.exe not found under $cargoHome"
}

$env:CARGO_HOME = $cargoHome
$env:RUSTUP_HOME = $rustupHome
$env:PATH = "$(Join-Path $cargoHome 'bin');$env:PATH"
if (-not $env:WINDRES -and $mingwHome) {
    $windresPath = Join-Path $mingwHome 'bin\x86_64-w64-mingw32-windres.exe'
    if (Test-Path $windresPath) {
        $env:WINDRES = $windresPath
    }
}

$manifest = Join-Path $PSScriptRoot 'Cargo.toml'
$cargoArgs = @(switch ($Mode) {
    'Debug'   { 'build', '--manifest-path', $manifest }
    'Release' { 'build', '--release', '--manifest-path', $manifest }
    'Check'   { 'check', '--manifest-path', $manifest }
    'Test'    { 'test', '--manifest-path', $manifest }
})

& cargo @cargoArgs
if ($LASTEXITCODE -ne 0) {
    exit $LASTEXITCODE
}

if ($Mode -eq 'Debug' -or $Mode -eq 'Release') {
    $profileDir = if ($Mode -eq 'Release') { 'release' } else { 'debug' }
    $srcExe = Join-Path $PSScriptRoot "target\$profileDir\goose-control-center.exe"
    $outDir = Join-Path $PSScriptRoot 'build\main'
    $outExe = Join-Path $outDir 'GooseControlCenter.exe'

    New-Item -ItemType Directory -Path $outDir -Force | Out-Null
    $running = @(Get-Process -Name 'GooseControlCenter' -ErrorAction SilentlyContinue)
    if ($running.Count -gt 0) {
        $running | Stop-Process -Force
        foreach ($p in $running) {
            try { [void]$p.WaitForExit(3000) } catch {}
        }
    }
    Copy-Item -LiteralPath $srcExe -Destination $outExe -Force
    Write-Output "Built: $outExe"
}

exit 0
