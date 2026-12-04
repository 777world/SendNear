param(
 [Parameter(Mandatory=$true)][string]$Artifact,
 [Parameter(Mandatory=$true)][string]$SignerThumbprint,
 [Parameter(Mandatory=$true)][uri]$TimestampUrl,
 [Parameter(Mandatory=$true)][string]$SignToolPath
)
$ErrorActionPreference='Stop'
$root=[IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$release=[IO.Path]::GetFullPath((Join-Path $root 'dist/SendNear-release-candidate-win-x64'))
$artifactPath=[IO.Path]::GetFullPath($Artifact)
if(!$artifactPath.StartsWith($release+[IO.Path]::DirectorySeparatorChar,[StringComparison]::OrdinalIgnoreCase)){throw 'Use the separate release candidate, never the installed application.'}
if([IO.Path]::GetFileName($artifactPath) -notmatch '^(SendNear\.exe|SendNear\.dll|sendnear_engine\.dll|SendNear-Setup-[0-9.]+-rc\.exe)$'){throw 'Unexpected signing artifact'}
if($SignerThumbprint -notmatch '^[a-fA-F0-9]{40}$' -or $TimestampUrl.Scheme -ne 'https'){throw 'Explicit certificate and HTTPS timestamp endpoint required'}
$cert=Get-Item -LiteralPath "Cert:\CurrentUser\My\$SignerThumbprint" -ErrorAction Stop
if(!$cert.HasPrivateKey -or $cert.NotAfter -le (Get-Date) -or $cert.NotBefore -gt (Get-Date) -or $cert.Subject -eq $cert.Issuer){throw 'A valid provisioned publisher certificate is required'}
if(!(@($cert.EnhancedKeyUsageList|ForEach-Object {$_.ObjectId.Value}) -contains '1.3.6.1.5.5.7.3.3')){throw 'Not a code-signing certificate'}
$tool=(Resolve-Path -LiteralPath $SignToolPath).Path
if([IO.Path]::GetFileName($tool) -ne 'signtool.exe' -or (Get-AuthenticodeSignature -LiteralPath $tool).Status -ne 'Valid'){throw 'Trusted Windows SDK SignTool required'}
$item=Get-Item -LiteralPath $artifactPath
if(($item.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0){throw 'Reparse point in release artifact'}
for($path=$item.Directory;$null -ne $path;$path=$path.Parent){if(($path.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0){throw 'Reparse point in release path'}}
if((Get-AuthenticodeSignature -LiteralPath $artifactPath).Status -ne 'NotSigned'){throw 'Refusing to replace an existing signature'}
$temp=Join-Path $item.DirectoryName ('.sign-'+[guid]::NewGuid().ToString('N')+$item.Extension)
try{
 Copy-Item -LiteralPath $artifactPath -Destination $temp
 & $tool sign /sha1 $SignerThumbprint /fd SHA256 /tr $TimestampUrl.AbsoluteUri /td SHA256 $temp
 if($LASTEXITCODE -ne 0){throw 'Signing failed'}
 & $tool verify /pa /all /tw $temp
 if($LASTEXITCODE -ne 0){throw 'Signature verification failed'}
 $sig=Get-AuthenticodeSignature -LiteralPath $temp
 if($sig.Status -ne 'Valid' -or $sig.SignerCertificate.Thumbprint -ne $SignerThumbprint -or !$sig.TimeStamperCertificate){throw 'Unexpected signer or missing timestamp'}
 [IO.File]::Replace($temp,$artifactPath,$null)
 Get-FileHash -LiteralPath $artifactPath -Algorithm SHA256
}finally{if(Test-Path -LiteralPath $temp){Remove-Item -LiteralPath $temp -Force}}
