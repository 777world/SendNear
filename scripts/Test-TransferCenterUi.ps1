param([string]$Root)
$ErrorActionPreference='Stop'
Set-Location $Root
Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes
Add-Type -AssemblyName System.Drawing
Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class SendNearQaWindow {
 [StructLayout(LayoutKind.Sequential)] public struct RECT{public int L,T,R,B;}
 [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h,out RECT r);
 [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
 [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
 [DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr h,int x,int y,int w,int hgt,bool redraw);
}
'@
$state=Get-Content tooling/uiqa-current.json -Raw | ConvertFrom-Json
$theme=if(Test-Path (Join-Path $state.root "appearance.txt")){(Get-Content (Join-Path $state.root "appearance.txt") -Raw).Trim().ToLowerInvariant()}else{"default-original-dark"}
$env:SENDNEAR_UI_QA_ROOT=$state.root
$exe=(Resolve-Path dist/SendNear-uiqa-win-x64/SendNear.exe).Path
$p=Start-Process -FilePath $exe -PassThru
try{
 $deadline=(Get-Date).AddSeconds(20)
 do{Start-Sleep -Milliseconds 200;$p.Refresh();if($p.HasExited){throw "QA app exited: $($p.ExitCode)"}}until($p.MainWindowHandle -ne 0 -or (Get-Date) -gt $deadline)
 if($p.MainWindowHandle -eq 0){throw 'QA window unavailable'}
 $h=$p.MainWindowHandle
 $window=[System.Windows.Automation.AutomationElement]::FromHandle($h)
 function Find-Name([string]$Name){
    $condition=New-Object System.Windows.Automation.PropertyCondition([System.Windows.Automation.AutomationElement]::NameProperty,$Name)
    $window.FindFirst([System.Windows.Automation.TreeScope]::Descendants,$condition)
 }
 function Wait-Name([string]$Name){
    $end=(Get-Date).AddSeconds(12)
    do{$el=Find-Name $Name;if($null -ne $el){return $el};Start-Sleep -Milliseconds 200}until((Get-Date) -gt $end)
    throw "Missing UI element: $Name"
 }
 function Invoke-Name([string]$Name){
    $el=Wait-Name $Name
    if(!$el.Current.IsEnabled){throw "Disabled UI element: $Name"}
    $pattern=$el.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern)
    $pattern.Invoke()
    Start-Sleep -Milliseconds 300
 }
 function Shot([string]$Name){
    [SendNearQaWindow]::SetForegroundWindow($h)|Out-Null
    Start-Sleep -Milliseconds 350
    if([SendNearQaWindow]::GetForegroundWindow() -ne $h){Write-Output "Screenshot skipped; QA window not foreground";return}
    $rect=New-Object SendNearQaWindow+RECT
    if(![SendNearQaWindow]::GetWindowRect($h,[ref]$rect)){throw 'No window bounds'}
    $bmp=New-Object Drawing.Bitmap(($rect.R-$rect.L),($rect.B-$rect.T))
    try{$graphics=[Drawing.Graphics]::FromImage($bmp);try{$graphics.CopyFromScreen($rect.L,$rect.T,0,0,$bmp.Size)}finally{$graphics.Dispose()};$bmp.Save((Join-Path $state.base "$Name.png"),[Drawing.Imaging.ImageFormat]::Png)}finally{$bmp.Dispose()}
    Write-Output "Captured $Name"
 }
 Start-Sleep -Seconds 2
 Invoke-Name 'Transfers'
 $null=Wait-Name 'No active transfers'
 Shot ('live-'+$theme)
 function Open-RecoveryReceiver([bool]$Resume,[string]$Address){
    Invoke-Name 'Recoverable transfer'
    $role=Wait-Name 'Recovery direction'
    $expand=$role.GetCurrentPattern([System.Windows.Automation.ExpandCollapsePattern]::Pattern);$expand.Expand()
    $condition=New-Object System.Windows.Automation.PropertyCondition([System.Windows.Automation.AutomationElement]::NameProperty,'Receive')
    $items=$window.FindAll([System.Windows.Automation.TreeScope]::Descendants,$condition)
    $item=$null
    foreach($candidate in $items){if($candidate.Current.ControlType -eq [System.Windows.Automation.ControlType]::ListItem){$item=$candidate;break}}
    if($null -eq $item){throw 'Receive role item unavailable'}
    $item.GetCurrentPattern([System.Windows.Automation.SelectionItemPattern]::Pattern).Select()
    Start-Sleep -Milliseconds 200
    $descriptor=Wait-Name 'Approved transfer descriptor'
    $descriptor.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern).SetValue(($state.plan|ConvertTo-Json -Compress))
    $addressBox=Wait-Name 'Receiver IPv4 address and port'
    $addressBox.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern).SetValue($Address)
    if($Resume){
        $check=Wait-Name 'Resume existing received data'
        $check.GetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern).Toggle()
    }
    Invoke-Name 'Start transfer'
 }
 function Wait-PauseButton(){
    $condition=New-Object System.Windows.Automation.PropertyCondition([System.Windows.Automation.AutomationElement]::ControlTypeProperty,[System.Windows.Automation.ControlType]::Button)
    $end=(Get-Date).AddSeconds(15)
    do{
        $buttons=$window.FindAll([System.Windows.Automation.TreeScope]::Descendants,$condition)
        foreach($b in $buttons){if($b.Current.Name.StartsWith('Pause transfer ') -and $b.Current.IsEnabled -and !$b.Current.IsOffscreen){return $b}}
        Start-Sleep -Milliseconds 150
    }until((Get-Date) -gt $end)
    throw 'No active pause button'
 }
 Open-RecoveryReceiver $false $state.address
 $pause=Wait-PauseButton
 $sender=Start-Process -FilePath 'python.exe' -ArgumentList @('scripts/uiqa_checkpoint_sender.py','--slow') -RedirectStandardOutput (Join-Path $state.base 'slow-sender.txt') -RedirectStandardError (Join-Path $state.base 'slow-sender-error.txt') -PassThru
 $null=$sender.Handle
 try{
    $progressDeadline=(Get-Date).AddSeconds(25)
    do {
        if($sender.HasExited){throw ('Sender stopped before a durable checkpoint: '+(Get-Content (Join-Path $state.base 'slow-sender-error.txt') -Raw))}
        $bar=Find-Name 'Transfer progress'
        $percent=0
        if($null -ne $bar){
            $range=$null
            if($bar.TryGetCurrentPattern([System.Windows.Automation.RangeValuePattern]::Pattern,[ref]$range)){$percent=$range.Current.Value}
        }
        if($percent -ge 8 -and $percent -lt 95){break}
        Start-Sleep -Milliseconds 100
    }until((Get-Date) -gt $progressDeadline)
    if($percent -lt 8 -or $percent -ge 95){throw 'No durable checkpoint progress before pause'}
    Shot ('recovery-active-'+$theme)
    $pause=Wait-PauseButton
    $pause.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
    $null=Wait-Name 'No active transfers'
    if(!$sender.WaitForExit(15000) -or $sender.ExitCode -ne 0){throw 'Slow checkpoint sender did not stop cleanly'}
 }finally{if(!$sender.HasExited){$sender.Kill();$sender.WaitForExit()}}
 Invoke-Name 'History'
 $null=Wait-Name ('Receive '+[char]0xB7+' Paused')
 Invoke-Name 'Live'
 Open-RecoveryReceiver $true $state.resume_address
 $sender=Start-Process -FilePath 'python.exe' -ArgumentList @('scripts/uiqa_checkpoint_sender.py') -RedirectStandardOutput (Join-Path $state.base 'resume-sender.txt') -RedirectStandardError (Join-Path $state.base 'resume-sender-error.txt') -PassThru
 $null=$sender.Handle
 try{
    if(!$sender.WaitForExit(30000) -or $sender.ExitCode -ne 0){throw ('Resume failed: '+(Get-Content (Join-Path $state.base 'resume-sender-error.txt') -Raw))}
    $null=Wait-Name 'No active transfers'
 }finally{if(!$sender.HasExited){$sender.Kill();$sender.WaitForExit()}}
 Get-Content (Join-Path $state.base 'resume-sender.txt')
 Invoke-Name 'History'
 $null=Wait-Name ('Receive '+[char]0xB7+' Completed')
 Write-Output 'PASS real UI pause, persistent paused state and explicit checkpoint resumption'
 Invoke-Name 'Live'
 Invoke-Name 'Queue'
 $null=Wait-Name '2 pending'
 Shot ('queue-'+$theme)
 Invoke-Name 'Remove'
 $null=Wait-Name '1 pending'
 Write-Output 'PASS real UI queue cancellation'
 Invoke-Name 'History'
 $null=Wait-Name ('Send '+[char]0xB7+' Failed')
 Shot ('history-'+$theme)
 Invoke-Name 'Received'
 $null=Wait-Name 'Send to Android: sample-package.apk'
 Shot ('received-'+$theme)
 Invoke-Name 'Send to Android: sample-package.apk'
 $null=Wait-Name 'sample-package.apk'
 Shot ('send-package-'+$theme)
 Write-Output 'PASS received APK primary action returns to Send with selected package (no execution)'
 Invoke-Name 'Transfers'
 Invoke-Name 'Queue'
 $null=Wait-Name '1 pending'
 $rect=New-Object SendNearQaWindow+RECT
 [SendNearQaWindow]::GetWindowRect($h,[ref]$rect)|Out-Null
 [SendNearQaWindow]::MoveWindow($h,$rect.L,$rect.T,680,700,$true)|Out-Null
 Start-Sleep -Milliseconds 500
 foreach($name in @('Live','Queue','History','Received')){
    $el=Wait-Name $name
    if($el.Current.IsOffscreen -or $el.Current.BoundingRectangle.Width -lt 30){throw "Narrow tab inaccessible: $name"}
 }
 Shot ('queue-narrow-'+$theme)
 Write-Output 'PASS native window navigation, history, queue and narrow-width tab layout'
}finally{
 if(!$p.HasExited){$p.CloseMainWindow()|Out-Null;if(!$p.WaitForExit(5000)){$p.Kill();$p.WaitForExit();Write-Output 'Stopped only the isolated QA process'}}
}
