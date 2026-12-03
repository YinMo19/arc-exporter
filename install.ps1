# Install the latest Windows x64 release into .\arc-exporter.
param([string]$InstallDir = (Join-Path $PWD 'arc-exporter'))

$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue' # Windows PowerShell 5.1 redraws progress on every chunk.
$runtime = 'avcodec-62.dll', 'avfilter-11.dll', 'avformat-62.dll', 'avutil-60.dll', 'swresample-6.dll', 'swscale-9.dll'

function Test-SharedRuntime($destination) {
    $directories = @($destination, [Environment]::SystemDirectory) + $env:Path.Split(';')
    $directories = $directories | ForEach-Object { $_.Trim('"') } | Where-Object { $_ -and [IO.Path]::IsPathRooted($_) }

    foreach ($dll in $runtime) {
        if (-not ($directories | Where-Object { [IO.File]::Exists([IO.Path]::Combine($_, $dll)) } | Select-Object -First 1)) {
            return $false
        }
    }
    return $true
}

function Get-Package($name, $scratch) {
    $asset = $release.assets | Where-Object name -eq $name
    if ($asset.digest -notmatch '^sha256:[0-9a-f]{64}$') { throw "Missing release digest for $name." }

    Write-Host "Downloading $name"
    $archive = Join-Path $scratch $name
    Invoke-WebRequest -UseBasicParsing $asset.browser_download_url -OutFile $archive
    if ("sha256:$((Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash)" -ne $asset.digest) {
        throw "SHA-256 mismatch for $name."
    }

    $stage = Join-Path $scratch ([IO.Path]::GetFileNameWithoutExtension($name))
    Expand-Archive -LiteralPath $archive -DestinationPath $stage
    return $stage
}

function Test-Executable($exe, $workingDirectory) {
    $start = New-Object Diagnostics.ProcessStartInfo
    $start.FileName = $exe
    $start.Arguments = '--version'
    $start.WorkingDirectory = $workingDirectory
    $start.UseShellExecute = $false
    $start.RedirectStandardOutput = $true
    try { $process = [Diagnostics.Process]::Start($start) }
    catch [System.ComponentModel.Win32Exception] { return }
    try {
        if (-not $process.WaitForExit(10000)) {
            $process.Kill()
            $process.WaitForExit()
            return
        }
        $version = $process.StandardOutput.ReadToEnd().Trim()
        if ($process.ExitCode -eq 0 -and $version -like 'arc-exporter *') { return $version }
    } finally {
        $process.Dispose()
    }
}

# Antivirus and x64 emulation can briefly hold an executable after --version exits.
function Remove-InstallItem($path) {
    for ($attempt = 0; ; $attempt++) {
        try {
            Remove-Item -LiteralPath $path -Recurse -Force
            return
        } catch {
            if (-not (Test-Path -LiteralPath $path)) { return }
            if ($attempt -ge 12) { throw }
            Start-Sleep -Milliseconds 250
        }
    }
}

function Install-Package($files, $stage, $destination, $scratch) {
    $version = $null
    $installed = @()
    $backups = @{}
    try {
        foreach ($name in $files) {
            $source = Join-Path $stage $name
            $target = Join-Path $destination $name
            [IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($target)) | Out-Null
            if ([IO.File]::Exists($target)) {
                $backup = Join-Path $scratch ('previous-' + [IO.Path]::GetFileName($name))
                [IO.File]::Replace($source, $target, $backup)
                $backups[$name] = $backup
            } else {
                [IO.File]::Move($source, $target)
            }
            $installed += $name
        }
        # Probe in the final directory so Windows uses the same DLL search order as an export.
        $version = Test-Executable (Join-Path $destination 'arc-exporter.exe') $scratch
        if ($version) { return $version }
    } finally {
        if (-not $version) {
            try {
                [array]::Reverse($installed)
                foreach ($name in $installed) {
                    $target = Join-Path $destination $name
                    if ($backups.ContainsKey($name)) {
                        [IO.File]::Copy($backups[$name], $target, $true)
                    } else {
                        Remove-InstallItem $target
                    }
                }
            } catch {
                [IO.File]::WriteAllText((Join-Path $scratch 'keep-backups'), '')
                throw "Could not restore the previous installation. Backups are in $scratch. $_"
            }
        }
    }
}

if ($env:OS -ne 'Windows_NT' -or -not [Environment]::Is64BitOperatingSystem) {
    throw 'The Windows x64 package requires 64-bit Windows.'
}
$release = Invoke-RestMethod -Uri 'https://api.github.com/repos/YinMo19/arc-exporter/releases/latest'
$destination = [IO.Directory]::CreateDirectory($ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($InstallDir)).FullName
$lockPath = Join-Path $destination '.arc-install.lock'
$lock = [IO.FileStream]::new($lockPath, 'OpenOrCreate', 'ReadWrite', 'None', 4096, 'DeleteOnClose')
$scratch = $null
try {
    $scratch = [IO.Directory]::CreateDirectory((Join-Path $destination ('.arc-install-' + [guid]::NewGuid()))).FullName
    $files = @('arc-exporter.exe')
    $version = $null
    if (Test-SharedRuntime $destination) {
        $stage = Get-Package 'arc-exporter-windows-x86_64-cli.zip' $scratch
        $version = Install-Package $files $stage $destination $scratch
        if (-not $version) { Write-Host 'Local FFmpeg DLLs could not load. Using the bundled runtime.' }
    }
    if (-not $version) {
        $stage = Get-Package 'arc-exporter-windows-x86_64.zip' $scratch
        $files = $runtime + @('license\FFmpeg.txt', 'arc-exporter.exe')
        $version = Install-Package $files $stage $destination $scratch
        if (-not $version) { throw 'The bundled Windows x64 executable could not start.' }
    }

    Write-Host "Installed $version in $destination"
} finally {
    try {
        if ($scratch -and -not [IO.File]::Exists((Join-Path $scratch 'keep-backups'))) {
            Remove-InstallItem $scratch
        }
    } finally {
        $lock.Dispose()
    }
}
