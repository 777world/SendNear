param(
    [string]$Candidate=(Join-Path $PSScriptRoot '..\dist\SendNear-requirements-win-x64')
)
$ErrorActionPreference='Stop'
$root=(Resolve-Path (Join-Path $PSScriptRoot '..')).Path
# Intentionally keep this exact already-authorized executable path for every test.
$stable=Join-Path $root 'dist\SendNear-requirements-final-win-x64'
$source=(Resolve-Path $Candidate).Path
$exe=Join-Path $stable 'SendNear.exe'
if($source -eq $stable -or !(Test-Path (Join-Path $source 'SendNear.exe'))){throw 'Candidate must be a separate built directory.'}
if(!(Test-Path $exe)){throw 'Stable test executable missing.'}
$rules=Get-NetFirewallRule -Enabled True -Direction Inbound -Action Allow -ErrorAction Stop | Where-Object {
    ($_.DisplayName -like '*SendNear*') -and (($_|Get-NetFirewallApplicationFilter).Program -eq $exe)
}
if(!$rules){throw 'Existing SendNear firewall authorization not found. No policy changes made.'}
Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes
$p=Get-Process SendNear -ErrorAction SilentlyContinue | Where-Object {$_.Path -eq $exe}|Select-Object -First 1
if($p){
    if($p.MainWindowHandle -eq 0){throw 'Restore existing test window before replacing binaries.'}
    $el=[System.Windows.Automation.AutomationElement]::FromHandle($p.MainWindowHandle)
    $nodes=$el.FindAll([System.Windows.Automation.TreeScope]::Descendants,[System.Windows.Automation.Condition]::TrueCondition)
    if($nodes|Where-Object{$_.Current.Name -match 'Cancel transfer|Waiting for acceptance|Operation in progress|Receive from.*\?' -and !$_.Current.IsOffscreen}){throw 'Active transfer or approval; deployment refused.'}
    $setting=$nodes|Where-Object{$_.Current.Name -eq 'Settings' -and $_.Current.ControlType -eq [System.Windows.Automation.ControlType]::Button}|Select-Object -First 1
    $setting.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
    Start-Sleep -Milliseconds 450
    # New Settings navigation; older builds retain a single settings page.
    $desktop=$el.FindAll([System.Windows.Automation.TreeScope]::Descendants,[System.Windows.Automation.Condition]::TrueCondition)|Where-Object{$_.Current.Name -eq 'Desktop integration' -and $_.Current.ControlType -eq [System.Windows.Automation.ControlType]::Button}|Select-Object -First 1
    if($desktop){$desktop.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke();Start-Sleep -Milliseconds 450}
    $tray=$el.FindAll([System.Windows.Automation.TreeScope]::Descendants,[System.Windows.Automation.Condition]::TrueCondition)|Where-Object{$_.Current.Name -eq 'Keep running in notification area' -and $_.Current.ControlType -eq [System.Windows.Automation.ControlType]::Button}|Select-Object -First 1
    $wasOn=$false
    if($tray){$t=$tray.GetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern);$wasOn=$t.Current.ToggleState -eq 'On';if($wasOn){$t.Toggle(); $deadline=(Get-Date).AddSeconds(5); do {Start-Sleep -Milliseconds 150; $saved=(Get-Content (Join-Path $env:LOCALAPPDATA 'SendNear\Beta\tray.txt') -Raw).Trim()} while($saved -ne 'false' -and (Get-Date) -lt $deadline); if($saved -ne 'false'){throw 'Tray disable did not persist; refusing close.'}}}
    if(!$p.CloseMainWindow() -or !$p.WaitForExit(10000)){throw 'Old app did not close gracefully.'}
    if($wasOn){[IO.File]::WriteAllText((Join-Path $env:LOCALAPPDATA 'SendNear\Beta\tray.txt'),'true')}
}
# Copy only project-generated binaries/assets; do not touch app data or firewall.
Copy-Item -Path (Join-Path $source '*') -Destination $stable -Recurse -Force
if((Get-FileHash $exe).Hash -ne (Get-FileHash (Join-Path $source 'SendNear.exe')).Hash){throw 'Executable copy mismatch'}
if((Get-FileHash (Join-Path $stable 'sendnear_engine.dll')).Hash -ne (Get-FileHash (Join-Path $source 'sendnear_engine.dll')).Hash){throw 'Engine copy mismatch'}
$p=Start-Process -FilePath $exe -PassThru
Start-Sleep -Seconds 2
$p.Refresh();if($p.HasExited){throw 'Candidate failed to launch'}
$p|Select-Object Id,Path,MainWindowTitle
'Stable authorized test path reused; no firewall rule changes.'
