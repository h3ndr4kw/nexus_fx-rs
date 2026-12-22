<#
.SYNOPSIS
  Builds NexusFX-rs for Windows and packages it for distribution.

.DESCRIPTION
  Produces, under dist\:
    NexusFX-rs-<version>-win-x64\          the app folder, ready to run
    NexusFX-rs-<version>-win-x64.zip       that folder zipped (portable)
    NexusFX-rs-<version>-setup.exe         Inno Setup installer

  The version comes from the workspace Cargo.toml ([workspace.package]). The release exe is
  checked to be a window app (no console window) and smoke-tested against a
  throwaway home folder, and the Visual C++ runtime DLLs it imports are copied
  in, so the package runs on a PC without the VC++ Redistributable.

.PARAMETER SkipBuild
  Package the existing target\release\nexus-app.exe instead of building.

.PARAMETER NoInstaller
  Skip the Inno Setup installer and produce only the folder and zip.

.PARAMETER Jobs
  Parallel compile jobs for cargo (default 1: the build is memory hungry).

.EXAMPLE
  .\scripts\package.ps1
#>
param(
    [switch]$SkipBuild,
    [switch]$NoInstaller,
    [int]$Jobs = 1
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

function Write-Step($msg) { Write-Host "==> $msg" -ForegroundColor Cyan }

# --- Version ---------------------------------------------------------------
$manifest = Join-Path $root 'Cargo.toml'
$versionLine = Select-String -Path $manifest -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1
if (-not $versionLine) { throw "No version line in $manifest" }
$version = $versionLine.Matches[0].Groups[1].Value
Write-Step "Packaging NexusFX-rs $version"

$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $root 'target' }
$built = Join-Path $target 'release\nexus-app.exe'
$exeName = 'nexus-fx-rs.exe'

# --- Build -----------------------------------------------------------------
if (-not $SkipBuild) {
    Write-Step 'Building the release exe (cargo)'
    cargo build --release -p nexus-app -j $Jobs
    if ($LASTEXITCODE -ne 0) { throw 'cargo build --release failed' }
}
if (-not (Test-Path $built)) { throw "No build found at $built. Run without -SkipBuild." }

# --- Checks ----------------------------------------------------------------
# PE optional header: Subsystem 2 is a window app, 3 a console app.
$bytes = [System.IO.File]::ReadAllBytes($built)
$pe = [BitConverter]::ToInt32($bytes, 0x3C)
$subsystem = [BitConverter]::ToUInt16($bytes, $pe + 24 + 68)
if ($subsystem -ne 2) { throw "The release exe is not a window app (subsystem $subsystem): a console window would open beside it." }

Write-Step 'Smoke test (throwaway home folder)'
$smokeHome = Join-Path ([System.IO.Path]::GetTempPath()) ("nexusfx-rs-smoke-" + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Force (Join-Path $smokeHome 'Documents') | Out-Null
$saved = @{ USERPROFILE = $env:USERPROFILE; HOME = $env:HOME; NEXUS_DOCUMENTS_DIR = $env:NEXUS_DOCUMENTS_DIR }
try {
    $env:USERPROFILE = $smokeHome
    $env:HOME = $smokeHome
    $env:NEXUS_DOCUMENTS_DIR = Join-Path $smokeHome 'Documents'
    $proc = Start-Process -FilePath $built -ArgumentList '--smoke' -PassThru -Wait -WindowStyle Hidden
    if ($proc.ExitCode -ne 0) { throw "Smoke test failed (exit $($proc.ExitCode))." }
} finally {
    foreach ($k in $saved.Keys) { Set-Item "env:$k" $saved[$k] }
    Remove-Item -Recurse -Force $smokeHome -ErrorAction SilentlyContinue
}

# --- Stage -----------------------------------------------------------------
$dist = Join-Path $root 'dist'
$name = "NexusFX-rs-$version-win-x64"
$stage = Join-Path $dist $name
$zip = Join-Path $dist "$name.zip"

Write-Step "Staging $stage"
New-Item -ItemType Directory -Force $dist | Out-Null
if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
New-Item -ItemType Directory -Force $stage | Out-Null
Copy-Item $built (Join-Path $stage $exeName)

# --- Visual C++ runtime ----------------------------------------------------
Write-Step 'Bundling the Visual C++ runtime'
$vswhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
if (-not (Test-Path $vswhere)) { throw 'vswhere.exe not found; Visual Studio (or its Build Tools) with the C++ workload is required.' }
$vs = & $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
if (-not $vs) { throw 'No Visual Studio install with the C++ tools was found.' }

$crt = Get-ChildItem "$vs\VC\Redist\MSVC\*\x64\Microsoft.VC*.CRT" -Directory -ErrorAction SilentlyContinue |
    Sort-Object FullName -Descending | Select-Object -First 1
if (-not $crt) { throw "No VC++ redist folder under $vs\VC\Redist\MSVC." }

$dumpbin = Get-ChildItem "$vs\VC\Tools\MSVC\*\bin\Hostx64\x64\dumpbin.exe" -ErrorAction SilentlyContinue |
    Sort-Object FullName -Descending | Select-Object -First 1

$available = Get-ChildItem $crt.FullName -Filter *.dll | ForEach-Object { $_.Name.ToLower() }
$needed = [System.Collections.Generic.HashSet[string]]::new()
if ($dumpbin) {
    # Copy exactly the runtime DLLs the exe imports.
    & $dumpbin.FullName /nologo /dependents (Join-Path $stage $exeName) |
        ForEach-Object { $_.Trim().ToLower() } |
        Where-Object { $available -contains $_ } |
        ForEach-Object { [void]$needed.Add($_) }
} else {
    Write-Warning 'dumpbin not found; bundling the usual runtime DLLs.'
    'vcruntime140.dll', 'vcruntime140_1.dll', 'msvcp140.dll' | ForEach-Object { [void]$needed.Add($_) }
}
foreach ($dll in $needed) {
    Copy-Item (Join-Path $crt.FullName $dll) $stage -Force
    Write-Host "    + $dll"
}

# --- Zip -------------------------------------------------------------------
Write-Step "Creating $zip"
if (Test-Path $zip) { Remove-Item -Force $zip }
Compress-Archive -Path $stage -DestinationPath $zip -CompressionLevel Optimal

# --- Installer -------------------------------------------------------------
$setup = $null
if (-not $NoInstaller) {
    $iscc = (Get-Command iscc.exe -ErrorAction SilentlyContinue).Source
    if (-not $iscc) {
        $iscc = @(
            "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe",
            "$env:ProgramFiles\Inno Setup 6\ISCC.exe",
            "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe"
        ) | Where-Object { Test-Path $_ } | Select-Object -First 1
    }
    if ($iscc) {
        Write-Step 'Building installer (Inno Setup)'
        & $iscc /Q "/DAppVersion=$version" "/DSourceDir=$stage" "/DOutputDir=$dist" (Join-Path $root 'installer\nexusfx-rs.iss')
        if ($LASTEXITCODE -ne 0) { throw 'Inno Setup compile failed' }
        $setup = Join-Path $dist "NexusFX-rs-$version-setup.exe"
    } else {
        Write-Warning 'Inno Setup 6 not found, skipping the installer. Install it with: winget install JRSoftware.InnoSetup'
    }
}

# --- Summary ---------------------------------------------------------------
Write-Host ''
Write-Step 'Done'
foreach ($f in @($zip, $setup) | Where-Object { $_ }) {
    '    {0}  ({1:N1} MB)' -f $f, ((Get-Item $f).Length / 1MB) | Write-Host
}
