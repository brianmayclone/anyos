# Copyright (c) 2024-2026 Christian Moeller
# Email: c.moeller.ffo@gmail.com, brianmayclone@googlemail.com
#
# This project is open source and community-driven.
# Contributions are welcome! See README.md for details.
#
# SPDX-License-Identifier: MIT

# Build anyOS on Windows
# Usage: .\scripts\build.ps1 [-Clean] [-Reset] [-Uefi] [-Iso] [-All] [-Debug] [-NoCross]
#                             [-IMinor] [-IMajor] [-NoVer]

param(
    [switch]$Clean,
    [switch]$Reset,
    [switch]$Uefi,
    [switch]$Iso,
    [switch]$All,
    [switch]$Debug,
    [switch]$DebugSurf,
    [switch]$NoCross,
    [switch]$IMinor,
    [switch]$IMajor,
    [switch]$NoVer
)

$ErrorActionPreference = "Stop"

$BuildStart = Get-Date
$ScriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$ProjectDir = Split-Path -Parent $ScriptDir
$BuildDir = Join-Path $ProjectDir "build"

# Ensure cargo is in PATH
$cargoDir = Join-Path $env:USERPROFILE ".cargo\bin"
if (Test-Path $cargoDir) {
    if ($env:Path -notlike "*$cargoDir*") {
        $env:Path = "$cargoDir;$env:Path"
    }
}

# ── Version management ──────────────────────────────────────────────────
$VersionFile = Join-Path $ProjectDir "VERSION"
if (-not (Test-Path $VersionFile)) {
    "0.1.0" | Set-Content $VersionFile -NoNewline
}

$currentVersion = (Get-Content $VersionFile -Raw).Trim()
$parts = $currentVersion.Split('.')
[int]$vMajor = $parts[0]
[int]$vMinor = $parts[1]
[int]$vPatch = $parts[2]

if ($IMajor) {
    $vMajor++
    $vMinor = 0
    $vPatch = 0
} elseif ($IMinor) {
    $vMinor++
    $vPatch = 0
} elseif (-not $NoVer) {
    $vPatch++
}

$env:ANYOS_VERSION = "$vMajor.$vMinor.$vPatch"
"$($env:ANYOS_VERSION)" | Set-Content $VersionFile -NoNewline
Write-Host "Version: $($env:ANYOS_VERSION)" -ForegroundColor Cyan

# CMake flags
$debugFlag     = if ($Debug)     { "ON" } else { "OFF" }
$debugSurfFlag = if ($DebugSurf) { "ON" } else { "OFF" }
$noCrossFlag   = if ($NoCross)   { "ON" } else { "OFF" }
$resetFlag     = if ($Reset)     { "ON" } else { "OFF" }
$cmakeExtra    = "-DANYOS_DEBUG_VERBOSE=$debugFlag", "-DANYOS_DEBUG_SURF=$debugSurfFlag", "-DANYOS_NO_CROSS=$noCrossFlag", "-DANYOS_RESET=$resetFlag", "-DANYOS_VERSION=$($env:ANYOS_VERSION)"

# Ensure build directory exists and is configured
if (-not (Test-Path (Join-Path $BuildDir "build.ninja"))) {
    Write-Host "Configuring build..."
    & cmake -B $BuildDir -G Ninja $cmakeExtra $ProjectDir
    if ($LASTEXITCODE -ne 0) {
        Write-Host "CMake configuration failed!" -ForegroundColor Red
        exit $LASTEXITCODE
    }
}

# Force full rebuild if -Clean
if ($Clean) {
    Write-Host "Cleaning build..."
    & (Join-Path $ScriptDir "clean.ps1") -All
    # Re-configure CMake after clean (entire build dir was removed)
    Write-Host "Configuring build..."
    & cmake -B $BuildDir -G Ninja $cmakeExtra $ProjectDir
    if ($LASTEXITCODE -ne 0) {
        Write-Host "CMake configuration failed!" -ForegroundColor Red
        exit $LASTEXITCODE
    }
}

# Always re-run cmake to pick up flag changes (fast if nothing changed)
& cmake -B $BuildDir -G Ninja $cmakeExtra $ProjectDir | Out-Null
if ($LASTEXITCODE -ne 0) {
    Write-Host "CMake configuration failed!" -ForegroundColor Red
    exit $LASTEXITCODE
}

# Suppress Rust warnings — only show errors
if ($env:RUSTFLAGS) {
    $env:RUSTFLAGS = "$($env:RUSTFLAGS) -Awarnings"
} else {
    $env:RUSTFLAGS = "-Awarnings"
}

# run.ps1 defaults to anyos.img, while CMake defaults to UEFI.
Write-Host "Building anyOS (BIOS)..." -ForegroundColor Cyan
& ninja -C $BuildDir bios-image
if ($LASTEXITCODE -ne 0) {
    Write-Host "BIOS build failed!" -ForegroundColor Red
    exit $LASTEXITCODE
}
Write-Host "BIOS build successful." -ForegroundColor Green

# Build UEFI image if requested
if ($Uefi -or $All) {
    Write-Host "Building anyOS (UEFI)..." -ForegroundColor Cyan
    & ninja -C $BuildDir uefi-image
    if ($LASTEXITCODE -ne 0) {
        Write-Host "UEFI build failed!" -ForegroundColor Red
        exit $LASTEXITCODE
    }
    Write-Host "UEFI build successful." -ForegroundColor Green
}

# Build ISO image if requested
if ($Iso -or $All) {
    Write-Host "Building anyOS (ISO 9660, El Torito)..." -ForegroundColor Cyan
    & ninja -C $BuildDir iso
    if ($LASTEXITCODE -ne 0) {
        Write-Host "ISO build failed!" -ForegroundColor Red
        exit $LASTEXITCODE
    }
    Write-Host "ISO build successful: $BuildDir\anyos.iso" -ForegroundColor Green
}

$elapsed = (Get-Date) - $BuildStart
Write-Host ("Build complete in {0:mm\:ss}" -f $elapsed) -ForegroundColor Green
