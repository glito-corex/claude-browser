# Telecharge le Chromium officiel "Chrome for Testing" (canal Stable, win64).
# Utilise en local et, plus tard, par GitHub Actions.
# Usage : fetch-chromium.ps1 [-Version 159.0.8154.112] [-Destination .chromium]
param(
    [string]$Version,
    [string]$Destination = (Join-Path $PSScriptRoot '..\.chromium')
)
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12

if (-not $Version) {
    $api = 'https://googlechromelabs.github.io/chrome-for-testing/last-known-good-versions.json'
    $Version = (Invoke-RestMethod $api).channels.Stable.version
}

New-Item -ItemType Directory -Force $Destination | Out-Null
$exe = Join-Path $Destination 'chrome-win64\chrome.exe'
$stamp = Join-Path $Destination 'VERSION'
if ((Test-Path $exe) -and (Test-Path $stamp) -and ((Get-Content $stamp) -eq $Version)) {
    Write-Output "Chromium $Version deja present : $exe"
    exit 0
}

$url = "https://storage.googleapis.com/chrome-for-testing-public/$Version/win64/chrome-win64.zip"
$zip = Join-Path $Destination 'chrome-win64.zip'
Write-Output "Telechargement de $url"
Invoke-WebRequest $url -OutFile $zip -UseBasicParsing

$old = Join-Path $Destination 'chrome-win64'
if (Test-Path $old) { Remove-Item -Recurse -Force $old }
Expand-Archive $zip -DestinationPath $Destination -Force
Remove-Item $zip
if (-not (Test-Path $exe)) { throw "chrome.exe introuvable apres extraction" }
Set-Content $stamp $Version
Write-Output "Chromium $Version installe : $exe"
