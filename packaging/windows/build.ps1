# Builds the installer and the portable zip into dist\ from
# target\release\freephoenix.exe. Needs Inno Setup 7 (ISCC.exe).
param([Parameter(Mandatory)] [string] $Iscc)

$ErrorActionPreference = 'Stop'
Set-Location (Join-Path $PSScriptRoot '..\..')

$match = Select-String -Path Cargo.toml -Pattern '^version = "([0-9.]+)"$' | Select-Object -First 1
if (-not $match) { throw 'No supported version in Cargo.toml' }
$version = $match.Matches[0].Groups[1].Value

New-Item -ItemType Directory -Force dist | Out-Null

& $Iscc /Qp "/DAppVersion=$version" packaging\windows\installer.iss
if ($LASTEXITCODE -ne 0) { throw "ISCC failed with code $LASTEXITCODE" }

$stage = 'target\portable\FreePhoenix'
if (Test-Path target\portable) { Remove-Item -Recurse -Force target\portable }
New-Item -ItemType Directory -Force $stage | Out-Null
Copy-Item target\release\freephoenix.exe, LICENSE-MIT, LICENSE-APACHE, THIRD-PARTY-LICENSES.txt $stage
# The marker that makes the app keep its files in data\ next to the exe.
New-Item -ItemType File (Join-Path $stage 'portable') | Out-Null
Compress-Archive -Path $stage -DestinationPath "dist\FreePhoenix-$version-windows-x64-portable.zip" -Force
