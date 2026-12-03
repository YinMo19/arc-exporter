# Build the x64 MSVC executable once and package it with and without FFmpeg.
param([switch]$Archive)
$ErrorActionPreference = "Stop"
Set-Location (Split-Path -Parent $PSScriptRoot)

if (-not $env:FFMPEG_DIR) { throw "Set FFMPEG_DIR to the FFmpeg 8 shared SDK." }
$target = "x86_64-pc-windows-msvc"
cargo build --release --locked --target $target
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

$dist = New-Item -ItemType Directory -Force -Path "dist"
$build = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { "target" }
$stage = if ($Archive) {
    New-Item -ItemType Directory (Join-Path ([IO.Path]::GetTempPath()) ([guid]::NewGuid()))
} else {
    $dist
}
function Write-ReleaseZip($name, $contents) {
    $zip = Join-Path $dist $name
    Compress-Archive -Path $contents -DestinationPath $zip -Force
    $hash = (Get-FileHash $zip -Algorithm SHA256).Hash.ToLowerInvariant()
    Set-Content "$zip.sha256" "$hash  $name" -Encoding ascii
}

try {
    Copy-Item "$build/$target/release/arc-exporter.exe" $stage -Force
    foreach ($name in "avcodec-62", "avfilter-11", "avformat-62", "avutil-60", "swresample-6", "swscale-9") {
        Copy-Item "$env:FFMPEG_DIR/bin/$name.dll" $stage -Force
    }
    if ($Archive) {
        $licenseDir = New-Item -ItemType Directory "$stage/license"
        Copy-Item "$env:FFMPEG_DIR/LICENSE" "$licenseDir/FFmpeg.txt"
        Write-ReleaseZip "arc-exporter-windows-x86_64-cli.zip" "$stage/arc-exporter.exe"
        Write-ReleaseZip "arc-exporter-windows-x86_64.zip" "$stage/*"
    }
} finally {
    if ($Archive) { Remove-Item -LiteralPath $stage.FullName -Recurse -Force }
}
