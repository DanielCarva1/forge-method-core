#requires -Version 7.0
[CmdletBinding()]
param(
    [ValidateSet('Independent', 'Layout', 'Conversation', 'Models', 'Activity', 'Connection', 'Providers', 'Preview', 'Journey', 'LiveJourney', 'Recovery', 'Performance', 'Streaming', 'LongSession', 'ReturnToApp', 'Startup', 'PreviewLatency')]
    [string[]]$Area = @('Independent', 'Layout', 'Conversation', 'Models', 'Activity', 'Connection', 'Providers', 'Preview', 'Journey', 'Recovery'),
    [ValidateRange(10, 600)][int]$TimeoutSeconds = 120,
    [switch]$Online
)

$ErrorActionPreference = 'Stop'
$repository = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$checks = [ordered]@{
    Independent = 'ui_tests::independent_panes_update_together_without_invalidating_siblings'
    Layout = 'ui_tests::floating_windows_move_resize_reset_and_preserve_drafts'
    Conversation = 'ui_tests::composer_keyboard_sends_once_and_respects_pending_interactions'
    Models = 'ui_tests::model_dropdown_selects_directly_without_sending_or_losing_drafts'
    Activity = 'ui_tests::activity_updates_preserve_preview_draft_and_handle_interruption'
    Connection = 'ui_tests::connection_notices_preserve_composer_and_distinguish_existing_sessions'
    Providers = 'provider_tests::acp_permissions_interruption_and_unknown_sends_preserve_work'
    Preview = 'ui_tests::native_preview_renders_assets_refreshes_and_hides'
    Journey = 'journey_tests::creation_revision_image_and_preview'
    LiveJourney = 'journey_tests::creation_revision_image_and_preview_live'
    Recovery = 'recovery_tests::connection_loss_and_interrupted_send_do_not_replay'
    Performance = 'ui_tests::native_history_and_import_keep_input_responsive'
    Streaming = 'ui_tests::native_streaming_reply_keeps_input_responsive'
    LongSession = 'ui_tests::native_long_session_keeps_memory_and_input_flat'
    ReturnToApp = 'ui_tests::native_return_to_app_shows_current_reply'
    Startup = 'ui_tests::native_large_profile_startup_is_fast'
    PreviewLatency = 'ui_tests::native_preview_latency_is_fast'
}
$selected = @($Area | Select-Object -Unique)
if (-not $IsWindows) { throw 'The desktop automation runner currently requires Windows.' }
if (-not $selected.Count) { throw 'Select at least one area.' }
$cargo = (Get-Command cargo -CommandType Application).Source
$cargoFlags = @('--locked')
if (-not $Online) { $cargoFlags += '--offline' }

function Invoke-CheckedProcess([string]$Executable, [string[]]$Arguments, [int]$Timeout) {
    $start = [Diagnostics.ProcessStartInfo]::new($Executable)
    $start.WorkingDirectory = $repository
    $start.UseShellExecute = $false
    $start.CreateNoWindow = $true
    $start.RedirectStandardOutput = $true
    $start.RedirectStandardError = $true
    foreach ($argument in $Arguments) { $start.ArgumentList.Add($argument) }
    $process = [Diagnostics.Process]::new()
    $process.StartInfo = $start
    $timer = [Diagnostics.Stopwatch]::StartNew()
    try {
        if (-not $process.Start()) { throw "Could not start $Executable" }
        $stdout = $process.StandardOutput.ReadToEndAsync()
        $stderr = $process.StandardError.ReadToEndAsync()
        $timedOut = -not $process.WaitForExit($Timeout * 1000)
        if ($timedOut) {
            $process.Kill($true)
            $process.WaitForExit()
        }
        [pscustomobject]@{
            exitCode = $process.ExitCode
            timedOut = $timedOut
            seconds = [Math]::Round($timer.Elapsed.TotalSeconds, 2)
            stdout = $stdout.GetAwaiter().GetResult()
            stderr = $stderr.GetAwaiter().GetResult()
        }
    } finally { $process.Dispose() }
}

$metadataRun = Invoke-CheckedProcess $cargo (@('metadata', '--no-deps', '--format-version', '1') + $cargoFlags) 60
if ($metadataRun.exitCode -ne 0 -or $metadataRun.timedOut) { throw "Cargo metadata failed: $($metadataRun.stderr)" }
$metadata = $metadataRun.stdout | ConvertFrom-Json
$target = [IO.Path]::GetFullPath($metadata.target_directory)
$output = Join-Path $target 'forge-ui-checks'
New-Item -ItemType Directory -Force -Path $output | Out-Null
# One current report; overlapping runs must not overwrite each other's evidence.
$lock = [IO.File]::Open((Join-Path $output 'run.lock'), 'OpenOrCreate', 'ReadWrite', 'None')
$scratch = Join-Path $output ('run-' + [guid]::NewGuid().ToString('N'))
$savedEnvironment = @{}
$report = [ordered]@{
    startedAt = [DateTimeOffset]::UtcNow.ToString('o')
    areas = $selected
    status = 'running'
    binary = $null
    sha256 = $null
    checks = @()
    cleanup = 'pending'
}
$failure = $null
try {
    New-Item -ItemType Directory -Path $scratch | Out-Null
    foreach ($name in @('TEMP', 'TMP', 'FORGE_DATA_DIR', 'WEBVIEW2_USER_DATA_FOLDER')) {
        $savedEnvironment[$name] = [Environment]::GetEnvironmentVariable($name, 'Process')
        [Environment]::SetEnvironmentVariable($name, (Join-Path $scratch $name), 'Process')
        New-Item -ItemType Directory -Path (Join-Path $scratch $name) | Out-Null
    }
    # Tests assert English copy; pin the interface language regardless of the OS language.
    $savedEnvironment['FORGE_LANG'] = [Environment]::GetEnvironmentVariable('FORGE_LANG', 'Process')
    $env:FORGE_LANG = 'en'
    $report | ConvertTo-Json -Depth 6 | Set-Content -LiteralPath (Join-Path $output 'latest.json') -Encoding utf8
    Write-Host 'Building the desktop test binary (existing Cargo cache)...'
    $build = Invoke-CheckedProcess $cargo (@('test', '-p', 'forge-desktop', '--bin', 'forge-desktop', '--no-run', '--message-format=json') + $cargoFlags) 1200
    ($build.stdout + $build.stderr) | Set-Content -LiteralPath (Join-Path $output 'build.log') -Encoding utf8
    if ($build.exitCode -ne 0 -or $build.timedOut) { throw "Test build failed. See $output/build.log" }
    $artifacts = @($build.stdout -split '\r?\n' | Where-Object { $_.StartsWith('{') } | ForEach-Object { $_ | ConvertFrom-Json } | Where-Object {
        $_.reason -eq 'compiler-artifact' -and $_.target.name -eq 'forge-desktop' -and $_.profile.test -and $_.executable
    })
    if ($artifacts.Count -ne 1) { throw 'Cargo did not return exactly one desktop test binary.' }
    $binary = $artifacts[0].executable
    $report.binary = $binary
    $report.sha256 = (Get-FileHash -LiteralPath $binary -Algorithm SHA256).Hash
    if ($selected -contains 'Recovery') {
        $fixtureBuild = Invoke-CheckedProcess $cargo (@('build', '-p', 'forge-desktop', '--example', 'recovery-host') + $cargoFlags) 1200
        if ($fixtureBuild.exitCode -ne 0 -or $fixtureBuild.timedOut) { throw "Recovery host build failed: $($fixtureBuild.stderr)" }
        $savedEnvironment['FORGE_RECOVERY_HOST'] = [Environment]::GetEnvironmentVariable('FORGE_RECOVERY_HOST', 'Process')
        $env:FORGE_RECOVERY_HOST = Join-Path $target 'debug/examples/recovery-host.exe'
        $report.recoveryHostSha256 = (Get-FileHash -LiteralPath $env:FORGE_RECOVERY_HOST -Algorithm SHA256).Hash
    }
    if ($selected -contains 'Providers') {
        $acpBuild = Invoke-CheckedProcess $cargo (@('build', '-p', 'forge-desktop', '--example', 'acp-host') + $cargoFlags) 1200
        if ($acpBuild.exitCode -ne 0 -or $acpBuild.timedOut) { throw "ACP host build failed: $($acpBuild.stderr)" }
        $savedEnvironment['FORGE_ACP_TEST_HOST'] = [Environment]::GetEnvironmentVariable('FORGE_ACP_TEST_HOST', 'Process')
        $env:FORGE_ACP_TEST_HOST = Join-Path $target 'debug/examples/acp-host.exe'
        $report.acpHostSha256 = (Get-FileHash -LiteralPath $env:FORGE_ACP_TEST_HOST -Algorithm SHA256).Hash
    }
    foreach ($name in $selected) {
        Write-Host "Testing $name..."
        $arguments = @($checks[$name], '--exact', '--nocapture', '--test-threads=1', '--color=never')
        if ($name -in @('Preview', 'Journey', 'LiveJourney', 'Recovery', 'Providers', 'Performance', 'Streaming', 'LongSession', 'ReturnToApp', 'Startup', 'PreviewLatency')) { $arguments += '--ignored' }
        $savedLive = [Environment]::GetEnvironmentVariable('FORGE_LIVE_JOURNEY', 'Process')
        $savedPerf = [Environment]::GetEnvironmentVariable('FORGE_PERF_DIR', 'Process')
        $measured = $name -in @('Performance', 'Streaming', 'LongSession', 'ReturnToApp', 'Startup', 'PreviewLatency')
        try {
            [Environment]::SetEnvironmentVariable('FORGE_LIVE_JOURNEY', $(if ($name -eq 'LiveJourney') { '1' } else { $null }), 'Process')
            [Environment]::SetEnvironmentVariable('FORGE_PERF_DIR', $(if ($measured) { Join-Path $scratch $name.ToLower() } else { $null }), 'Process')
            $limit = if ($PSBoundParameters.ContainsKey('TimeoutSeconds')) { $TimeoutSeconds } elseif ($name -eq 'LiveJourney') { 600 } elseif ($name -in @('ReturnToApp', 'Startup', 'PreviewLatency')) { 300 } else { $TimeoutSeconds }
            $run = Invoke-CheckedProcess $binary $arguments $limit
        } finally {
            [Environment]::SetEnvironmentVariable('FORGE_LIVE_JOURNEY', $savedLive, 'Process')
            [Environment]::SetEnvironmentVariable('FORGE_PERF_DIR', $savedPerf, 'Process')
        }
        $metricsFile = Join-Path $scratch "$($name.ToLower())/metrics.json"
        if ($measured -and (Test-Path -LiteralPath $metricsFile)) {
            $report[$name.ToLower()] = Get-Content -LiteralPath $metricsFile -Raw | ConvertFrom-Json
            # Kept apart from latest.json so the next run of another area does not erase the baseline.
            Copy-Item -LiteralPath $metricsFile -Destination (Join-Path $output "$($name.ToLower()).json") -Force
        }
        $passed = $run.exitCode -eq 0 -and -not $run.timedOut -and
            $run.stdout -match 'test result: ok\. 1 passed; 0 failed; 0 ignored;'
        $report.checks += [ordered]@{
            area = $name
            test = $checks[$name]
            passed = $passed
            seconds = $run.seconds
            exitCode = $run.exitCode
            timedOut = $run.timedOut
            stdout = $run.stdout
            stderr = $run.stderr
        }
        Write-Host "${name}: $(if ($passed) { 'PASS' } else { 'FAIL' }) ($($run.seconds)s)"
    }
    if (@($report.checks | Where-Object { -not $_.passed }).Count) {
        throw 'Desktop automation failed (a skipped or zero-test run also fails).'
    }
    $report.status = 'passed'
} catch {
    $failure = $_.Exception.Message
    $report.status = 'failed'
    $report.error = $failure
} finally {
    foreach ($name in $savedEnvironment.Keys) {
        [Environment]::SetEnvironmentVariable($name, $savedEnvironment[$name], 'Process')
    }
    try {
        # WebView2 can outlive the Rust test process briefly. Match only this run's
        # unique profile path; the installed app's browser must remain untouched.
        $deadline = [DateTime]::UtcNow.AddSeconds(10)
        do {
            $browsers = @(Get-CimInstance Win32_Process -Filter "Name = 'msedgewebview2.exe'" | Where-Object {
                $_.CommandLine -and $_.CommandLine.Contains($scratch, [StringComparison]::OrdinalIgnoreCase)
            })
            if (-not $browsers.Count) { break }
            if ([DateTime]::UtcNow -ge $deadline) {
                foreach ($browser in $browsers) {
                    $remaining = Get-CimInstance Win32_Process -Filter "ProcessId = $($browser.ProcessId)"
                    if ($remaining.CommandLine -and $remaining.CommandLine.Contains($scratch, [StringComparison]::OrdinalIgnoreCase)) {
                        Stop-Process -Id $remaining.ProcessId -Force -ErrorAction SilentlyContinue
                    }
                }
                Start-Sleep -Milliseconds 200
                break
            }
            Start-Sleep -Milliseconds 200
        } while ($true)
        if (Test-Path -LiteralPath $scratch) {
            $resolved = (Resolve-Path -LiteralPath $scratch).Path
            if ([IO.Path]::GetDirectoryName($resolved) -ne (Resolve-Path -LiteralPath $output).Path) {
                throw 'Refusing cleanup outside the runner output directory.'
            }
            try { Remove-Item -LiteralPath $resolved -Recurse -Force -ErrorAction Stop }
            catch {
                $discard = Join-Path $repository 'lixo/desktop-tests'
                New-Item -ItemType Directory -Force -Path $discard | Out-Null
                $destination = Join-Path $discard ([IO.Path]::GetFileName($resolved))
                Move-Item -LiteralPath $resolved -Destination $destination -ErrorAction Stop
                $report.cleanup = "Moved to $destination"
                throw "Test files could not be deleted; moved to $destination"
            }
        }
        $report.cleanup = 'removed'
    } catch {
        $failure = "$failure Cleanup: $($_.Exception.Message)".Trim()
        $report.status = 'failed'
        $report.error = $failure
    }
    $report.finishedAt = [DateTimeOffset]::UtcNow.ToString('o')
    $report | ConvertTo-Json -Depth 6 | Set-Content -LiteralPath (Join-Path $output 'latest.json') -Encoding utf8
    $lock.Dispose()
    Write-Host "Report: $output/latest.json"
}
if ($failure) { throw $failure }
