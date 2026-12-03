param([ValidateSet('x86_64-linux-android','aarch64-linux-android')][string]$Target='x86_64-linux-android')
$ErrorActionPreference='Stop'
$root=Split-Path -Parent $PSScriptRoot
$env:RUSTUP_HOME=Join-Path $root 'tooling\rustup'
$env:CARGO_HOME=Join-Path $root 'tooling\cargo'
$cargo=Join-Path $env:CARGO_HOME 'bin\cargo.exe'
$rustup=Join-Path $env:CARGO_HOME 'bin\rustup.exe'
$sdk=Join-Path $env:LOCALAPPDATA 'Android\Sdk'
$ndk=Join-Path $sdk 'ndk\28.2.13676358'
$bin=Join-Path $ndk 'toolchains\llvm\prebuilt\windows-x86_64\bin'
if (!(Test-Path -LiteralPath $cargo) -or !(Test-Path -LiteralPath (Join-Path $bin 'clang.exe'))) {throw 'Project Rust toolchain or pinned Android NDK missing.'}
$installed=@(& $rustup target list --installed --toolchain 1.99.1)
if ($LASTEXITCODE -ne 0 -or $installed -notcontains $Target) {throw "Rust target missing: $Target"}
$prefix=if($Target -eq 'x86_64-linux-android'){'x86_64-linux-android'}else{'aarch64-linux-android'}
$underscored=$Target.Replace('-','_')
$upper=$underscored.ToUpperInvariant()
$env:PATH=(Join-Path $env:CARGO_HOME 'bin')+';'+$bin+';'+$env:PATH
[Environment]::SetEnvironmentVariable("CARGO_TARGET_${upper}_LINKER",(Join-Path $bin "${prefix}26-clang.cmd"),'Process')
[Environment]::SetEnvironmentVariable("CC_$underscored",(Join-Path $bin 'clang.exe'),'Process')
[Environment]::SetEnvironmentVariable("CFLAGS_$underscored","--target=${prefix}26",'Process')
[Environment]::SetEnvironmentVariable("AR_$underscored",(Join-Path $bin 'llvm-ar.exe'),'Process')
$env:CARGO_TARGET_DIR=Join-Path $root 'tooling\android-target'
Push-Location (Join-Path $root 'experiments\transfer-bench')
try {
    & $cargo +1.99.1 build --release --locked --target $Target
    if($LASTEXITCODE -ne 0){throw "Android build failed: $LASTEXITCODE"}
    $output=Join-Path $env:CARGO_TARGET_DIR "$Target\release\sendnear-transfer-bench"
    if(!(Test-Path -LiteralPath $output)){throw 'Binary missing'}
    Write-Output "Android binary: $output"
    Get-FileHash -LiteralPath $output -Algorithm SHA256
} finally {Pop-Location}
