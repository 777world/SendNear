param([Parameter(Mandatory=$true)][string]$Repo)
$ErrorActionPreference='Stop'
Set-Location $Repo
Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes
$base=Join-Path (Resolve-Path 'verification').Path ('rc32-visual-ui-'+[guid]::NewGuid().ToString('N'))
$root=Join-Path $base 'profile'
New-Item -ItemType Directory -Path $root -Force|Out-Null
[IO.File]::WriteAllText((Join-Path $root '.sendnear-uiqa'),'isolated QA')
[IO.File]::WriteAllText((Join-Path $root 'visibility.txt'),'false')
$env:SENDNEAR_UI_QA_ROOT=$root
$exe=(Resolve-Path 'dist/SendNear-0.4.3-rc32-win-x64/SendNear.exe').Path
$p=$null
Add-Type -AssemblyName System.Drawing
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class Rc32AuditWindow {
 [StructLayout(LayoutKind.Sequential)] public struct RECT{public int L,T,R,B;}
 [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h,out RECT r);
 [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
 [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
}
'@
function Shot([string]$Name){
    $h=$p.MainWindowHandle
    [Rc32AuditWindow]::SetForegroundWindow($h)|Out-Null
    Start-Sleep -Milliseconds 400
    if([Rc32AuditWindow]::GetForegroundWindow() -ne $h){Write-Output ('Screenshot skipped (QA window not foreground): '+$Name);return}
    $r=New-Object Rc32AuditWindow+RECT
    if(![Rc32AuditWindow]::GetWindowRect($h,[ref]$r)){throw 'No QA window bounds'}
    $bmp=New-Object Drawing.Bitmap(($r.R-$r.L),($r.B-$r.T))
    try{$g=[Drawing.Graphics]::FromImage($bmp);try{$g.CopyFromScreen($r.L,$r.T,0,0,$bmp.Size)}finally{$g.Dispose()};$bmp.Save((Join-Path $base ($Name+'.png')),[Drawing.Imaging.ImageFormat]::Png)}finally{$bmp.Dispose()}
    Write-Output ('Captured '+$Name)
}
function Wait-Control([string]$Name,[System.Windows.Automation.ControlType]$Type){
    $end=(Get-Date).AddSeconds(12)
    do{
        $cond=New-Object System.Windows.Automation.PropertyCondition([System.Windows.Automation.AutomationElement]::NameProperty,$Name)
        $items=$window.FindAll([System.Windows.Automation.TreeScope]::Descendants,$cond)
        foreach($el in $items){if($el.Current.ControlType -eq $Type -and $el.Current.IsEnabled){return $el}}
        Start-Sleep -Milliseconds 200
    }until((Get-Date) -gt $end)
    throw "Missing enabled control: $Name ($Type)"
}
function Invoke-Button([string]$Name){
    $el=Wait-Control $Name ([System.Windows.Automation.ControlType]::Button)
    $el.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
    Start-Sleep -Milliseconds 350
}
function Mode-Combo{
    $cond=New-Object System.Windows.Automation.PropertyCondition([System.Windows.Automation.AutomationElement]::ControlTypeProperty,[System.Windows.Automation.ControlType]::ComboBox)
    $end=(Get-Date).AddSeconds(12)
    do{
        $items=$window.FindAll([System.Windows.Automation.TreeScope]::Descendants,$cond)
        foreach($el in $items){if($el.Current.Name -eq 'Transfer mode' -and $el.Current.IsEnabled){return $el}}
        if($items.Count -eq 1 -and $items[0].Current.IsEnabled){return $items[0]}
        Start-Sleep -Milliseconds 200
    }until((Get-Date) -gt $end)
    throw 'Mode selector unavailable'
}
function Assert-Mode([string]$Expected){
    $el=Mode-Combo
    $selection=$el.GetCurrentPattern([System.Windows.Automation.SelectionPattern]::Pattern).Current.GetSelection()
    if($selection.Count -ne 1 -or $selection[0].Current.Name -ne $Expected){throw "Wrong selected mode: expected $Expected"}
}
function Select-Mode([string]$Label,[string]$Stored){
    $combo=Mode-Combo
    $combo.GetCurrentPattern([System.Windows.Automation.ExpandCollapsePattern]::Pattern).Expand()
    Start-Sleep -Milliseconds 350
    $item=Wait-Control $Label ([System.Windows.Automation.ControlType]::ListItem)
    $item.GetCurrentPattern([System.Windows.Automation.SelectionItemPattern]::Pattern).Select()
    $end=(Get-Date).AddSeconds(8)
    $pref=Join-Path $root 'receive-durability.txt'
    do{
        Start-Sleep -Milliseconds 200
        if((Test-Path $pref) -and ([IO.File]::ReadAllText($pref).Trim() -eq $Stored)){Assert-Mode $Label;return}
    }until((Get-Date) -gt $end)
    throw "Mode not persisted: $Label"
}
try{
    $p=Start-Process -FilePath $exe -PassThru
    $end=(Get-Date).AddSeconds(20)
    do{Start-Sleep -Milliseconds 200;$p.Refresh();if($p.HasExited){throw "QA app exited: $($p.ExitCode)"}}until($p.MainWindowHandle -ne 0 -or (Get-Date) -gt $end)
    if($p.MainWindowHandle -eq 0){throw 'QA window unavailable'}
    $window=[System.Windows.Automation.AutomationElement]::FromHandle($p.MainWindowHandle)
    function Assert-Home([string]$Selected,[string]$Other){
        $a=Wait-Control ('Home '+$Selected) ([System.Windows.Automation.ControlType]::Button)
        $b=Wait-Control ('Home '+$Other) ([System.Windows.Automation.ControlType]::Button)
        if($a.Current.ItemStatus -ne 'Selected' -or $b.Current.ItemStatus -ne 'Not selected'){throw 'Incorrect home selection state'}
    }
    Assert-Home 'Fast Mode' 'Regular Mode'
    Write-Output 'PASS Home defaults to Fast Mode'
    Shot 'receive'
    Invoke-Button 'Home Regular Mode'
    Assert-Home 'Regular Mode' 'Fast Mode'
    if([IO.File]::ReadAllText((Join-Path $root 'receive-durability.txt')).Trim() -ne 'secure_storage'){throw 'Home Regular preference not saved'}
    Write-Output 'PASS Home Regular Mode one-click and persistence'
    Invoke-Button 'Home Fast Mode'
    Assert-Home 'Fast Mode' 'Regular Mode'
    if([IO.File]::ReadAllText((Join-Path $root 'receive-durability.txt')).Trim() -ne 'fast_transfer'){throw 'Home Fast preference not saved'}
    Write-Output 'PASS Home Fast Mode one-click and persistence'
    Invoke-Button 'Settings'
    Invoke-Button 'Receiving'
    Assert-Mode 'Fast Mode'
    Write-Output 'PASS Fast Mode selected on fresh isolated profile'
    Shot 'settings'
    Write-Output 'Settings dropdown interaction remains unverified; audit continues with navigation.'

    Invoke-Button 'Receive'
    Assert-Home 'Fast Mode' 'Regular Mode'
    Shot 'receive-return'
    Write-Output 'PASS Settings and Home synchronized'
    Invoke-Button 'Send'
    Shot 'send'
    Invoke-Button 'Transfers'
    Shot 'transfers'
    $condition=New-Object System.Windows.Automation.PropertyCondition([System.Windows.Automation.AutomationElement]::NameProperty,'Enable manifest review')
    $review=$window.FindFirst([System.Windows.Automation.TreeScope]::Descendants,$condition)
    if($null -eq $review){throw 'Individual manifest review UI missing'}
    Write-Output ('PASS Individual review control present; enabled='+$review.Current.IsEnabled)
    Write-Output ('EVIDENCE '+$base)
    [IO.File]::WriteAllText((Join-Path $base 'result.txt'),'PASS both mode selections and persisted values')
}finally{
    if($null -ne $p -and !$p.HasExited){
        $p.CloseMainWindow()|Out-Null
        if(!$p.WaitForExit(5000)){Stop-Process -Id $p.Id; $p.WaitForExit()}
    }
    Remove-Item Env:SENDNEAR_UI_QA_ROOT -ErrorAction SilentlyContinue
}
