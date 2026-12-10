<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="branding/approved-vector/lockup-horizontal-light.svg">
    <img src="branding/approved-vector/lockup-horizontal-dark.svg" alt="SendNear" width="320">
  </picture>
</p>

<p align="center"><strong>Big files. Short distances.</strong></p>
<p align="center">Send files directly between Windows PCs and Android phones. No cloud account required.</p>

<p align="center">
  <a href="https://github.com/777world/SendNear/releases/download/v0.4.1-rc.1/SendNear-0.4.1-Windows-x64.exe">
    <img src="https://img.shields.io/badge/Download_for_PC-Windows_installer-238636?style=for-the-badge&logo=windows&logoColor=white" alt="Download SendNear for Windows PC">
  </a>
  &nbsp;
  <a href="https://github.com/777world/SendNear/releases/download/v0.4.1-rc.1/SendNear-0.11.0-Android.apk">
    <img src="https://img.shields.io/badge/Download_for_phone-Android_APK-30363d?style=for-the-badge&logo=android&logoColor=white" alt="Download SendNear for Android phone">
  </a>
</p>

<p align="center">
  <a href="https://github.com/777world/SendNear/releases/tag/v0.4.1-rc.1"><img src="https://img.shields.io/badge/release-v0.4.1--rc.1-64748b" alt="Preview release v0.4.1-rc.1"></a>
  <a href="https://github.com/777world/SendNear/actions/workflows/ci.yml"><img src="https://github.com/777world/SendNear/actions/workflows/ci.yml/badge.svg?branch=main" alt="Source checks"></a>
</p>

<p align="center"><sub>Windows x64 | Android ARM64 and x86-64</sub></p>
<p align="center">
  <a href="https://github.com/777world/SendNear/releases/tag/v0.4.1-rc.1">Release notes</a>
  | <a href="https://github.com/777world/SendNear/releases/download/v0.4.1-rc.1/SHA256SUMS.txt">SHA-256 checksums</a>
  | <a href="docs/BUILD.md">Build instructions</a>
  | <a href="docs/VERIFICATION.md">Verification</a>
  | <a href="SECURITY.md">Security</a>
</p>

---

**Preview release - not yet a stable production release.** The Windows installer is not Authenticode-signed and may display a Windows publisher warning. The Android APK is signed with the dedicated SendNear release key, but this preview has not completed final runtime testing on physical devices.

The Android preview uses a separate application ID (`com.sendnear.app`). It installs separately from internal builds; existing app preferences and trusted-device records do not migrate automatically.

## What SendNear does

SendNear is a local file-transfer application for Windows and Android, powered by a shared Rust engine. Files travel directly between nearby devices without a required cloud service.

- Native Windows and Android interfaces with light and dark appearance.
- Nearby discovery and QR-based device authorization.
- File and folder selection, transfer history and native sharing integration.
- Authenticated TLS 1.3, certificate-bound consent and BLAKE3 verification.
- Bounded streaming, safe destination validation and no-overwrite publication.
- Live transfer phases, cancellation and independent file verification.

## Verification

The internal candidate passed 39 native regression tests, strict Rust static analysis, and 1 GiB and 2 GiB physical-device transfers in both directions with independent SHA-256 verification. These results do not constitute production certification. See the [verification record](docs/VERIFICATION.md) for scope and limitations.

## Downloads

The buttons above point to the current published preview assets. Visit [GitHub Releases](https://github.com/777world/SendNear/releases) for previous versions and release notes.

## Support

Optional contributions help support SendNear development. Donations are not required to transfer files.

[Support via PayPal](https://www.paypal.com/paypalme/aceevisuals)
