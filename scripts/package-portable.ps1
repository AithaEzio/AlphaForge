<#
.SYNOPSIS
Builds AlphaForge with embedded production frontend assets and creates
a ready-to-extract portable Windows x64 ZIP (like PoseSnap releases).
#>
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

$pkg = Get-Content "$root\package.json" -Raw | ConvertFrom-Json
$version = $pkg.version

Write-Host "1/5 Generating icons..." -ForegroundColor Cyan
npm run icons
if ($LASTEXITCODE) { throw "Icon generation failed" }

Write-Host "2/5 Checking, testing, and building frontend..." -ForegroundColor Cyan
npm run check
if ($LASTEXITCODE) { throw "svelte-check failed" }
npm test
if ($LASTEXITCODE) { throw "Frontend tests failed" }
npm run build
if ($LASTEXITCODE) { throw "Frontend build failed" }

Write-Host "3/5 Running Rust unit tests..." -ForegroundColor Cyan
Push-Location "$root\src-tauri"
try {
    cargo test --offline
    if ($LASTEXITCODE) { throw "Rust tests failed" }
} finally {
    Pop-Location
}

Write-Host "4/5 Building release desktop binary with embedded dist/..." -ForegroundColor Cyan
npx tauri build --no-bundle -- --offline
if ($LASTEXITCODE) { throw "Tauri release build failed" }

Write-Host "5/5 Assembling portable folder & release ZIP..." -ForegroundColor Cyan
$distRoot = Join-Path $root "dist-portable"
$outDir = Join-Path $distRoot "AlphaForge"
$zipPath = Join-Path $distRoot "AlphaForge-$version-Windows-x64.zip"

if (Test-Path $outDir) { Remove-Item $outDir -Recurse -Force }
if (Test-Path $zipPath) { Remove-Item $zipPath -Force }

foreach ($sub in '', 'data', 'models', 'runtime\onnxruntime', 'runtime\visioncpp', 'logs', 'temp') {
    New-Item -ItemType Directory -Path (Join-Path $outDir $sub) -Force | Out-Null
}

Copy-Item "$root\src-tauri\target\release\AlphaForge.exe" "$outDir\AlphaForge.exe"
Copy-Item "$root\README.md" "$outDir\README.md"
if (Test-Path "$root\LICENSE") { Copy-Item "$root\LICENSE" "$outDir\LICENSE" }
if (Test-Path "$root\src-tauri\licenses") { Copy-Item "$root\src-tauri\licenses" "$outDir\licenses" -Recurse }

Compress-Archive -Path $outDir -DestinationPath $zipPath -CompressionLevel Optimal -Force

$exeMb = [math]::Round((Get-Item "$outDir\AlphaForge.exe").Length / 1MB, 2)
$zipMb = [math]::Round((Get-Item $zipPath).Length / 1MB, 2)
$hash = (Get-FileHash -Algorithm SHA256 -Path $zipPath).Hash.ToLowerInvariant()
"$hash  AlphaForge-$version-Windows-x64.zip" | Set-Content -Path "$zipPath.sha256" -Encoding ASCII

Write-Host "Portable folder : $outDir (AlphaForge.exe: $exeMb MB)" -ForegroundColor Green
Write-Host "Release ZIP     : $zipPath ($zipMb MB)" -ForegroundColor Green
Write-Host "SHA-256         : $hash" -ForegroundColor Green
