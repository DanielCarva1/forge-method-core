param([string]$Output = "$PSScriptRoot/../target/package", [switch]$Install, [switch]$SkipBuild, [string]$Nsis, [string]$InstallDirectory)
$ErrorActionPreference = 'Stop'
$repository = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
Push-Location $repository
try {
    if (-not $SkipBuild) {
        cargo build -p forge-desktop --bin forge-desktop --release --locked
        if ($LASTEXITCODE -ne 0) { throw 'Native build failed' }
    }
    $metadata = cargo metadata --no-deps --format-version 1 | ConvertFrom-Json
    if ($LASTEXITCODE -ne 0) { throw 'Cannot resolve build output' }
    $executable = Join-Path $metadata.target_directory 'release/forge-desktop.exe'
    $destination = [IO.Path]::GetFullPath($Output)
    New-Item -ItemType Directory -Force -Path $destination | Out-Null
    Copy-Item -LiteralPath $executable -Destination (Join-Path $destination 'forge-desktop.exe')
    Copy-Item -LiteralPath (Join-Path $repository 'LICENSE') -Destination $destination
    Copy-Item -LiteralPath (Join-Path $repository 'apps/desktop/README.html') -Destination $destination
    Copy-Item -LiteralPath (Join-Path $repository 'apps/desktop/LEIA-ME.html') -Destination $destination
    $graph = cargo metadata --locked --filter-platform x86_64-pc-windows-msvc --format-version 1 | ConvertFrom-Json
    if ($LASTEXITCODE -ne 0) { throw 'Cannot collect dependency notices' }
    $notices = Join-Path $destination 'licenses'
    New-Item -ItemType Directory -Force -Path $notices | Out-Null
    $graph.packages | Select-Object name,version,license,repository |
        ConvertTo-Json -Depth 3 | Set-Content -LiteralPath (Join-Path $notices 'dependencies.json') -Encoding utf8
    foreach ($package in $graph.packages | Where-Object { $_.source }) {
        $root = Split-Path $package.manifest_path
        $files = @(Get-ChildItem -LiteralPath $root -File | Where-Object { $_.Name -match '^(LICENSE|LICENCE|COPYING|NOTICE|UNLICENSE|OFL)' })
        if ($package.license_file) {
            $licensePath = if ([IO.Path]::IsPathRooted($package.license_file)) { $package.license_file } else { Join-Path $root $package.license_file }
            $files += Get-Item -LiteralPath $licensePath
        }
        if ($files.Count) {
            $target = Join-Path $notices "$($package.name)-$($package.version)"
            New-Item -ItemType Directory -Force -Path $target | Out-Null
            foreach ($file in $files) { Copy-Item -LiteralPath $file.FullName -Destination $target }
        }
    }
    # Delete only distributed notices on uninstall; preserve unrelated user files.
    $uninstallLines = [Collections.Generic.List[string]]::new()
    foreach ($file in Get-ChildItem -LiteralPath $notices -File -Recurse) {
        $relative = [IO.Path]::GetRelativePath($destination, $file.FullName).Replace('$', '$$')
        $uninstallLines.Add('Delete "$INSTDIR\' + $relative + '"')
    }
    foreach ($directory in Get-ChildItem -LiteralPath $notices -Directory -Recurse | Sort-Object { $_.FullName.Length } -Descending) {
        $relative = [IO.Path]::GetRelativePath($destination, $directory.FullName).Replace('$', '$$')
        $uninstallLines.Add('RMDir "$INSTDIR\' + $relative + '"')
    }
    $uninstallLines.Add('RMDir "$INSTDIR\licenses"')
    $uninstallLines | Set-Content -LiteralPath (Join-Path $destination 'uninstall-licenses.nsh') -Encoding utf8
    $hash = (Get-FileHash -LiteralPath $executable -Algorithm SHA256).Hash
    [pscustomobject]@{ version = $metadata.packages[0].version; sha256 = $hash; artifact = 'forge-desktop.exe' } |
        ConvertTo-Json | Set-Content -LiteralPath (Join-Path $destination 'manifest.json') -Encoding utf8
    if ($Nsis) {
        $compiler = (Resolve-Path -LiteralPath $Nsis).Path
        & $compiler /V2 /WX "/DPACKAGE=$destination" "/DVERSION=$($metadata.packages[0].version)" "$PSScriptRoot/forge-windows.nsi"
        if ($LASTEXITCODE -ne 0) { throw 'Windows installer compilation failed' }
    }
    if ($Install) {
        if (-not $InstallDirectory) {
            $InstallDirectory = Get-ItemPropertyValue -LiteralPath 'HKCU:\Software\ForgeNative' -Name InstallDir -ErrorAction SilentlyContinue
            if (-not $InstallDirectory) { $InstallDirectory = Join-Path $env:LOCALAPPDATA 'ForgeNative/bin' }
        }
        $installDirectory = [IO.Path]::GetFullPath($InstallDirectory)
        New-Item -ItemType Directory -Force -Path $installDirectory | Out-Null
        $installed = Join-Path $installDirectory 'forge-desktop.exe'
        $running = Get-Process -Name forge-desktop -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $installed }
        if ($running) { throw 'Close the native Forge window before replacing its executable' }
        Copy-Item -LiteralPath $executable -Destination $installed
        Copy-Item -LiteralPath (Join-Path $destination 'LICENSE') -Destination $installDirectory
        Copy-Item -LiteralPath $notices -Destination $installDirectory -Recurse -Force
        Copy-Item -LiteralPath (Join-Path $destination 'manifest.json') -Destination $installDirectory
        Copy-Item -LiteralPath (Join-Path $destination 'README.html') -Destination $installDirectory
        Copy-Item -LiteralPath (Join-Path $destination 'LEIA-ME.html') -Destination $installDirectory
        if ((Get-FileHash -LiteralPath $installed).Hash -ne $hash) { throw 'Installed bytes do not match build' }
        $shortcut = (New-Object -ComObject WScript.Shell).CreateShortcut((Join-Path ([Environment]::GetFolderPath('Programs')) 'Forge Native.lnk'))
        $shortcut.TargetPath = $installed
        $shortcut.WorkingDirectory = $installDirectory
        $shortcut.Save()
        Write-Output "Installed native Forge: $installed"
    }
    Write-Output "Package: $destination; SHA256: $hash"
} finally { Pop-Location }
