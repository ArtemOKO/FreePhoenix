# Installs, starts, updates and removes the files made by build.ps1.
$ErrorActionPreference = 'Stop'
Set-Location (Join-Path $PSScriptRoot '..\..')

$version = (Select-String -Path Cargo.toml -Pattern '^version = "([0-9.]+)"$' | Select-Object -First 1).Matches[0].Groups[1].Value
$setup = "dist\FreePhoenix-$version-windows-x64-setup.exe"
$app = Join-Path $env:LOCALAPPDATA 'Programs\FreePhoenix'
$shortcut = Join-Path ([Environment]::GetFolderPath('Programs')) 'FreePhoenix.lnk'
$uninstallKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\{6E0E7C0B-3F0C-4B8E-9C55-0B7E8E6C9F21}_is1'

function Assert([bool] $Condition, [string] $Message) {
    if (-not $Condition) { throw "Failed: $Message" }
    Write-Output "ok: $Message"
}

function Invoke-Silent([string] $Path) {
    $process = Start-Process $Path '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART' -Wait -PassThru
    Assert ($process.ExitCode -eq 0) "$(Split-Path -Leaf $Path) exits with 0"
}

function Assert-Version([string] $Exe) {
    # The pipe makes PowerShell wait for a program without a console.
    $output = (& $Exe --version | Out-String).Trim()
    Assert ($output -eq "freephoenix $version") "$Exe prints '$output'"
}

Invoke-Silent $setup
Assert-Version "$app\freephoenix.exe"
Assert (Test-Path $shortcut) 'Start menu shortcut exists'
Assert ((Get-ItemProperty $uninstallKey).DisplayVersion -eq $version) 'Settings can remove the app'
Assert (-not (Test-Path "$app\portable")) 'installed copy is not portable'

Invoke-Silent $setup
Assert-Version "$app\freephoenix.exe"

Invoke-Silent "$app\unins000.exe"
# The uninstaller finishes in a copy of itself, so its files go a bit later.
foreach ($attempt in 1..20) { if (-not (Test-Path $app)) { break }; Start-Sleep 1 }
Assert (-not (Test-Path $app)) 'program folder is gone'
Assert (-not (Test-Path $shortcut)) 'Start menu shortcut is gone'
Assert (-not (Test-Path $uninstallKey)) 'entry in Settings is gone'

$folder = 'target\portable-test'
if (Test-Path $folder) { Remove-Item -Recurse -Force $folder }
Expand-Archive "dist\FreePhoenix-$version-windows-x64-portable.zip" $folder
Assert-Version "$folder\FreePhoenix\freephoenix.exe"
Assert (Test-Path "$folder\FreePhoenix\portable") 'portable marker is in the zip'
