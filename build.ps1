# Agent2API Pirten plugin build script
# Steps: manifest BOM check -> target check -> wasm build -> ABI verify -> privacy scan -> stage -> pack + sha256
$ErrorActionPreference = 'Stop'
Set-Location (Split-Path -Parent $MyInvocation.MyCommand.Path)

$Root    = $PSScriptRoot
$Version = (Get-Content (Join-Path $Root 'pack.json') -Raw -Encoding UTF8 | ConvertFrom-Json).version
$Id      = (Get-Content (Join-Path $Root 'pack.json') -Raw -Encoding UTF8 | ConvertFrom-Json).id
$WasmSrc = Join-Path $Root 'target\wasm32-unknown-unknown\release\agent2api_wasm_pirten.wasm'
$Dist    = Join-Path $Root 'dist'
$Stage   = Join-Path $Root 'staging'

Write-Host '== 1/7 manifest BOM check ==' -ForegroundColor Cyan
foreach ($name in @('pack.json', 'wasm.json')) {
    $bytes = [System.IO.File]::ReadAllBytes((Join-Path $Root $name))
    if ($bytes.Length -ge 3 -and $bytes[0] -eq 0xEF -and $bytes[1] -eq 0xBB -and $bytes[2] -eq 0xBF) {
        throw ($name + ' has UTF-8 BOM; host rejects it')
    }
    $text = [System.Text.Encoding]::UTF8.GetString($bytes)
    try { $null = $text | ConvertFrom-Json -ErrorAction Stop }
    catch { throw ($name + ' JSON parse failed: ' + $_.Exception.Message) }
}
Write-Host '  manifests are BOM-free and parseable'

Write-Host '== 2/7 target check ==' -ForegroundColor Cyan
$targets = & rustup target list --installed 2>$null
if ($targets -notcontains 'wasm32-unknown-unknown') {
    rustup target add wasm32-unknown-unknown
}

Write-Host '== 3/7 wasm build ==' -ForegroundColor Cyan
Push-Location $Root
# remap-path-prefix: strip local build paths (usernames, download dirs) from the binary.
# 用户名从环境变量读，不写死在仓库里 —— 否则构建脚本本身就会把账户名公开出去。
# 顺序要点：Rust 的 remap 按声明顺序匹配，短前缀在前会把长路径截断成 cargo-home 下的用户名目录。
$userHome = $env:USERPROFILE
if (-not $userHome) { $userHome = (Join-Path $env:SystemDrive ('\Users\' + $env:USERNAME)) }
$remap = @(
    ('--remap-path-prefix=' + $Root + '=plugin'),
    ('--remap-path-prefix=' + $userHome + '=cargo-home'),
    ('--remap-path-prefix=' + ($userHome -replace '\\', '/') + '=cargo-home')
)
$env:RUSTFLAGS = $remap -join ' '
Write-Host ('  remap: ' + $userHome + ' -> cargo-home')
Write-Host ('  RUSTFLAGS: ' + $env:RUSTFLAGS)
cargo build --release --target wasm32-unknown-unknown
if ($LASTEXITCODE -ne 0) { Pop-Location; throw 'wasm build failed' }
Pop-Location

Write-Host '== 4/7 ABI verify ==' -ForegroundColor Cyan
node (Join-Path $Root 'scripts\verify-abi.mjs')
if ($LASTEXITCODE -ne 0) { throw 'ABI verification failed' }

Write-Host '== 5/7 privacy scan ==' -ForegroundColor Cyan
node (Join-Path $Root 'scripts\scan-privacy.mjs')
if ($LASTEXITCODE -ne 0) { throw 'privacy scan failed' }

Write-Host '== 6/7 stage ==' -ForegroundColor Cyan
if (Test-Path $Stage) { Remove-Item $Stage -Recurse -Force }
New-Item -ItemType Directory -Path $Stage | Out-Null
New-Item -ItemType Directory -Path (Join-Path $Stage 'assets') | Out-Null
Copy-Item (Join-Path $Root 'pack.json')  $Stage
Copy-Item (Join-Path $Root 'wasm.json')  $Stage
Copy-Item $WasmSrc (Join-Path $Stage 'pirten.wasm')
Copy-Item (Join-Path $Root 'assets\logo.svg') (Join-Path $Stage 'assets\logo.svg')

$entries = @('pack.json', 'wasm.json', 'pirten.wasm', 'assets/logo.svg')
foreach ($entry in $entries) {
    $rel = $entry.Replace('/', [char]92)
    $path = Join-Path $Stage $rel
    if (-not (Test-Path $path)) { throw ('staging missing entry: ' + $entry) }
}

Write-Host '== 7/7 pack + sha256 ==' -ForegroundColor Cyan
New-Item -ItemType Directory -Force -Path $Dist | Out-Null
$Zip = Join-Path $Dist ($Id + '-' + $Version + '-wasm32-unknown-unknown.zip')
if (Test-Path $Zip) { Remove-Item $Zip -Force }

$FixedTime = [datetime]'2026-01-01T00:00:00Z'
Add-Type -AssemblyName System.IO.Compression
Add-Type -AssemblyName System.IO.Compression.FileSystem
$stream = [System.IO.File]::Open($Zip, [System.IO.FileMode]::CreateNew)
$archive = New-Object System.IO.Compression.ZipArchive($stream, [System.IO.Compression.ZipArchiveMode]::Create)
foreach ($entry in $entries) {
    $rel = $entry.Replace('/', [char]92)
    $source = Join-Path $Stage $rel
    $item = $archive.CreateEntry($entry, [System.IO.Compression.CompressionLevel]::Optimal)
    $item.LastWriteTime = $FixedTime
    $itemStream = $item.Open()
    $fileStream = [System.IO.File]::OpenRead($source)
    $fileStream.CopyTo($itemStream)
    $fileStream.Dispose()
    $itemStream.Dispose()
}
$archive.Dispose()
$stream.Dispose()

$hash = (Get-FileHash $Zip -Algorithm SHA256).Hash.ToLower()
$hash | Out-File -FilePath ($Zip + '.sha256') -Encoding ascii -NoNewline

Remove-Item $Stage -Recurse -Force

$size = (Get-Item $Zip).Length
Write-Host ''
Write-Host ('artifact: ' + $Zip) -ForegroundColor Green
Write-Host ('size: ' + $size + ' bytes')
Write-Host ('sha256: ' + $hash)
if ($size -gt 25165824) { Write-Warning 'artifact exceeds 24 MiB limit' }
