# SendNear development guide

Read README.md, docs/BUILD.md, docs/VERIFICATION.md, SECURITY.md and PRODUCT_ACCEPTANCE.md before changing the project.

## Architecture

- `experiments/transfer-bench`: shared Rust engine and CLI. Application sessions, offers, authenticated discovery, bounded file streaming and verification are integrated; journal, resume and route experiments are not all integrated into production scheduling.
- `apps/windows-preview`: C# WinUI 3, .NET 10, Windows App SDK.
- `apps/android-preview`: native Java UI, JNI, descriptor-based sources, scoped storage and verified publication.
- `branding/approved-vector`: approved icon and lockups. Maintain the established brand.

## Development priorities

1. Reproduce locked native tests and strict Clippy; rebuild both clients from source and verify packaged engine hashes.
2. Harden destination confinement through final publication, including interruption, storage exhaustion and concurrent local filesystem changes.
3. Reduce Android publication overhead without weakening durable writes or integrity checks. Preserve scoped storage, provider fallbacks and explicit consent.
4. Complete crash recovery, bounded scheduling, resume, cancellation, and per-file retry.
5. Verify stale-address failover, network changes, identity ambiguity, hostile-peer limits, accessibility, notification and installer lifecycle.
6. Measure real-device performance under matched network and verification conditions. Report limitations and regressions.

Keep changes focused, preserve previous evidence, use isolated synthetic fixtures, and exclude credentials, signing material, personal data and generated artifacts. Do not change system security or publish releases without authorization. Never treat a compiled feature as a verified runtime result.
