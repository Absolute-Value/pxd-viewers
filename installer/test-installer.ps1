# Installs the setup silently, checks files / PATH / file associations, starts each viewer,
# then uninstalls and checks that everything was removed. Used by GitHub Actions.
#   pwsh installer/test-installer.ps1 -Setup out\PXDViewers-Setup-x.exe -Mode CurrentUser|AllUsers
param(
    [Parameter(Mandatory)] [string] $Setup,
    [ValidateSet('CurrentUser', 'AllUsers')] [string] $Mode = 'CurrentUser',
    [string] $SampleDir = "$PSScriptRoot\..\samples"
)
$ErrorActionPreference = 'Stop'
$failures = @()
function Check($ok, $msg) {
    if ($ok) { Write-Host "  OK   $msg" } else { Write-Host "  FAIL $msg"; $script:failures += $msg }
}

if ($Mode -eq 'AllUsers') {
    $dir = Join-Path $env:ProgramFiles 'PXDViewers'
    $hive = 'HKLM:'; $envScope = 'Machine'; $modeArg = '/ALLUSERS'
} else {
    $dir = Join-Path $env:LOCALAPPDATA 'Programs\PXDViewers'
    $hive = 'HKCU:'; $envScope = 'User'; $modeArg = '/CURRENTUSER'
}
$classes = "$hive\Software\Classes"
function DefaultOf($key) {
    if (Test-Path -LiteralPath $key) { (Get-Item -LiteralPath $key).GetValue('') } else { $null }
}
function PathHasDir {
    $p = [Environment]::GetEnvironmentVariable('Path', $envScope)
    if (-not $p) { return $false }
    return @($p -split ';' | Where-Object { $_.TrimEnd('\') -ieq $dir }).Count -gt 0
}

Write-Host "== Install ($Mode) -> $dir"
$log = Join-Path $env:RUNNER_TEMP "install-$Mode.log"
# /RELAUNCH and /OPEN are what a viewer passes when it starts an update
$relaunchFile = (Resolve-Path (Join-Path $SampleDir 'sample.pptx')).Path
# Wait for the setup process only: Start-Process -Wait would also wait for the viewer it reopens.
$p = Start-Process -FilePath $Setup -PassThru -ArgumentList @(
    '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', $modeArg, '/TASKS=assoc,addtopath,autoupdate', "/LOG=`"$log`"",
    '/RELAUNCH=pptview.exe', "`"/OPEN=$relaunchFile`"")
if (-not $p.WaitForExit(300000)) { throw "setup did not finish within 5 minutes" }
Check ($p.ExitCode -eq 0) "setup exit code 0 (got $($p.ExitCode))"

foreach ($exe in 'pptview.exe', 'xlsx-viewer.exe', 'docx-viewer.exe', 'LICENSE.txt', 'THIRD_PARTY_LICENSES.txt', 'icons\app.ico') {
    Check (Test-Path (Join-Path $dir $exe)) "installed $exe"
}
Check (PathHasDir) "install folder is in the $envScope PATH"
$assoc = @{
    '.pptx' = 'PXDViewers.Presentation'; '.pptm' = 'PXDViewers.Presentation'; '.ppsx' = 'PXDViewers.Presentation'
    '.xlsx' = 'PXDViewers.Workbook'; '.xlsm' = 'PXDViewers.Workbook'
    '.docx' = 'PXDViewers.Document'; '.docm' = 'PXDViewers.Document'
}
foreach ($ext in $assoc.Keys) {
    Check ((DefaultOf "$classes\$ext") -eq $assoc[$ext]) "$ext -> $($assoc[$ext])"
}
# .csv / .tsv: offered under "Open with", never made the default
foreach ($ext in '.csv', '.tsv') {
    $owp = Get-Item -LiteralPath "$classes\$ext\OpenWithProgids" -ErrorAction SilentlyContinue
    Check ($owp -and ($owp.GetValueNames() -contains 'PXDViewers.Csv')) "$ext offered under Open with"
    Check ((DefaultOf "$classes\$ext") -ne 'PXDViewers.Csv') "$ext default handler left alone"
}
$upd = (Get-ItemProperty -LiteralPath "$hive\Software\PXDViewers" -ErrorAction SilentlyContinue).CheckUpdates
Check ($upd -eq 1) "update check turned on (CheckUpdates = $upd)"
Start-Sleep -Seconds 3
$relaunched = Get-CimInstance Win32_Process -Filter "Name = 'pptview.exe'" | Where-Object { $_.CommandLine -like "*sample.pptx*" }
Check ($null -ne $relaunched) "viewer reopened after the update (/RELAUNCH, /OPEN)"
$relaunched | ForEach-Object { Stop-Process -Id $_.ProcessId -Force }
$cmd = DefaultOf "$classes\PXDViewers.Presentation\shell\open\command"
Check ($cmd -eq "`"$dir\pptview.exe`" `"%1`"") "open command: $cmd"

# Start each viewer with a sample file; it should still be running after a few seconds.
# (All three draw without a GPU, so they also run on CI machines.)
$samples = @{
    'pptview.exe' = Join-Path $SampleDir 'sample.pptx'
    'xlsx-viewer.exe' = Join-Path $SampleDir 'sample.xlsx'
    'docx-viewer.exe' = Join-Path $SampleDir 'sample.docx'
}
foreach ($exe in $samples.Keys) {
    $file = (Resolve-Path $samples[$exe]).Path
    $proc = Start-Process -FilePath (Join-Path $dir $exe) -ArgumentList "`"$file`"" -PassThru
    Start-Sleep -Seconds 8
    if ($proc.HasExited) {
        Check $false "$exe is running (exited with code $($proc.ExitCode))"
    } else {
        $proc.Refresh()
        Check $true "$exe is running (working set $([int]($proc.WorkingSet64 / 1MB)) MB)"
        Stop-Process -Id $proc.Id -Force
    }
}
$wv = Join-Path $env:LOCALAPPDATA 'docx-viewer\WebView2'
if (Test-Path $wv) { Write-Host "  OK   WebView2 profile at $wv" } else { Write-Host "  WARN no WebView2 profile at $wv" }
Start-Sleep -Seconds 2

Write-Host "== Uninstall ($Mode)"
$unins = Join-Path $dir 'unins000.exe'
Start-Process -FilePath $unins -Wait -ArgumentList '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART'
# The uninstaller re-launches itself from a temp folder; wait until it has finished.
for ($i = 0; $i -lt 60 -and (Test-Path $unins); $i++) { Start-Sleep -Seconds 1 }

Check (-not (Test-Path (Join-Path $dir 'pptview.exe'))) "files removed"
Check (-not (PathHasDir)) "install folder removed from PATH"
foreach ($ext in $assoc.Keys) {
    Check ((DefaultOf "$classes\$ext") -ne $assoc[$ext]) "$ext default handler removed"
}
Check (-not (Test-Path "$classes\PXDViewers.Presentation")) "ProgID removed"
Check (-not (Test-Path "$classes\PXDViewers.Csv")) "CSV ProgID removed"

if ($failures.Count) {
    Write-Host "`n$($failures.Count) check(s) failed:"; $failures | ForEach-Object { Write-Host " - $_" }
    if (Test-Path $log) { Get-Content $log | Select-Object -Last 60 }
    exit 1
}
Write-Host "`nAll checks passed ($Mode)."
