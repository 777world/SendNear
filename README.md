<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="branding/approved-vector/lockup-horizontal-light.svg">
    <img src="branding/approved-vector/lockup-horizontal-dark.svg" alt="SendNear" width="320">
  </picture>
</p>
<p align="center">Big files. Short distances.</p>
<p align="center">
  <a href="https://github.com/777world/SendNear/actions/workflows/ci.yml"><img src="https://github.com/777world/SendNear/actions/workflows/ci.yml/badge.svg?branch=main" alt="Source checks"></a>
  <img src="https://img.shields.io/badge/status-internal%20development-informational" alt="Internal development">
</p>

SendNear is a local file-transfer application for Windows and Android, powered by a shared Rust engine. Files travel directly between nearby devices without a required cloud service.

**Internal development snapshot.** The source is under active development and is not a production release.

- Native WinUI 3 and Android interfaces with light and dark appearance, nearby discovery, QR authorization, file and folder selection, and transfer history.
- Authenticated TLS 1.3, certificate-bound consent, BLAKE3 verification, bounded streaming, safe destination validation and no-overwrite publication.
- Live transfer phases, cancellation, independent file verification, and native sharing integration.
- Automated regression tests and locked dependency checks.

## Verification

The current internal candidate passed 39 native regression tests, strict Rust static analysis, and 1 GiB and 2 GiB physical-device transfers in both directions with independent SHA-256 verification. These results do not constitute production certification.

[Build instructions](docs/BUILD.md) · [Verification](docs/VERIFICATION.md) · [Development guide](AGENTS.md) · [Security](SECURITY.md) · [Product requirements](PRODUCT_ACCEPTANCE.md)

Windows 0.4.1 · Android 0.11 (internal). Generated binaries, local signing keys, toolchains and user data are not included. No public release or open-source license has been selected.
