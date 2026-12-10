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
$theme=(Get-Content (Join-Path $state.root "appearance.txt") -Raw).Trim().ToLowerInvariant()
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
 Start-Sleep -Seconds 5
 Invoke-Name 'Transfers'
 Invoke-Name 'Received'
 Invoke-Name 'Send to Android: sample-package.apk'
 $null=Wait-Name 'sample-package.apk'
 Start-Sleep -Seconds 5
 Invoke-Name 'Send to two devices'
 function Choose([string]$Label,[string]$Name){
    $combo=Wait-Name $Label
    $combo.GetCurrentPattern([System.Windows.Automation.ExpandCollapsePattern]::Pattern).Expand()
    $condition=New-Object System.Windows.Automation.PropertyCondition([System.Windows.Automation.AutomationElement]::NameProperty,$Name)
    $end=(Get-Date).AddSeconds(8);$item=$null
    do {
      $items=$window.FindAll([System.Windows.Automation.TreeScope]::Descendants,$condition)
      foreach($candidate in $items){if($candidate.Current.ControlType -eq [System.Windows.Automation.ControlType]::ListItem){$item=$candidate;break}}
      if($item){break};Start-Sleep -Milliseconds 150
    }until((Get-Date) -gt $end)
    if(!$item){throw "Recipient missing: $Name"}
    $item.GetCurrentPattern([System.Windows.Automation.SelectionItemPattern]::Pattern).Select()
    Start-Sleep -Milliseconds 200
 }
 Choose 'First recipient' $state.recipient1
 Choose 'Second recipient' $state.recipient2
 Shot 'parallel-dialog-dark'
 Invoke-Name 'Start both'
 $null=Wait-Name '2 active transfers'
 $null=Wait-Name 'Sending · UIQA Recipient 1'
 $null=Wait-Name 'Sending · UIQA Recipient 2'
 Shot 'parallel-active-dark'
 $null=Wait-Name 'Transfer results'
 $null=Wait-Name 'UIQA Recipient 1 · Completed'
 $null=Wait-Name 'UIQA Recipient 2 · Completed'
 Shot 'parallel-results-dark'
 Invoke-Name 'Done'
 Write-Output 'PASS distinct live recipient cards and separate completed results'
}finally{
 if(!$p.HasExited){$p.CloseMainWindow()|Out-Null;if(!$p.WaitForExit(5000)){$p.Kill();$p.WaitForExit()}}
}
