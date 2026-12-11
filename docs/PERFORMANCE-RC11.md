# RC11 internal batch-performance evidence

Status: candidate only, not a published release.

## Measured physical comparison

100 files of 1 MiB each, identical contents, Windows native engine/LocalSend CLI to the same physical Android 13 receiver. Each trial used fresh synthetic names. Independent SHA-256 comparison after publication succeeded for all 400 files.

| App | Trial 1 (s) | Trial 2 (s) | Mean (s) |
| --- | ---: | ---: | ---: |
| SendNear 0.12.0-rc.11 | 9.440 | 8.963 | 9.202 |
| LocalSend 1.19.0 | 10.692 | 11.249 | 10.970 |

Observed mean completion reduction: 16.12%. This is not a controlled throughput estimate: SendNear starts timing after offer preparation; LocalSend starts at CLI invocation and includes discovery. Both include manual acceptance. The endpoint is successful native/CLI completion and all expected destination filenames observed through ADB, with independent checksums afterward. Discovery, acceptance and preparation must be measured separately for a definitive comparison. Two sequential trials per app are insufficient to establish general superiority.

## Architecture

- Domain: bounded file window and Android allocation policy in crates/domain/src/resources.rs.
- Application orchestration: app_session.rs, with four-file sender windows, ordered verified ACKs and bounded read-ahead.
- Storage infrastructure: verified_small_file.rs, descriptor-owned durable write and full readback; Android DirectReceive and DirectBatchReceive, four-file allocation, eight-file publication, 16 pending record ceiling.
- Android ledger: DirectJournal.java, SQLite transactions with FULL synchronous policy, parameterized queries, migration marker, indexed keys and direct-history visibility flags.
- Presentation: SharedInbox.java combines direct and legacy history. The original preferences remain as migration input; direct updates use SQLite only.

## Release gates

Native regression and Clippy checks passed, both Android ABIs compiled, signed candidate tested on physical hardware. Full migration reconciliation, interruption during allocation/publication, storage-full handling, database corruption, mixed destinations, concurrent sessions, cancellation and downgrade semantics still require dedicated validation. A downgraded app may not display records written only to the new ledger; do not treat the old preferences as an up-to-date backup. Existing emulator-only fault tests are not modified to target a physical device.

Windows native build and installer lifecycle are distinct gates. No release promotion or GitHub publication is authorized by this evidence.
