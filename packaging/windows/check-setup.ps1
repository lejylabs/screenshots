# Installs the setup twice into a new temporary folder, checks what Windows lists, and uninstalls it.
# Refuses to run where Screenshots is already installed.
param([Parameter(Mandatory)][string]$Setup)
$ErrorActionPreference = 'Stop'
$key = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\lejylabs.screenshots_is1'
$link = Join-Path ([Environment]::GetFolderPath('Programs')) 'Screenshots.lnk'
if ((Test-Path $key) -or (Test-Path $link)) { throw 'Screenshots is already installed here' }
$folder = Join-Path ([IO.Path]::GetTempPath()) "screenshots setup $([guid]::NewGuid())"
$program = Join-Path $folder 'screenshots.exe'
function Invoke-Checked([string]$File, [string[]]$Arguments) {
    $process = Start-Process $File $Arguments -PassThru
    if (-not $process.WaitForExit(120000)) { $process.Kill(); throw "$File did not finish" }
    if ($process.ExitCode -ne 0) { throw "$File failed with $($process.ExitCode)" }
}
foreach ($round in 1, 2) {
    Invoke-Checked (Resolve-Path $Setup).Path '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', "/DIR=`"$folder`""
}
$reported = (& $program --version | Out-String).Trim()
$listed = Get-ItemProperty $key
if ($reported -ne "screenshots $($listed.DisplayVersion)") { throw "Installed '$reported', listed '$($listed.DisplayVersion)'" }
if (-not (Test-Path $link)) { throw 'No Start menu entry' }
# What an update leaves behind must not survive the uninstall.
Copy-Item $program (Join-Path $folder 'screenshots.previous.exe')
Invoke-Checked (Join-Path $folder 'unins000.exe') '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART'
# The uninstaller removes itself a moment after it has ended.
for ($i = 0; $i -lt 50 -and (Test-Path $folder); $i++) { Start-Sleep -Milliseconds 200 }
foreach ($left in $folder, $key, $link) { if (Test-Path $left) { throw "Left behind: $left" } }
"Setup installs, reinstalls and uninstalls $reported"
