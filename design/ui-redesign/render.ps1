param(
  [Parameter(Mandatory = $true)][string]$Html,
  [Parameter(Mandatory = $true)][string]$Out,
  [int]$Width = 1440,
  [int]$Height = 900,
  [double]$Scale = 2
)

$ErrorActionPreference = 'Stop'
$chrome = 'C:\Program Files\Google\Chrome\Application\chrome.exe'
$dir = Split-Path -Parent $MyInvocation.MyCommand.Path
$url = 'file:///' + ((Join-Path $dir $Html) -replace '\\', '/')
$outPath = Join-Path $dir $Out
$outDir = Split-Path -Parent $outPath
if (-not (Test-Path $outDir)) { New-Item -ItemType Directory -Force -Path $outDir | Out-Null }

# 每次用独立的临时 profile，避免 file:// 下的 CSS 缓存导致改动不生效
$profile = Join-Path $env:TEMP ('ph-render-' + [guid]::NewGuid().ToString('N'))

& $chrome --headless=new --disable-gpu --hide-scrollbars --incognito --user-data-dir="$profile" `
  --disk-cache-size=1 --virtual-time-budget=3000 `
  "--force-device-scale-factor=$Scale" "--window-size=$Width,$Height" `
  "--screenshot=$outPath" $url 2>&1 | Out-Null

if (Test-Path $outPath) {
  $item = Get-Item $outPath
  Write-Output ("OK  {0}  {1:N0} bytes" -f $item.Name, $item.Length)
} else {
  Write-Error "screenshot failed: $Out"
}
