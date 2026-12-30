$ErrorActionPreference = 'Stop'

$projectRoot = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
$manifest = Join-Path $projectRoot 'Cargo.toml'
$exe = Join-Path $projectRoot 'target\release\teacher-tracker.exe'
$distRoot = Join-Path $projectRoot 'dist'
$stage = Join-Path $distRoot 'TeacherTracker-Windows-x64'
$zip = Join-Path $distRoot 'TeacherTracker-Windows-x64.zip'

cargo build --release --locked --manifest-path $manifest
if ($LASTEXITCODE -ne 0) { throw 'Rust build failed.' }

New-Item -ItemType Directory -Force -Path $stage | Out-Null
Copy-Item -Force $exe $stage
Copy-Item -Force (Join-Path $projectRoot 'README.md') $stage
if (Test-Path $zip) { Remove-Item -Force $zip }
Compress-Archive -Path (Join-Path $stage '*') -DestinationPath $zip
Write-Host "Created $zip"
