# Installs the refract CLI for the current user:
# copies target\release\refract.exe to %LOCALAPPDATA%\refract\bin and adds
# that folder to the user PATH (no admin rights needed).
# Build first:  cargo build --release -p refract-cli
$ErrorActionPreference = 'Stop'

$src = Join-Path $PSScriptRoot '..\target\release\refract.exe'
if (-not (Test-Path $src)) { throw "refract.exe not found at $src - run 'cargo build --release -p refract-cli' first." }

$bin = Join-Path $env:LOCALAPPDATA 'refract\bin'
New-Item -ItemType Directory -Force $bin | Out-Null
Copy-Item $src (Join-Path $bin 'refract.exe') -Force
Write-Host "Copied refract.exe to $bin"

$userPath = [Environment]::GetEnvironmentVariable('Path', 'User')
$parts = @($userPath -split ';' | Where-Object { $_ -ne '' })
if ($parts -notcontains $bin) {
    [Environment]::SetEnvironmentVariable('Path', (($parts + $bin) -join ';'), 'User')
    Write-Host "Added $bin to your user PATH. Open a new terminal to use 'refract'."
} else {
    Write-Host "$bin is already on your user PATH."
}
