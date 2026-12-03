# Package the x64 MSVC executable with the matching FFmpeg 8 runtime.
param([switch]$Archive)
$ErrorActionPreference = "Stop"
Set-Location (Split-Path -Parent $PSScriptRoot)

if (-not $env:FFMPEG_DIR) { throw "Set FFMPEG_DIR to the FFmpeg 8 shared SDK." }
$target = "x86_64-pc-windows-msvc"
cargo build --release --locked --target $target
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

$dist = New-Item -ItemType Directory -Force -Path "dist"
$build = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { "target" }
$exe = Join-Path $dist "arc-exporter.exe"
Copy-Item "$build/$target/release/arc-exporter.exe" $exe -Force
$files = @($exe)
foreach ($name in "avcodec-62", "avfilter-11", "avformat-62", "avutil-60", "swresample-6", "swscale-9") {
    $dll = Join-Path $dist "$name.dll"
    Copy-Item "$env:FFMPEG_DIR/bin/$name.dll" $dll -Force
    $files += $dll
}

if ($Archive) {
    $licenseDir = New-Item -ItemType Directory -Force -Path "$dist/license"
    Copy-Item "$env:FFMPEG_DIR/LICENSE" "$licenseDir/FFmpeg.txt" -Force
    $zipName = "arc-exporter-windows-x86_64.zip"
    $zip = Join-Path $dist $zipName
    Compress-Archive -LiteralPath ($files + $licenseDir.FullName) -DestinationPath $zip -Force
    $hash = (Get-FileHash $zip -Algorithm SHA256).Hash.ToLowerInvariant()
    Set-Content "$zip.sha256" "$hash  $zipName" -Encoding ascii
}
