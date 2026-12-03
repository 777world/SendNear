# Developer build

Baseline: Windows 10/11 x64, Rust 1.99.1 (MSVC), .NET SDK 10.0.404, Windows App SDK 2.7.0, Python 3.14, Android Studio JBR, Android SDK platform 36/build-tools 36.0.0, NDK 28.2.13676358, API 26 native minimum; Android target SDK 33 for internal preview. Install official toolchains, not from Git. No signing secrets are required for source tests.

## Engine
From repository root: cargo test --locked --manifest-path experiments/transfer-bench/Cargo.toml
Then: cargo build --release --locked --manifest-path experiments/transfer-bench/Cargo.toml
Then: python scripts/test_nested_batch_qa.py

## Assets
Run python scripts/fetch_assets.py to fetch pinned-checksum upstream fonts and ZXing jar; the font files and jar are intentionally not tracked. Their notices and manifest are tracked. Run python -m pip install Pillow resvg-py==0.5.0 in an isolated environment, then python scripts/build_windows_brand_icon.py. The SVG master is tracked. Run python scripts/prepare_brand_resources.py to verify Android resources. Downloads fail closed if the upstream bytes no longer match the manifest.

## Windows
Install .NET SDK 10.0.404 using Microsoft's official installer or archive. Build from root with dotnet restore apps/windows-preview/SendNear.Preview.csproj --locked-mode -p:Platform=x64, then dotnet publish apps/windows-preview/SendNear.Preview.csproj -c Release -p:Platform=x64 --no-restore -o dist/SendNear-0.4.1-internal-win-x64. Ensure App.xbf, MainWindow.xbf and SendNear.pri are present (copy from the matching build folder if publish omitted them). Compare packaged sendnear_engine.dll SHA-256 with release engine DLL. The NSIS recipe is retained for 0.4.1 internal lifecycle testing; rebuild its owned-file manifest for any changed payload before use. No release files are checked in.

## Android
Set up Rust Android targets via rustup target add x86_64-linux-android aarch64-linux-android --toolchain 1.99.1. Use scripts/Build-AndroidBench.ps1 for each target; it expects the project-local Rust installation under tooling/cargo and tooling/rustup. Alternatively use installed cargo/rustup with the same NDK linker, CC/CFLAGS/AR and CARGO_TARGET_DIR=tooling/android-target settings shown in the script. Build using python scripts/build_android_preview.py after both native builds and assets. The script generates a new local debug signing key if absent; do not track it. A new debug signer cannot update APKs signed with an old key.

Create dedicated AVD SendNear_API33 (Google APIs Android 13 x86_64), launch on port 5560, verify adb -s emulator-5560 emu avd name before install. Never target a physical device or another project's emulator. The historical emulator transfer scripts use this fixed dedicated serial. Verify APK signature, alignment and both native library hashes before testing.
