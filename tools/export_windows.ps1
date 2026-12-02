<#
.SYNOPSIS
Build a standalone Windows x86_64 release bundle for Portlight Bounty (`dist/PortlightBounty.exe`).

.DESCRIPTION
Compiles the release `portlight_godot.dll`, copies it into `godot/bin/windows/`
so Godot packages the GDExtension inside the export, imports assets headless,
and runs `godot --export-release "Windows Desktop"`.
#>
[CmdletBinding()]
param(
    [string]$GodotExe = "godot",
    [string]$OutDir = "dist"
)

$ErrorActionPreference = "Stop"
$RepoRoot = Resolve-Path (Join-Path $PSScriptRoot "..")
Push-Location $RepoRoot
try {
    Write-Host "[export] Building release GDExtension (portlight-godot)..."
    cargo build --locked --release -p portlight-godot
    if ($LASTEXITCODE -ne 0) { throw "cargo build --release failed ($LASTEXITCODE)" }

    $DllSrc = Join-Path $RepoRoot "target\release\portlight_godot.dll"
    $BinDir = Join-Path $RepoRoot "godot\bin\windows"
    New-Item -ItemType Directory -Force -Path $BinDir | Out-Null
    Copy-Item -Force $DllSrc (Join-Path $BinDir "portlight_godot.dll")

    $AbsOut = if ([System.IO.Path]::IsPathRooted($OutDir)) { $OutDir } else { Join-Path $RepoRoot $OutDir }
    New-Item -ItemType Directory -Force -Path $AbsOut | Out-Null
    $ExeOut = Join-Path $AbsOut "PortlightBounty.exe"

    Write-Host "[export] Importing Godot project assets..."
    & $GodotExe --headless --path godot --import --quit
    if ($LASTEXITCODE -ne 0) { throw "godot --import failed ($LASTEXITCODE)" }

    Write-Host "[export] Exporting Windows Desktop release -> $ExeOut"
    & $GodotExe --headless --path godot --export-release "Windows Desktop" $ExeOut
    if ($LASTEXITCODE -ne 0) { throw "godot --export-release failed ($LASTEXITCODE)" }

    foreach ($req in @("PortlightBounty.exe", "PortlightBounty.pck", "portlight_godot.dll")) {
        $p = Join-Path $AbsOut $req
        if (-not (Test-Path $p) -or (Get-Item $p).Length -eq 0) {
            throw "Missing or empty exported file: $p"
        }
    }
    Write-Host "[export] OK: standalone bundle ready in $AbsOut"
} finally {
    Pop-Location
}
