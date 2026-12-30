# Registers the package for the Microsoft Store without a signature, tries it and removes it again.
# Switches on the developer mode of Windows, so it runs on GitHub only.
param([Parameter(Mandatory)][string]$Package)
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true') { throw 'This changes a system setting and runs on GitHub only' }
$mode = 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\AppModelUnlock'
if (-not (Test-Path $mode)) { New-Item $mode | Out-Null }
Set-ItemProperty $mode AllowDevelopmentWithoutDevLicense 1 -Type DWord
$makeappx = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\*\x64\makeappx.exe" | Sort-Object FullName | Select-Object -Last 1
$folder = Join-Path $env:RUNNER_TEMP 'shotlet-store'
& $makeappx.FullName unpack /p (Resolve-Path $Package).Path /d $folder /o | Out-Null
if ($LASTEXITCODE -ne 0) { throw 'The package cannot be unpacked' }
# Windows writes these for finished packages and refuses to register a folder that contains them.
Remove-Item (Join-Path $folder 'AppxBlockMap.xml'), (Join-Path $folder '[Content_Types].xml') -ErrorAction SilentlyContinue
[xml]$manifest = Get-Content (Join-Path $folder 'AppxManifest.xml') -Encoding utf8
$name = $manifest.Package.Identity.Name
Add-AppxPackage -Register (Join-Path $folder 'AppxManifest.xml')
try {
    $installed = Get-AppxPackage $name
    $program = Join-Path $env:LOCALAPPDATA 'Microsoft\WindowsApps\shotlet.exe'
    function Invoke-Shotlet {
        $output = & $program @args | Out-String
        if ($LASTEXITCODE -ne 0) { throw "shotlet $args failed with $LASTEXITCODE" }
        $output.Trim()
    }
    $reported = Invoke-Shotlet --version
    foreach ($step in @('status', 'disabled'), @('enable', 'enabled'), @('status', 'enabled'), @('disable', 'disabled')) {
        $answer = Invoke-Shotlet autostart $step[0] | ConvertFrom-Json
        if ($answer.scope -ne 'store_startup_task' -or $answer.status -ne $step[1]) { throw "autostart $($step[0]): $answer" }
    }
    # Saves settings, which must land in the folder of the package.
    $formats = Join-Path $env:RUNNER_TEMP 'shotlet-formats.json'
    Invoke-Shotlet formats export $formats | Out-Null
    Invoke-Shotlet formats import $formats | Out-Null
    $saved = Join-Path $env:LOCALAPPDATA "Packages\$($installed.PackageFamilyName)\LocalState\config\capture-format.json"
    if (-not (Test-Path $saved)) { throw "No settings at $saved" }
} finally {
    Get-AppxPackage $name | Remove-AppxPackage
}
"Store package $($installed.Version) runs $reported"
