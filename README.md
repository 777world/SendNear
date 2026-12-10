<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="branding/approved-vector/lockup-horizontal-light.svg">
    <img src="branding/approved-vector/lockup-horizontal-dark.svg" alt="SendNear" width="320">
  </picture>
</p>

<p align="center"><strong>Big files. Short distances.</strong></p>
<p align="center">Free, open-source file sharing between Windows and Android. No cloud account required.</p>

<p align="center">
  <a href="https://github.com/777world/SendNear/releases/download/v0.4.2/SendNear-Setup-0.4.2.exe"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/visuals/buttons/windows.svg"><img src="docs/visuals/buttons/windows-light.svg" alt="Download Windows installer" width="224" height="48"></picture></a>
  <a href="https://github.com/777world/SendNear/releases/download/v0.4.2/SendNear-Android.apk"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/visuals/buttons/android-new.svg"><img src="docs/visuals/buttons/android-new-light.svg" alt="Download APK for newer Android phones" width="224" height="48"></picture></a>
  <a href="https://github.com/777world/SendNear/releases/download/v0.4.2/SendNear-Android.apk"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/visuals/buttons/android-old.svg"><img src="docs/visuals/buttons/android-old-light.svg" alt="Download APK for older 64-bit Android phones" width="224" height="48"></picture></a>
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

SendNear is free and open source. Contributions, bug reports and optional donations are welcome. Donations do not unlock features.

<p align="center">
  <a href="https://www.paypal.com/paypalme/aceevisuals"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/visuals/buttons/support.svg"><img src="docs/visuals/buttons/support-light.svg" alt="Support SendNear" width="224" height="48"></picture></a>
</p>

[GPL-3.0-only](LICENSE) &middot; [Branding and artwork](LICENSE-BRANDING.md) &middot; [Third-party notices](NOTICE) &middot; [Trademark policy](TRADEMARKS.md)

Copyright © 2026 Acevisuals Dev Co.
