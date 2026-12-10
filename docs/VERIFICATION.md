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

## Direct destination and interruption recovery

The single-flat-file Android automatic-destination path streams into a pending MediaStore descriptor after authenticated manifest validation. Synchronization and complete BLAKE3 readback precede publication; the sender acknowledgement follows the committed destination and history. Other supported destinations retain private verified staging. The conservative receive-space admission check remains in effect.

Two encrypted 128 MiB Android emulator transfers completed in 4.65 and 5.21 seconds with independent SHA-256 matches. The receiver logged that no staging copy was used. These are emulator smoke tests, not controlled throughput comparisons or physical-phone measurements.

An actual process interruption left a hidden allocation; recovery discarded that known incomplete test allocation. Separate instrumented process-death tests passed for full and truncated hidden files, same-URI publication of reverified bytes, and idempotent recovery. The isolated native journal experiment also passed a TCP disconnect and resume with a retained 2 MiB checkpoint and an independently verified complete 8 MiB file. Production app byte-offset resume is not yet integrated.

The host native suite and strict static analysis passed; the Android x86_64 and arm64 library targets also passed strict static analysis. A complete registry-version advisory scan found zero matching advisories across 156 locked versions at the time of the scan. This does not establish the absence of vulnerabilities. An independent reviewer and a broader runtime failure matrix remain required.

Internal builds are not production signed. Separate release candidate build and verification scripts are provided; no store-ready release, publisher credential, installer lifecycle certification or external distribution has been completed.

## V3.1–V3.2 cross-device evidence (2026-12-10)

Local development branch, not a published or signed production release.
V3.1 isolated Windows UI testing verified queue cancellation, received APK
selection, normal/narrow window navigation and an actual 48 MiB paired
checkpoint transfer paused and resumed from 12 MiB with matching SHA-256.

Physical Android QA used the explicit USB-connected device and separately
installed QA application, not an emulator. The neutral source tiles were
inspected on the real screen, a Files tap opened the native picker, and a
locally built 10.10 MB QA APK transferred from PC to the physical Android
app with independent on-device SHA-256 matching. The Received row opened
the explicit install-permission prompt and Android ManageExternalSources
activity. No unknown-source authorization was changed and no package
installation was confirmed. A Play Protect prompt was not acted upon.

The reverse direction was tested through Android's actual Text selection,
manual address connection, full fingerprint comparison and Send action.
An isolated Windows receiver explicitly matched the expected physical
phone identity and verified the exact 13-byte synthetic text payload.
The Android UI automation dump had an OEM idle-state failure; the physical
screens were inspected directly and the native transfer evidence was
verified instead. This test used the installed V3.1 QA build; V3.2 client
changes require further on-device runtime verification.

V3.2 cross-device route test passed both directions between isolated
Windows native processes, with stale endpoint and wrong-identity candidate
rejection, explicit consent and matching SHA-256 for three fixture files
per direction. Neither a second physical PC nor a second physical Android
phone was available. Android-to-Android remains protocol-supported but
not physically verified. Physical weak-link, multi-interface, Android
recovery, complete appearance/accessibility coverage and all release
certification gates remain open.

## V3.3 acceptance evidence (2026-12-10)

- Installed V3.2 Android QA package over the previous QA package using
  the same test-only signer and explicit physical USB serial. Production
  app and settings were not replaced. No emulator.
- PC-to-phone QA APK transfer passed with on-device SHA-256 verification;
  Send again from the actual received-history menu selected the APK.
  The duplicate device identity suffixes and manual address action were
  visible. Compared the complete recipient fingerprint, sent to the
  isolated PC receiver and verified the returned APK SHA-256 against the
  original. Native transfer history displayed both completed attempts.
- Inspected actual physical Android Send and Activity screens in light
  and dark appearance. This is focused visual and interaction coverage,
  not complete TalkBack, font-scaling or accessibility certification.
- Native Windows Transfer Center tests passed in light and dark with
  normal and narrow window size, queue removal, received APK forwarding
  and actual 48 MiB pause/resume from 12 MiB retained with SHA-256 match.
- Actual Windows UI two-recipient test passed: separate recipient cards,
  two explicit approvals, both independent SHA-256 checks and two
  persistent completed send attempts.
- Actual Windows UI mixed transfer test passed: separate confirmation,
  simultaneous send/receive through distinct isolated peers, both
  independent SHA-256 checks, verified inbox entry and lifecycle records.
  The new mixed receive intentionally retains files in the verified inbox.
- Reconnect fault injection passed: actual TCP reset, 8 MiB retained,
  approved alternate endpoint, identical hash. Wrong peer certificate
  rejected. Cancellation isolation for parallel and mixed modes passed.
- Release-gate unit tests passed (3). Windows production-mode executable
  and required resources rebuilt in dist/SendNear-local-v33-win-x64;
  packaged native SHA-256 matched the release engine. Android source
  unchanged since the V3.2 unsigned candidate / installed QA build.
- Installer lifecycle could not be repeated: NSIS 3.13 was not installed,
  two official SourceForge download attempts failed the published
  SHA-256 check and an alternate mirror returned HTTP 401. No unchecked
  compiler was extracted or run. The pinned archive checksum is
  ba63dffc4410ee89193e1cb5a41989991bd77c61068da17e3156d136b7b0b3d8
  (official project file listing). Production signing was not performed.
- Remaining gates: second physical PC/phone; Android native checkpoint
  storage and parallel UI; automatic new-address discovery during an
  interrupted transfer (approved Windows fallback routes are tested);
  complete accessibility, native APK installer authorization/confirmation,
  production signing and current installer lifecycle. No published release.

## V3.4 black appearance and Android sender evidence (2026-12-10)

- Windows native QA started with no appearance preference and verified
  default-black Live, Queue, Received, Send and narrow layout, plus actual
  48 MiB checkpoint pause/resume from 12 MiB with SHA-256 equality and
  queue cancellation. Inspected actual black Transfer Center screenshot.
- Existing physical Android V3.2 QA app set explicitly to Dark and Pure
  black via USB-controlled app settings; captured actual screen. This is
  appearance confirmation of the installed QA app, not new V3.4 runtime
  certification. No emulator or production app replacement.
- Rust workspace regression and strict Clippy passed; rebuilt optimized
  Windows engine. Windows checkpoint tests passed killed receiver,
  corrupted prefix/hardlink/replacement rejection, no-overwrite and
  no-replay. Explicit pause/resume in both directions and injected TCP
  reset with 8 MiB retained passed. Prior V3.3 engine compatibility passed
  both directions including nested and empty files.
- Initial Android cross-compilation found Windows-only retry/progress
  helper guards. Corrected those guards for Android sender use. ARM64 and
  x86-64 native targets rebuilt, Java compiled and unsigned V3.4 package
  verified against both current native library hashes.
- The combined QA signing/install operation was blocked by the tool;
  no V3.4 signed installation or physical recovery transfer was verified.
  Existing QA package remains V3.2. Android sender and private snapshot
  lifecycle need actual paired-PC pause/resume and fault testing.
- The Windows production-mode payload is dist/SendNear-local-v34-black-win-x64.
  Android unsigned candidate is apps/android-preview/build/release-candidate-v34.
  Production release gates and Android receive/concurrency remain open.

## V3.4 original dark correction (2026-12-10)

Restored the original tracked Android palette on both clients. Native
Windows default-theme QA passed with no saved appearance preference,
including 12 MiB retained checkpoint resume, exact SHA-256, queue removal,
received APK selection and narrow layout. Physical installed V3.2 QA app
was set to Dark with Pure black off; inspected Settings screenshot over
USB. Rebuilt unsigned V3.4 original-dark Android package and verified both
native libraries. No new signed Android installation, no emulator, no
publication. Earlier V3.4 recovery runtime limitations still apply.

## Approved SendNear branding integration (2026-12-10)

Baseline: dev/production-foundation, HEAD
de55ec29f2a457be518612d29b2647d7602653a5, existing uncommitted development
preserved. Owner-supplied ZIP SHA-256
5c536eb625aeece254f02594e82f92959b18f61eabf0b81563e24cb8bdbfbf70.
The supplied dry-run/apply/verify helper reported 31 verified assets and
zero differences after application. Original backup reported
C:/Users/AV/Desktop/SendNear-brand-backup-20261210T190003415688Z;
that external folder was not visible in this follow-up's Desktop listing.
The additional selective source backup is
tooling/brand-source-backup-20261210T191339727936Z.
Do not reset the checkout; restore only reviewed backup paths, and remove
new overlay paths only if still equal to the approved digest. Previous
published local binaries have not been overwritten.

Brand checks: prepare_brand_resources.py, build_windows_brand_icon.py
--compare-render, test_brand_guard.py, test_official_dark.py passed.
All 31 supplied assets match. Exact ICO contains ten resolutions
16/20/24/32/40/48/64/96/128/256; resvg comparison deviations 0.00098
to 0.02695, retained supplied ICO unchanged. Tampering with the manifest,
canonical SVG, ICO, Android header XML and derived notification is rejected.
Both Windows EXE embedded icon groups contain all ten exact decoded frames
(test_brand_executable.py). Actual running-window icon and Explorer-associated
icon captured; visually inspected. Windows header in default dark and light,
narrow layout, and light approval symbol inspected. Native DPI 96 (100%).
UI QA passed real 48 MiB checkpoint pause/resume with 8 MiB retained in
both themes, queue removal, APK reselection and actual mixed send/receive
with independent SHA-256. Nested and stale/wrong-identity route smoke
regressions passed. UI test copies target dist/SendNear-brand-uiqa-win-x64.
Evidence directories:
- verification/uiqa-d774fbdb5349466d9d0131a572ede48f
- verification/uiqa-51cced9e06654c77a27cea67c6329057
- verification/uiqa-f1e01bbb6de2443593098c5fbb5fc30d

Physical Android 2201116TG, API 33, 440 dpi, 1080x2400, font scale 1.0;
explicit USB serial only; no emulator. QA package com.sendnear.uiqa version
0.11.0-rc.1/code 12 was absent at preflight. Installed separate new QA APK
using existing QA-only signer, confirmed certificate match to prior signed
QA artifact, v2/v3 signature and alignment. No uninstall, data wipe,
new key or production signing. Both ABIs and resource table verified:
black launcher background, vectors, notification and all launcher density
fallbacks plus API 26 and 33 adaptive variants. Physically inspected fresh
dark header, dark approval symbol, light header, and OEM App info icon.
Actual encrypted PC-to-phone transfers returned independent SHA-256
bcabd6362de8741c1852320f3a3e1d4fb165d1306647d3838f873defd4c87a9d.
Original dark mode restored and sampled RGB(19,19,17). Evidence:
verification/brand-phone. Notification permission was denied on the QA app;
no system permission changed. System notification visual and optional themed
launcher/recents mask tests remain outstanding. Light approval capture
did not show a dialog; only dark approval visually certified on Android.

Builds (SHA-256):
- dist/SendNear-brand-win-x64/SendNear.exe
  dd0585e4441c326647f794762c0d530cba9f9272780428c458668864d78913b7
- packaged Windows engine
  717c8367dd245dbf731092735c762f3ebebbd6d8ada7c3965d859f5182e613f8
- apps/android-preview/build/release-candidate-brand/SendNear-ReleaseCandidate-unsigned.apk
  1762c07ac1fa1790f328b0d6bfd96443d57c7030743d32f5632a89078468ef24
- tooling/SendNear-UIQA-brand.apk (test-signed, installed on physical phone)
  5d2a0c69563fac9196dba33c8907ff1dc49a1c23b3b13fcfa966f2b057146f7a
- Android arm64 engine
  0819d853a78fb92b8ad226cebc6ef515542a52188f847c666c83d8f9e975ac1a
- Android x86-64 engine
  c8375ff79d38b667eee97f1848712197fa68a4e57072cca5e638b2e357230559

Installer source already points Icon, UninstallIcon, shortcut and
DisplayIcon to Assets/SendNear.ico. New payload guard verifies supplied
Windows asset hashes before packaging. No current verified makensis 3.13
available; cached archive hashes 30a3ff5771e9413e84c560eff88d58407ef3bc25bd2a1c00bbf6181b5230a505
and 760f805ec4432626639fe46af58eba36c621a899dee0945f8f019999f23f8ece
do not match the official pin. No installer/uninstaller built or run.
Taskbar/Alt+Tab/tray/shortcut visual checks and Windows 125/150/200% scale
matrix remain outstanding; actual window and Explorer icons verified.
No public release, push, changes to production credentials or release
certification. Existing Java obsolete-source and QA-only C# unused-field
warnings remain. Source hash guards, Python compilation and git diff check
were run locally, not remote CI.

## Approved Android header refinement (2026-12-10)

Applied owner-selected compact header: 164dp maximum logo container, 60dp
header, 48dp touch target, equal side slots, one-pixel inset separator and
layout-aware width limit. Original vector art and palette unchanged.
Rebuilt both production unsigned and QA APKs, verified both ABI hashes,
QA signature continuity and alignment. Installed QA update successfully
on physical USB device only. Captured Send, Receive and About screens in
verification/header-phone. Visible white lockup bounds center at x=538 on
1080px display (2px optical offset from source artwork); both tabs match.
Background RGB(19,19,17). Tapping header opened the final centered About
panel with compact privacy copy. The first navigation capture was rejected
because the QA app was not foreground; relaunched the QA app and repeated
successfully. No full transfer regression or light/narrow layout runtime
matrix in this focused pass. No Windows source changes or release signing.
All approved brand and tamper rejection tests passed. Backup:
tooling/header-backup-20261210T194517214364Z.java.

## V3.5 engineering pass (2026-12-10)
- Android private checkpoint receiving, pause/resume command routing, and
  two-recipient single-file sending implemented. Both native ABIs compiled;
  non-debuggable unsigned production candidate built with approved branding.
  These new Android runtime paths are not certified. The USB phone rejected
  installation of the isolated recovery QA package with
  INSTALL_FAILED_USER_RESTRICTED (Install canceled by user).
  Existing Android application and data were not replaced; no emulator used.
- Native Windows workspace tests, strict Clippy, release build and isolated
  checkpoint interruption/corruption/replay, pause/resume, TCP-reset recovery,
  same-PC two-endpoint route checks, overlapping send, mixed send/receive and
  independent cancellation passed. Reconnect retained 8 MiB with exact digest.
- Verified NSIS 3.13 archive (SHA-256
  ba63dffc4410ee89193e1cb5a41989991bd77c61068da17e3156d136b7b0b3d8).
  Compiler obtained from byte-identical mirror; official digest matched.
  Actual isolated QA installer installed 538 owned files. Uninstall removed
  those files and registration, preserved an unrelated sentinel, and exited
  automatically in 3.182 seconds. Confirmation close did not uninstall.
  Silent uninstall also passed. No production signing/install performed.
- Initial UI test paused at zero bytes before a durable checkpoint; corrected
  test now waits for actual progress. Re-run passed 48 MiB transfer pause and
  resume with 8 MiB retained and identical SHA-256, queue cancellation, history,
  APK re-selection (no execution), and narrow-window accessible tabs.
  Actual Send and Receive screenshots reviewed. Recovery wording now describes
  compatible paired Windows and Android single-file transfers; folder recovery
  remains Windows-only. Official branding and charcoal palette unchanged.
- All approved asset and tamper rejection tests passed. Executable icon test
  verified all ten exact frames. Release gate unit tests passed.
- Actual multiple-device interoperability remains unverified: same-PC
  isolated identities are a substitute for protocol regression, not a second
  physical PC. Android-to-Android testing is outstanding. Actual Windows
  high-DPI scale matrix, automatic network rediscovery, physical Android
  recovery/concurrent-send tests, and production signing remain pending.
