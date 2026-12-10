<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="branding/approved-vector/lockup-horizontal-light.svg">
    <img src="branding/approved-vector/lockup-horizontal-dark.svg" alt="SendNear" width="320">
  </picture>
</p>

<p align="center"><strong>Big files. Short distances.</strong></p>
<p align="center">Direct file sharing between Windows and Android. No cloud account required.</p>

<p align="center">
  <a href="https://github.com/777world/SendNear/releases/download/v0.4.2/SendNear-Setup-0.4.2.exe"><img src="https://img.shields.io/badge/Windows-x64%20EXE-282828?style=for-the-badge&logo=windows&logoColor=white" alt="Download Windows installer"></a>
  <a href="https://github.com/777world/SendNear/releases/download/v0.4.2/SendNear-Android.apk"><img src="https://img.shields.io/badge/Newer%20phones-Android%2010%2B-282828?style=for-the-badge&logo=android&logoColor=white" alt="Download APK for newer Android phones"></a>
  <a href="https://github.com/777world/SendNear/releases/download/v0.4.2/SendNear-Android.apk"><img src="https://img.shields.io/badge/Older%20phones-Android%208%E2%80%939-282828?style=for-the-badge&logo=android&logoColor=white" alt="Download APK for older 64-bit Android phones"></a>
</p>

<p align="center">
  <a href="https://github.com/777world/SendNear/releases/tag/v0.4.2">Release v0.4.2</a> &middot;
  <a href="https://github.com/777world/SendNear/releases/tag/v0.4.2">Checksums</a> &middot;
  <a href="SECURITY.md">Security</a> &middot;
  <a href="https://www.paypal.com/paypalme/aceevisuals">Support development</a>
</p>

---

## Download

| Platform | Version | Requirements |
| --- | --- | --- |
| Windows | 0.4.2 | x64 |
| Android — newer phones | 0.11.1 | Android 10 or later, 64-bit |
| Android — older phones | 0.11.1 | Android 8 or 9, 64-bit |

Both Android buttons download the same officially signed APK (ARM64 and x86-64). Android 7 and earlier and 32-bit devices are not supported. Older-device compatibility is based on the build configuration, not completed physical-device testing.

The Windows installer is unsigned; Windows may display a publisher or SmartScreen warning. The Android APK uses the existing SendNear release certificate.

## What SendNear does

- Direct local-network transfers with nearby discovery, QR authorization and manual connection options.
- File, folder, media, text and link sharing, with native transfer history and received-file actions.
- TLS 1.3, certificate-bound device trust, explicit approval and mandatory file verification.
- Persistent transfer records, bounded scheduling, cancellation and recoverable transfers.
- Native Windows and Android interfaces with the original SendNear charcoal theme.

## What's new · December 10, 2026

- **Transfer engine:** typed application boundary, persistent lifecycle and queue records, independent cancellation, bounded concurrency and verified checkpoints.
- **Windows:** redesigned Transfer Center, simultaneous send/receive, two-recipient sending, pause/resume, folder recovery and per-file retry. Updated installer and uninstaller with verified cleanup.
- **Android:** refined Send and Receive screens, received-file forwarding, centered clickable branding, About and privacy details, and branded notifications. Single-file checkpoint receiving and two-recipient sending are implemented.
- **Branding:** approved monochrome vector artwork, matching launcher and executable icons, and centralized dark palette with integrity checks.
- **Release:** Windows 0.4.2 and signed Android 0.11.1 published together, replacing the previous preview.

## Verification

Source checks, native regression tests, Windows installer lifecycle and controlled transfer recovery tests passed. Earlier Android QA builds were tested on physical hardware, including encrypted transfers and notifications. The new Android recovery and concurrent sending paths still require physical-device acceptance testing. Automatic network rediscovery, broader Windows display scaling and separate-device interoperability remain incomplete.

See the [verification record](docs/VERIFICATION.md) for test scope and evidence. The official release is not a claim of completed production certification.

## Development

SendNear uses a shared Rust transfer engine, a native WinUI Windows client and a native Java Android client.

[Architecture](docs/ARCHITECTURE.md) · [Build instructions](docs/BUILD.md) · [Product acceptance](PRODUCT_ACCEPTANCE.md) · [Security](SECURITY.md)

## Support

Contributions are optional. All local transfer features remain available without payment.

[Support SendNear via PayPal](https://www.paypal.com/paypalme/aceevisuals)
