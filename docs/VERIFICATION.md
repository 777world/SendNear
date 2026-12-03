# Verification — 2026-12-03

## Latest confirmed work
- Fresh Windows Rust debug suite: 27 passed, 0 failed (cargo test --locked --manifest-path experiments/transfer-bench/Cargo.toml). Includes encrypted TCP/QUIC, wrong identity, unsafe paths, no-overwrite, resume prototype, journal and exact-length hashing.
- Fresh Windows release build and Android x86_64/ARM64 release native builds succeeded. Windows publish and Android debug signing/alignment succeeded. Independent SHA-256 checks showed packaged DLL and both .so files matched fresh engine builds.
- scripts/test_nested_batch_qa.py passed against the fresh release DLL: traversal, case aliases and file/directory conflicts rejected; nested encrypted batch including empty file matched independent SHA-256.
- Windows file picker/drop now rejects batches exceeding the selection cap rather than silently dropping files. Source compiled; UI regression not yet rerun.
- Fresh APK installed and launched on dedicated SendNear_API33. Send screen loaded, but engine-busy error appeared. Startup recovery source subsequently compiled and debug APK built; runtime retest remains pending.
- Existing earlier prototypes demonstrated encrypted TCP/QUIC and resume on emulator; do not treat them as proof of current application-wide resume, concurrency or transport switching.

## Not verified at this checkpoint
Latest complete Windows-to-Android and Android-to-Windows UI transfer, startup-recovery runtime, full folder picker/export, installer lifecycle for newest source, physical Wi-Fi performance, comparative benchmark, production signing, current CI run. Earlier candidate binaries were not published. No release artifacts or local debug keystore are included.

Tests generate synthetic fixtures only. Run the dedicated emulator separately from other workloads; no tests on a physical phone by default.
