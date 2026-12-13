$ErrorActionPreference = "Stop"

$root = Split-Path -Parent $MyInvocation.MyCommand.Path
$dist = Join-Path $root "dist"
$appExe = Join-Path $root "target\release\app_removal_manager.exe"
$nsisScript = Join-Path $root "installer\AppRemovalManager.nsi"
$setupExe = Join-Path $dist "AppRemovalManagerSetup.exe"
$appVersion = (Get-Content -LiteralPath (Join-Path $root "Cargo.toml") | Select-String '^version\s*=\s*"([0-9]+\.[0-9]+\.[0-9]+)"' | Select-Object -First 1).Matches.Groups[1].Value
if (-not $appVersion) { throw "Unable to determine package version from Cargo.toml" }
$fileVersion = "$appVersion.0"
$versionedSetup = Join-Path $dist "AppRemovalManagerSetup-v$appVersion.exe"

Set-Location $root

function Invoke-Checked {
    param([Parameter(ValueFromRemainingArguments = $true)][string[]] $Command)

    & $Command[0] @($Command | Select-Object -Skip 1)
    if ($LASTEXITCODE -ne 0) {
        throw "Command failed: $($Command -join ' ')"
    }
}

function Find-MakeNsis {
    $command = Get-Command "makensis.exe" -ErrorAction SilentlyContinue
    if ($command) {
        return $command.Source
    }

    $candidates = @(
        (Join-Path $root "tools\nsis\nsis-3.12\makensis.exe"),
        (Join-Path $root "tools\nsis\makensis.exe"),
        "C:\Program Files (x86)\NSIS\makensis.exe",
        "C:\Program Files\NSIS\makensis.exe"
    )

    foreach ($candidate in $candidates) {
        if (Test-Path -LiteralPath $candidate) {
            return $candidate
        }
    }

    throw "NSIS 3.x was not found. Install NSIS or extract it under tools\nsis."
}

Write-Host "Building App Removal Manager v$appVersion..."
Invoke-Checked cargo build --locked --release --bin app_removal_manager

New-Item -ItemType Directory -Force -Path $dist | Out-Null
$appSizeKb = [math]::Ceiling((Get-Item -LiteralPath $appExe).Length / 1KB)
if ((Get-Item -LiteralPath $appExe).VersionInfo.ProductVersion -ne $appVersion) {
    throw "Application version differs from Cargo.toml. Check the release executable."
}
$makeNsis = Find-MakeNsis

Write-Host "Building Unicode NSIS installer..."
& $makeNsis "/INPUTCHARSET" "UTF8" "/DAPP_VERSION=$appVersion" "/DAPP_FILE_VERSION=$fileVersion" "/DAPP_SIZE_KB=$appSizeKb" "/DSETUP_OUTPUT=$versionedSetup" $nsisScript
if ($LASTEXITCODE -ne 0) {
    throw "Command failed: makensis.exe"
}

if (-not (Test-Path -LiteralPath $versionedSetup) -or (Get-Item -LiteralPath $versionedSetup).VersionInfo.ProductVersion -ne $appVersion) {
    throw "NSIS did not create an installer with the expected version: $versionedSetup"
}

Copy-Item -LiteralPath $versionedSetup -Destination $setupExe -Force
Write-Host "Created setup: $versionedSetup"
Write-Host "Current setup: $setupExe"
