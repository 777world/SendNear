<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="branding/approved-vector/lockup-horizontal-light.svg">
    <img src="branding/approved-vector/lockup-horizontal-dark.svg" alt="SendNear" width="320">
  </picture>
</p>

<p align="center"><strong>Big files. Short distances.</strong></p>
<p align="center">Free, open-source file sharing between Windows and Android. No cloud account required.</p>

<p align="center">
  <a href="https://github.com/777world/SendNear/releases/download/v0.4.3/SendNear-Setup-0.4.3-UNSIGNED.exe"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/visuals/buttons/windows.svg"><img src="docs/visuals/buttons/windows-light.svg" alt="Download Windows installer" width="224" height="48"></picture></a>
  <a href="https://github.com/777world/SendNear/releases/download/v0.4.3/SendNear-Android.apk"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/visuals/buttons/android-new.svg"><img src="docs/visuals/buttons/android-new-light.svg" alt="Download APK for newer Android phones" width="224" height="48"></picture></a>
  <a href="https://github.com/777world/SendNear/releases/download/v0.4.3/SendNear-Android-8-9-64bit.apk"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/visuals/buttons/android-old.svg"><img src="docs/visuals/buttons/android-old-light.svg" alt="Download APK for older 64-bit Android phones" width="224" height="48"></picture></a>
</p>

<p align="center">
  <a href="https://github.com/777world/SendNear/releases/tag/v0.4.3">Release v0.4.3</a> &middot;
  <a href="https://github.com/777world/SendNear/releases/download/v0.4.3/SHA256SUMS.txt">Checksums</a> &middot;
  <a href="SECURITY.md">Security</a> &middot;
  <a href="https://www.paypal.com/paypalme/aceevisuals">Support development</a>
</p>

---

## Download

| Platform | Version | Requirements |
| --- | --- | --- |
| Windows | 0.4.3 | Windows 10/11 x64 |
| Android — newer phones | 0.12.0 | Android 10 or later, 64-bit |
| Android — older phones | 0.12.0 | Android 8 or 9, 64-bit |

Both Android buttons download the same officially signed APK (ARM64 and x86-64). Android 7 and earlier and 32-bit devices are not supported. Older-device compatibility is based on the build configuration, not completed physical-device testing.

The Windows installer is unsigned; Windows may display a publisher or SmartScreen warning. The Android APK uses the existing SendNear release certificate.

## Latest release: Windows 0.4.3 / Android 0.12.0

Released December 11, 2026. Android uses the original official signing certificate; the Windows installer is unsigned. Both Android downloads contain identical signed bytes.

### Two receive modes

| Mode | Storage behavior | Best for |
| --- | --- | --- |
| **Fast Mode** (default for new profiles) | Encrypted transport, mandatory BLAKE3 and exact length; normal OS writeback | Ordinary single-file transfers |
| **Regular Mode** | Explicit storage synchronization and full readback verification | Extra storage durability |

The receiver chooses the mode. Fast Mode does not provide the same power-loss durability as Regular Mode. Batch transfers, checkpoint recovery and unsupported destination providers keep strict verification.

### Individual file controls (Preview)

Review an exact incoming manifest, then track, pause, resume or cancel individual files independently. Windows and Android support the preview send/receive path, with verified destination saving. Current limits include flat file selections, bounded independent lanes and incomplete crash-recovery coverage. Existing folder and normal transfer paths remain available.

### Measured performance

Physical Windows-to-Android Wi-Fi test, 100 files of 1 MiB each, two trials per app:

| Tested version | Trial 1 | Trial 2 | Mean |
| --- | ---: | ---: | ---: |
| SendNear RC11 | 9.440 s | 8.963 s | **9.202 s** |
| LocalSend 1.19.0 | 10.692 s | 11.249 s | 10.970 s |

**16.1% shorter observed batch completion time** for SendNear in this specific test. All 400 outputs matched independent SHA-256 checks. Timers used different discovery/preparation boundaries and included manual approval; this is not a controlled throughput comparison or a claim of universal superiority.

In a separate same-PC 1 GiB test, Fast Mode averaged 11.796 s versus 15.950 s for Regular Mode (26.0% shorter completion time, three alternating trials, all six hashes matched). On physical Android, Fast and Regular native receive times were 52.520 s and 57.134 s respectively (single trials). These are mode comparisons, not matched LocalSend results.

[Batch comparison methodology](docs/PERFORMANCE-RC11.md) · [Mode benchmark](docs/PERFORMANCE-RC19.md) · [Physical Fast Mode](docs/PERFORMANCE-RC20-PHYSICAL.md)

### Release validation

Physical transfers in both directions passed on QA builds. Android public Downloads saving matched all three destination hashes; Windows destination acceptance passed three isolated 18-file trials, with 51 completed file hashes and three cancelled files excluded. RC32 GUI and isolated installer lifecycle checks passed within their documented scope. The Android signature and candidate bytes were verified; Windows Authenticode, production upgrade acceptance and full crash/recovery and storage-fault tests remain outstanding. The public distribution is not a claim of completed production certification.

[Physical acceptance](docs/RC31-PUBLIC-PUBLICATION-VERIFICATION.md) · [Windows destination tests](docs/RC32-WINDOWS-DESTINATION-VERIFICATION.md) · [RC32 audit](docs/RC32-RELEASE-HARDENING.md)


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
- **Previous versions:** Windows 0.4.2 and Android 0.11.1; superseded by 0.4.3 / 0.12.0.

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
