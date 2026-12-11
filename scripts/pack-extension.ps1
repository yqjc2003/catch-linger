<#
.SYNOPSIS
  Builds a Chrome Web Store / Edge Add-ons ready ZIP of the PageHub browser extension.

.DESCRIPTION
  Copies only runtime files into a staging directory, strips the manifest "key"
  field (which pins the unpacked development ID and does not belong in a store
  upload), validates icons and version metadata, and writes a ZIP whose entries
  sit at the archive root (no wrapping folder), which is what the stores expect.

.PARAMETER OutFile
  Destination ZIP. Defaults to extension/pagehub-extension-store.zip.

.PARAMETER KeepKey
  Keep the manifest "key" field. Do not use for a first store upload.

.EXAMPLE
  pwsh -File scripts/pack-extension.ps1
  pwsh -File scripts/pack-extension.ps1 -OutFile dist/pagehub-cws.zip
#>
[CmdletBinding()]
param(
  [string]$OutFile,
  [switch]$KeepKey
)

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.IO.Compression
Add-Type -AssemblyName System.IO.Compression.FileSystem

$root = Split-Path -Parent $PSScriptRoot
$source = Join-Path $root 'extension'
if (-not $OutFile) { $OutFile = Join-Path $source 'pagehub-extension-store.zip' }
elseif (-not [System.IO.Path]::IsPathRooted($OutFile)) { $OutFile = Join-Path $root $OutFile }

# Runtime files only. Never ship the signing key or previously generated archives.
$runtime = @(
  'manifest.json',
  'background.js',
  'capture-page.js',
  'prepare-page.js',
  'icon16.png',
  'icon48.png',
  'icon128.png'
)
$locales = Get-ChildItem (Join-Path $source '_locales') -Recurse -File -ErrorAction SilentlyContinue |
  ForEach-Object { $_.FullName.Substring($source.Length + 1).Replace('\', '/') }

foreach ($name in $runtime) {
  if (-not (Test-Path (Join-Path $source $name))) { throw "Missing extension file: $name" }
}

$manifestPath = Join-Path $source 'manifest.json'
$manifest = Get-Content $manifestPath -Raw | ConvertFrom-Json
$version = $manifest.version
if ($version -notmatch '^\d+(\.\d+){0,3}$') { throw "Manifest version is not a valid Chrome version: $version" }
if ($manifest.manifest_version -ne 3) { throw 'Only Manifest V3 is accepted by the Chrome Web Store.' }

# The store review form asks for exactly these; warn when they drift.
$allowedPermissions = @('activeTab', 'contextMenus', 'scripting', 'nativeMessaging', 'storage')
$unexpected = @($manifest.permissions | Where-Object { $_ -notin $allowedPermissions })
if ($unexpected.Count) { Write-Warning "Permissions outside the documented set: $($unexpected -join ', ')" }

$desktopVersion = (Get-Content (Join-Path $root 'src-tauri/tauri.conf.json') -Raw | ConvertFrom-Json).version
if ($desktopVersion -ne $version) {
  Write-Warning "Extension version $version differs from desktop version $desktopVersion; bump the extension before each store upload."
}

# The "key" field only pins the ID of unpacked builds. Store uploads must omit it.
$pinnedId = $null
if ($manifest.PSObject.Properties.Name -contains 'key') {
  $pinnedId = & {
    $bytes = [Convert]::FromBase64String($manifest.key)
    $hex = (([System.Security.Cryptography.SHA256]::HashData($bytes)[0..15]) | ForEach-Object { $_.ToString('x2') }) -join ''
    -join ($hex.ToCharArray() | ForEach-Object { [char](97 + [Convert]::ToInt32([string]$_, 16)) })
  }
  if ($KeepKey) {
    Write-Warning "Keeping manifest key (unpacked ID $pinnedId). Store uploads should omit it."
  } else {
    $manifest.PSObject.Properties.Remove('key')
    Write-Host "Stripped manifest key (unpacked builds were pinned to $pinnedId)"
  }
}

$staging = Join-Path ([System.IO.Path]::GetTempPath()) ("pagehub-ext-" + [guid]::NewGuid().ToString('N'))
try {
  New-Item -ItemType Directory -Path $staging -Force | Out-Null
  foreach ($name in $runtime) {
    $target = Join-Path $staging $name
    New-Item -ItemType Directory -Path (Split-Path -Parent $target) -Force | Out-Null
    Copy-Item (Join-Path $source $name) $target
  }
  foreach ($relative in $locales) {
    $target = Join-Path $staging $relative
    New-Item -ItemType Directory -Path (Split-Path -Parent $target) -Force | Out-Null
    Copy-Item (Join-Path $source $relative) $target
  }

  # Re-serialise the manifest so the key removal is what actually ships.
  $json = $manifest | ConvertTo-Json -Depth 10
  [System.IO.File]::WriteAllText((Join-Path $staging 'manifest.json'), $json, [System.Text.UTF8Encoding]::new($false))

  # Store icon must be exactly 128x128; the listing preview uses it verbatim.
  $iconCheck = @{
    'icon16.png'  = 16
    'icon48.png'  = 48
    'icon128.png' = 128
  }
  Add-Type -AssemblyName System.Drawing
  foreach ($name in $iconCheck.Keys) {
    $image = [System.Drawing.Image]::FromFile((Join-Path $staging $name))
    try {
      if ($image.Width -ne $iconCheck[$name] -or $image.Height -ne $iconCheck[$name]) {
        throw "$name is $($image.Width)x$($image.Height); expected $($iconCheck[$name])x$($iconCheck[$name])."
      }
    } finally { $image.Dispose() }
  }

  if (Test-Path $OutFile) { Remove-Item $OutFile -Force }
  New-Item -ItemType Directory -Path (Split-Path -Parent $OutFile) -Force | Out-Null
  [System.IO.Compression.ZipFile]::CreateFromDirectory(
    $staging, $OutFile, [System.IO.Compression.CompressionLevel]::Optimal, $false,
    [System.Text.UTF8Encoding]::new($false))

  $archive = [System.IO.Compression.ZipFile]::OpenRead($OutFile)
  try {
    $entries = $archive.Entries | ForEach-Object { "$($_.FullName)  ($($_.Length) B)" }
    $packed = $archive.Entries | ForEach-Object { $_.FullName }
  } finally { $archive.Dispose() }
} finally {
  Remove-Item $staging -Recurse -Force -ErrorAction SilentlyContinue
}

# A wrapping folder is the most common upload rejection; every entry must be at the root.
if (@($packed | Where-Object { $_ -like 'extension/*' }).Count) { throw 'Archive must not wrap files in a folder.' }

$size = (Get-Item $OutFile).Length
Write-Host ''
Write-Host "Wrote $OutFile ($size bytes, version $version)"
$entries | ForEach-Object { Write-Host "  $_" }
Write-Host ''
Write-Host 'Next: upload this ZIP in the Chrome Web Store developer dashboard, then read the'
Write-Host 'store-assigned extension ID and add it to allowed_origins in src-tauri/installer-hooks.nsh.'
