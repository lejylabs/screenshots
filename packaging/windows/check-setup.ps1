# Installs the setup twice into a new temporary folder, checks what Windows lists, and uninstalls it.
# Refuses to run where Shotlet is already installed.
param([Parameter(Mandatory)][string]$Setup)
$ErrorActionPreference = 'Stop'
$key = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\lejylabs.screenshots_is1'
$link = Join-Path ([Environment]::GetFolderPath('Programs')) 'Shotlet.lnk'
if ((Test-Path $key) -or (Test-Path $link)) { throw 'Shotlet is already installed here' }
$folder = Join-Path ([IO.Path]::GetTempPath()) "shotlet setup $([guid]::NewGuid())"
$program = Join-Path $folder 'shotlet.exe'
function Get-UserPath { [string](Get-Item 'HKCU:\Environment').GetValue('Path', '', 'DoNotExpandEnvironmentNames') }
$pathBefore = Get-UserPath
function Invoke-Checked([string]$File, [string[]]$Arguments) {
    $process = Start-Process $File $Arguments -PassThru
    if (-not $process.WaitForExit(120000)) { $process.Kill(); throw "$File did not finish" }
    if ($process.ExitCode -ne 0) { throw "$File failed with $($process.ExitCode)" }
}
$old = Join-Path $folder 'screenshots.exe'
foreach ($round in 1, 2) {
    Invoke-Checked (Resolve-Path $Setup).Path '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', "/DIR=`"$folder`""
    if ($round -eq 1) {
        # The second round finds a copy from before the app was called Shotlet, which starts at login.
        Move-Item $program $old
        Invoke-Checked $old 'autostart', 'enable'
    }
}
if (Test-Path $old) { throw 'The program of the former name is still there' }
if ((& $program autostart status | ConvertFrom-Json).status -ne 'enabled') { throw 'The login entry was lost' }
$reported = (& $program --version | Out-String).Trim()
$listed = Get-ItemProperty $key
if ($reported -ne "shotlet $($listed.DisplayVersion)") { throw "Installed '$reported', listed '$($listed.DisplayVersion)'" }
if (-not (Test-Path $link)) { throw 'No Start menu entry' }
if (@((Get-UserPath) -split ';' | Where-Object { $_ -eq $folder }).Count -ne 1) { throw 'Not exactly once in PATH' }
# What an update leaves behind must not survive the uninstall.
Copy-Item $program (Join-Path $folder 'shotlet.previous.exe')
Invoke-Checked (Join-Path $folder 'unins000.exe') '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART'
# The uninstaller removes itself a moment after it has ended.
for ($i = 0; $i -lt 50 -and (Test-Path $folder); $i++) { Start-Sleep -Milliseconds 200 }
foreach ($left in $folder, $key, $link) { if (Test-Path $left) { throw "Left behind: $left" } }
if ((Get-UserPath).TrimEnd(';') -ne $pathBefore.TrimEnd(';')) { throw 'PATH differs after the uninstall' }
"Setup installs, reinstalls and uninstalls $reported"
