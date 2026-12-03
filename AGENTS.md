# SendNear development handoff

Read README.md, docs/BUILD.md, docs/VERIFICATION.md, SECURITY.md and PRODUCT_ACCEPTANCE.md before changes. This source snapshot is the current baseline, not a release.

## Architecture
- experiments/transfer-bench: Rust library + CLI; app_session.rs implements current application protocol, offer.rs/control.rs/presence.rs/discovery.rs handle offers and local discovery, disk.rs/file_peer.rs handle verified IO. resume.rs/journal.rs/route.rs are experimental primitives, not full app scheduling. windows_bridge.rs and android_bridge.rs expose the native boundary.
- apps/windows-preview: C# WinUI 3, .NET 10 and Windows App SDK 2.7.0. apps/android-preview: Java native UI, JNI, Android SAF file staging and scoped MediaStore publishing. apps/android-qa: isolated test helper.
- branding/approved-vector: approved lockups and icon master. Preserve the established assets and UI direction. No competitor code, assets or protocol.

## Resume in this order
1. Reproduce locked Rust tests, release DLL and both Android ABIs; rebuild native apps. Use fresh output directories and verify packaged native binary hashes.
2. Reproduce Android startup engine-busy issue. Latest source retries identity initialization and clears transient busy status after a successful scan; this revision compiled but has not been runtime-verified. Investigate lifecycle/worker overlap and native guard before declaring fixed. Use dedicated SendNear_API33 emulator only; never the user's phone without consent.
3. Finish folder selection, nested history and MediaStore publication. Rust nested batch works; desktop picker currently rejects folders explicitly and Android publication assumes flat verified files. Preserve hierarchy and use safe path confinement. Current cap 32 files, 64 GiB per file/batch. Never silently truncate selection.
4. Implement bounded scheduling, per-recipient queue, cancel/pause/retry and app-integrated durable resume. Replace rigid total deadlines with bounded idle deadlines. Preserve verified checkpoints; make operations idempotent.
5. Improve route selection and automatic reverse connection. Authenticated readiness, never trust advertisements. Test blocked inbound directions, multicast failure, adapter changes and IPv6. No firewall weakening or cloud fallback.
6. Harden OS-backed identity keys, manifest consent, storage confinement, quotas and hostile-peer handling. Complete accessibility, native sharing, UI responsiveness, release packaging and signing.
7. Benchmark against official LocalSend on identical devices with encryption, verified disk completion and weak-link cases. Report measured results, including regressions. Emulator results do not establish physical Wi-Fi performance.

## Working rules
Keep changes small, test actual native app behavior, protect sibling projects, use synthetic files, keep secrets and generated artifacts out of Git. Do not create releases, publish binaries, change system security, or spend money without approval. Update verification with exact commands and results. No production or superiority claims without evidence.
