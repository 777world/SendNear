# Verification

Internal development evidence, 2026-12-04. Results apply to the tested source and internal binaries; they do not certify a production release.

## Automated checks

| Check | Result |
| --- | --- |
| Locked Rust regression suite | 39 passed, 0 failed; one opt-in benchmark ignored |
| Host Rust Clippy, all targets, warnings denied | Passed |
| Windows and Android deterministic ETA | 21 cases each |
| Folder selection privacy | Windows 17, Android 14 cases |
| Atomic preference replacement | Fault injection and concurrent writes passed |
| Destination protection | Existing junction rejected; native directory rename protection passed |
| Authenticated offers | QR replay rejection, cancellation, bounded admission and recovery passed |
| Locked registry dependency scan | 156 versions; zero matching advisories at scan time |

Windows x64 build completed without warnings or errors. Android arm64 and x86_64 internal builds and APK signature checks passed; Java toolchain deprecation warnings remain. Signing was for internal testing, not production distribution.

## Physical transfer results

Synthetic incompressible payloads on a Windows PC and physical Android phone, using Wi-Fi 5 (200 Mbps negotiated link). Acceptance to visible saved-file completion includes verification and publication; it is not raw network throughput.

| Direction | Size | Completion | Effective rate | Independent SHA-256 |
| --- | ---: | ---: | ---: | --- |
| PC native engine to Android app | 1 GiB | 80.53 s | 12.72 MiB/s | Matched |
| PC native engine to Android app | 2 GiB | 155.05 s | 13.21 MiB/s | Matched |
| Android app to Windows app | 1 GiB | 68.53 s | 14.94 MiB/s | Matched |
| Android app to Windows app | 2 GiB | 131.32 s | 15.60 MiB/s | Matched |

Both round trips preserved the original bytes. Each transfer required authenticated consent. Reverse transfers used the native file picker and verified the recipient fingerprint. No connection reset was observed in these four trials; an earlier intermittent reset has not been conclusively root-caused. Local UI observation and wireless debugging contribute measurement overhead.

## Reproduce source checks

Run the commands in [BUILD.md](BUILD.md) and the Source checks workflow. Tests use isolated synthetic fixtures. Physical-device tests require explicit device authorization; do not run them automatically on personal devices.

## Open release gates

End-to-end destination confinement including final publication, crash/retry recovery, direct Android destination streaming, publication acknowledgement, storage and permission failures, broader physical-device and network matrix, accessibility, notification behavior, production signing, installer lifecycle and independent security review. Remote CI must pass for the corresponding revision before merge.

## Native interface and destination hardening

The subsequent internal revision passed 43 native regression tests and strict static analysis. The Windows publication tree and Android exact-length publication tests passed, as did 2,929 deterministic motion geometry samples. Both platform builds completed. Physical Android reception of a synthetic 1 GiB file took 77.73 seconds to verified publication; the sampled payload rate was 20.3 MiB/s. Windows received a separate 1 GiB synthetic file in 19.44 seconds in a PC-local test. Independent SHA-256 matched both. The Android progress card remained visible while navigating during reception. These are not matched benchmark conditions. Reverse transfer and recovery fault injection for this revision remain unverified. No production release is implied.
