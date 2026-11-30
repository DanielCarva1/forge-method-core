#requires -Version 7.0
# Product baseline: code/dependency health and release-app startup and memory.
# Each run uses a throwaway profile; the installed app and user data stay untouched.
[CmdletBinding()]
param(
    [ValidateRange(1, 20)][int]$Runs = 5,
    [ValidateRange(1, 60)][int]$SettleSeconds = 5,
    [switch]$Build
)

$ErrorActionPreference = 'Stop'
if (-not $IsWindows) { throw 'The desktop measurement currently requires Windows.' }
$repository = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$target = [IO.Path]::GetFullPath((cargo metadata --no-deps --format-version 1 --offline --locked --manifest-path (Join-Path $repository 'Cargo.toml') | ConvertFrom-Json).target_directory)
$exe = Join-Path $target 'release/forge-desktop.exe'
if ($Build) {
    cargo build --release --locked --offline -p forge-desktop --manifest-path (Join-Path $repository 'Cargo.toml')
    if ($LASTEXITCODE) { throw 'Release build failed.' }
}
if (-not (Test-Path -LiteralPath $exe)) { throw "No release binary at $exe; rerun with -Build." }
$output = Join-Path $target 'forge-measure'
New-Item -ItemType Directory -Force -Path $output | Out-Null

# Code health. Test code is *_tests.rs, tests/ and inline `#[cfg(test)] mod x { ... }` blocks
# (found by brace depth, an approximation; `#[cfg(test)] mod x;` declarations stay product).
$files = @(git -C $repository ls-files '*.rs')
$lines = @{ product = 0; test = 0 }
$unsafe = @(); $unwraps = 0; $expects = 0
foreach ($file in $files) {
    $text = @(Get-Content -LiteralPath (Join-Path $repository $file))
    $testFile = $file -match '(_tests\.rs$|/tests/)'
    $pending = $false; $depth = 0
    for ($i = 0; $i -lt $text.Count; $i++) {
        $line = $text[$i]
        if ($line.Trim() -eq '#[cfg(test)]') { $pending = $true }
        elseif ($pending -and $line -match '^\s*mod \w+\s*\{') { $depth = ($line -split '\{').Count - ($line -split '\}').Count; $pending = $false; $lines.test++; continue }
        elseif ($pending -and $line -notmatch '^\s*#\[') { $pending = $false }
        $inTest = $depth -gt 0
        if ($inTest) { $depth += ($line -split '\{').Count - ($line -split '\}').Count }
        if ($testFile -or $inTest) { $lines.test++; continue }
        $lines.product++
        if ($line -match '\bunsafe\b') { $unsafe += "${file}:$($i + 1)" }
        $unwraps += ([regex]::Matches($line, '\.unwrap\(\)')).Count
        $expects += ([regex]::Matches($line, '\.expect\(')).Count
    }
}
# Cargo.lock also lists macOS/Linux crates; count only what Windows actually compiles.
$locked = @(Select-String -LiteralPath (Join-Path $repository 'Cargo.lock') -Pattern '^name = ').Count
$packages = @(cargo tree -p forge-desktop -e normal,build --target x86_64-pc-windows-msvc --prefix none --offline --locked --manifest-path (Join-Path $repository 'Cargo.toml') |
    ForEach-Object { ($_ -split ' ')[0..1] -join ' ' } | Sort-Object -Unique)
if ($LASTEXITCODE) { throw 'cargo tree failed.' }
$duplicates = @($packages | ForEach-Object { ($_ -split ' ')[0] } | Group-Object | Where-Object Count -gt 1 | ForEach-Object Name)

function Get-ProfileBrowsers([string]$Profile) {
    @(Get-CimInstance Win32_Process -Filter "Name = 'msedgewebview2.exe'" | Where-Object {
        $_.CommandLine -and $_.CommandLine.Contains($Profile, [StringComparison]::OrdinalIgnoreCase)
    })
}

$runsData = @()
for ($run = 1; $run -le $Runs; $run++) {
    $scratch = Join-Path $output ('run-' + [guid]::NewGuid().ToString('N'))
    $start = [Diagnostics.ProcessStartInfo]::new($exe)
    $start.UseShellExecute = $false
    foreach ($name in 'FORGE_DATA_DIR', 'WEBVIEW2_USER_DATA_FOLDER', 'TEMP', 'TMP') {
        $dir = Join-Path $scratch $name
        New-Item -ItemType Directory -Force -Path $dir | Out-Null
        $start.Environment[$name] = $dir
    }
    $start.Environment['FORGE_LANG'] = 'en'
    $process = $null
    try {
        $clock = [Diagnostics.Stopwatch]::StartNew()
        $process = [Diagnostics.Process]::Start($start)
        while ($process.MainWindowHandle -eq 0) {
            if ($process.HasExited) { throw "Forge exited during startup (code $($process.ExitCode))." }
            if ($clock.Elapsed.TotalSeconds -gt 30) { throw 'No window within 30 seconds.' }
            Start-Sleep -Milliseconds 5
            $process.Refresh()
        }
        $windowMs = $clock.Elapsed.TotalMilliseconds
        Start-Sleep -Seconds $SettleSeconds
        $process.Refresh()
        $browsers = Get-ProfileBrowsers $scratch
        $browserBytes = ($browsers | ForEach-Object { (Get-Process -Id $_.ProcessId -ErrorAction SilentlyContinue).WorkingSet64 } | Measure-Object -Sum).Sum
        $runsData += [ordered]@{
            windowMs = [Math]::Round($windowMs, 1)
            appWorkingSetMiB = [Math]::Round($process.WorkingSet64 / 1MB, 1)
            appPrivateMiB = [Math]::Round($process.PrivateMemorySize64 / 1MB, 1)
            appThreads = $process.Threads.Count
            webviewProcesses = $browsers.Count
            webviewWorkingSetMiB = [Math]::Round([double]$browserBytes / 1MB, 1)
        }
    } finally {
        if ($process -and -not $process.HasExited) {
            [void]$process.CloseMainWindow()
            if (-not $process.WaitForExit(5000)) { $process.Kill($true); $process.WaitForExit() }
        }
        foreach ($browser in Get-ProfileBrowsers $scratch) { Stop-Process -Id $browser.ProcessId -Force -ErrorAction SilentlyContinue }
        Start-Sleep -Milliseconds 300
        try { Remove-Item -LiteralPath $scratch -Recurse -Force -ErrorAction Stop }
        catch {
            $discard = Join-Path $repository 'lixo/desktop-measure'
            New-Item -ItemType Directory -Force -Path $discard | Out-Null
            Move-Item -LiteralPath $scratch -Destination $discard
            Write-Warning "Profile could not be deleted; moved to $discard"
        }
    }
}

function Get-Median([double[]]$Values) {
    $sorted = @($Values | Sort-Object)
    $middle = [int][Math]::Floor($sorted.Count / 2)
    if ($sorted.Count % 2) { $sorted[$middle] } else { ($sorted[$middle - 1] + $sorted[$middle]) / 2 }
}
$report = [ordered]@{
    measuredAt = [DateTimeOffset]::UtcNow.ToString('o')
    commit = (git -C $repository rev-parse --short HEAD)
    binary = [ordered]@{
        path = $exe
        builtAt = (Get-Item -LiteralPath $exe).LastWriteTimeUtc.ToString('o')
        sizeMiB = [Math]::Round((Get-Item -LiteralPath $exe).Length / 1MB, 1)
    }
    scope = 'Release binary, empty throwaway profile, no agent connection. windowMs is process start to a native window handle (not first paint); memory is read after the settle delay.'
    code = [ordered]@{
        productLines = $lines.product
        testLines = $lines.test
        productUnsafe = $unsafe
        productUnwrap = $unwraps
        productExpect = $expects
        lockPackages = $locked
        windowsPackages = $packages.Count
        windowsDuplicateNames = $duplicates
    }
    startup = [ordered]@{
        medianWindowMs = Get-Median ($runsData | ForEach-Object windowMs)
        medianAppPrivateMiB = Get-Median ($runsData | ForEach-Object appPrivateMiB)
        medianAppWorkingSetMiB = Get-Median ($runsData | ForEach-Object appWorkingSetMiB)
        runs = $runsData
    }
}
$report | ConvertTo-Json -Depth 6 | Set-Content -LiteralPath (Join-Path $output 'latest.json') -Encoding utf8
Write-Host ("Code: {0} product lines, {1} test lines, {2} unsafe, {3} unwrap, {7} expect; {4} Windows packages ({5} with two versions), {6} in Cargo.lock" -f
    $lines.product, $lines.test, $unsafe.Count, $unwraps, $packages.Count, $duplicates.Count, $locked, $expects)
Write-Host ("Release app ({0} MiB): window {1} ms, private {2} MiB, working set {3} MiB (median of {4})" -f
    $report.binary.sizeMiB, $report.startup.medianWindowMs, $report.startup.medianAppPrivateMiB, $report.startup.medianAppWorkingSetMiB, $Runs)
Write-Host "Report: $output/latest.json"
