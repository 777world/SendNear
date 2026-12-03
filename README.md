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

SendNear is an original local file-transfer project for Windows and Android, built around a shared Rust engine. Direct encrypted transfer without a required cloud service is the goal.

**Internal development snapshot, not a production release.** No installers, APKs, signing keys, toolchain binaries or local user data are included.

- Native WinUI 3 desktop and Android Java interfaces, light and dark appearance, file/media/text selection, nearby discovery, QR identity inspection and explicit receiving approval.
- Authenticated TLS 1.3, BLAKE3 integrity, bounded file manifests, no-overwrite publication and nested-path validation.
- Separate TCP/QUIC, resume and persistent journal experiments; these are not all integrated into the normal app workflow.

[Build instructions](docs/BUILD.md) · [Verification](docs/VERIFICATION.md) · [Development handoff](AGENTS.md) · [Security](SECURITY.md) · [Product requirements](PRODUCT_ACCEPTANCE.md)

Current internal versions: Windows 0.4.1 and Android 0.11. Competitive performance against LocalSend is a target, not a demonstrated result. No public release or open-source license has been selected.
