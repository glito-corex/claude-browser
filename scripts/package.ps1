# Assemble la distribution a partir de l'archive produite par la compilation,
# puis lance les tests Rust avec ce navigateur.
param(
    [Parameter(Mandatory)][string]$InputDir,
    [Parameter(Mandatory)][string]$OutputDir,
    [string]$ExpectedProductName = 'Claude Browser'
)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot

$zips = @(Get-ChildItem $InputDir -Filter '*.zip')
if ($zips.Count -ne 1) { throw "une seule archive attendue dans $InputDir, trouve $($zips.Count)" }

$temp = Join-Path $OutputDir '_extract'
Expand-Archive $zips[0].FullName -DestinationPath $temp -Force
$chrome = @(Get-ChildItem $temp -Recurse -Filter 'chrome.exe')
if ($chrome.Count -ne 1) { throw "chrome.exe introuvable dans l'archive" }

$app = Join-Path $OutputDir 'claude-browser'
Move-Item $chrome[0].DirectoryName $app
if (Test-Path $temp) { Remove-Item -Recurse -Force $temp }

$exe = Join-Path $app 'claude-browser.exe'
Rename-Item (Join-Path $app 'chrome.exe') 'claude-browser.exe'
$manifest = Join-Path $app 'chrome.VisualElementsManifest.xml'
if (Test-Path $manifest) { Rename-Item $manifest 'claude-browser.VisualElementsManifest.xml' }
Remove-Item (Join-Path $app 'chromedriver.exe') -ErrorAction SilentlyContinue
Copy-Item (Join-Path $root 'licence') (Join-Path $app 'LICENSE-claude-nav.txt')

$product = (Get-Item $exe).VersionInfo.ProductName
if ($product -ne $ExpectedProductName) {
    throw "nom de produit '$product', attendu '$ExpectedProductName'"
}

$env:CLAUDE_NAV_CHROME = (Resolve-Path $exe).Path
cargo test --manifest-path (Join-Path $root 'Cargo.toml') -- --include-ignored
if ($LASTEXITCODE -ne 0) { throw 'les tests ont echoue avec le navigateur compile' }
Write-Output "Distribution prete : $app"
