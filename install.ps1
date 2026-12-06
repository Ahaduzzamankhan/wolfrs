<#
.SYNOPSIS
  Downloads the latest CI build artifact for wolfrs and installs it into its own folder,
  then adds that folder to the user PATH.

.DESCRIPTION
  Requires the GitHub CLI (gh) to be installed and authenticated.
  Works on Windows, macOS, and Linux under PowerShell (pwsh).

  Run:
    pwsh -File ./install.ps1
#>

[CmdletBinding()]
param([switch]$Force)

$ErrorActionPreference = 'Stop'

function Get-PlatformTarget {
    if ($IsWindows) {
        $os = 'windows'
    } elseif ($IsMacOS) {
        $os = 'macos'
    } elseif ($IsLinux) {
        $os = 'linux'
    } else {
        throw "Unsupported operating system."
    }

    $arch = [System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture.ToString().ToLower()
    $archToken = switch ($arch) {
        'x64'   { 'x86_64' }
        'arm64' { 'aarch64' }
        default { throw "Unsupported architecture: $arch" }
    }

    $triple = switch ("$os-$archToken") {
        'windows-x86_64' { 'x86_64-pc-windows-msvc' }
        'macos-x86_64'   { 'x86_64-apple-darwin' }
        'macos-aarch64'  { 'aarch64-apple-darwin' }
        'linux-x86_64'   { 'x86_64-unknown-linux-gnu' }
        'linux-aarch64'  { 'aarch64-unknown-linux-gnu' }
        default { throw "Unsupported platform: $os/$arch" }
    }

    return $triple
}

# --- Prerequisites -----------------------------------------------------------
if (-not (Get-Command gh -ErrorAction SilentlyContinue)) {
    throw "GitHub CLI (gh) is required. Install it from https://cli.github.com/ and run 'gh auth login'."
}

$target = Get-PlatformTarget
$artifactName = "wolfrs-$target"
$binaryName = if ($IsWindows) { 'wolfrs.exe' } else { 'wolfrs' }

# --- Install directory -------------------------------------------------------
if ($IsWindows) {
    $installDir = Join-Path $env:LOCALAPPDATA 'wolfrs\bin'
} else {
    $installDir = Join-Path $HOME '.wolfrs/bin'
}
New-Item -ItemType Directory -Force -Path $installDir | Out-Null

# --- Latest successful CI run -----------------------------------------------
$runJson = gh run list --workflow ci.yml --status success --limit 1 --json databaseId 2>&1
if ($LASTEXITCODE -ne 0) { throw "Failed to query CI runs: $runJson" }
$runs = $runJson | ConvertFrom-Json
if (-not $runs -or $runs.Count -eq 0) { throw "No successful CI run found." }
$runId = $runs[0].databaseId
Write-Host "Latest successful CI run: $runId"

# --- Download artifact -------------------------------------------------------
$tmp = Join-Path ([System.IO.Path]::GetTempPath()) ("wolfrs-install-" + [Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Force -Path $tmp | Out-Null
try {
    gh run download $runId -n $artifactName -D $tmp 2>&1 | Out-Host
    if ($LASTEXITCODE -ne 0) { throw "Failed to download artifact '$artifactName'." }

    $src = Join-Path $tmp $binaryName
    if (-not (Test-Path $src)) {
        $found = Get-ChildItem -Path $tmp -Recurse -Filter $binaryName | Select-Object -First 1
        if (-not $found) { throw "Binary '$binaryName' not found in artifact." }
        $src = $found.FullName
    }

    $dest = Join-Path $installDir $binaryName
    Copy-Item -Force $src $dest
    if (-not $IsWindows) {
        & chmod +x $dest
    }
    Write-Host "Installed wolfrs to $dest"
} finally {
    Remove-Item -Recurse -Force $tmp -ErrorAction SilentlyContinue
}

# --- Add to PATH (current session) -----------------------------------------
$sep = [IO.Path]::PathSeparator
if (-not ($env:PATH -split [regex]::Escape($sep) | Where-Object { $_ -eq $installDir })) {
    $env:PATH = "$installDir$sep$env:PATH"
}

# --- Persist to PATH --------------------------------------------------------
if ($IsWindows) {
    $userPath = [Environment]::GetEnvironmentVariable('Path', 'User')
    $parts = $userPath -split [regex]::Escape($sep)
    if ($parts -notcontains $installDir) {
        $newPath = if ([string]::IsNullOrWhiteSpace($userPath)) { $installDir } else { "$userPath$sep$installDir" }
        [Environment]::SetEnvironmentVariable('Path', $newPath, 'User')
        Write-Host "Added $installDir to user PATH."
    }
} else {
    $line = "export PATH=`"$installDir`:`$PATH`""
    foreach ($rc in @((Join-Path $HOME '.bashrc'), (Join-Path $HOME '.zshrc'))) {
        if (Test-Path $rc) {
            $content = Get-Content $rc -Raw
            if ($content -notmatch [regex]::Escape($installDir)) {
                Add-Content -Path $rc -Value "`n$line"
                Write-Host "Added $installDir to $rc"
            }
        }
    }
    # PowerShell profile
    if (Test-Path $PROFILE) {
        $content = Get-Content $PROFILE -Raw -ErrorAction SilentlyContinue
        if ($content -notmatch [regex]::Escape($installDir)) {
            Add-Content -Path $PROFILE -Value "`n$line" -ErrorAction SilentlyContinue
        }
    }
}

Write-Host "Done. Restart your shell (or open a new terminal) to use 'wolfrs'."
& (Join-Path $installDir $binaryName) --version
