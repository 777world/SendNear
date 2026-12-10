# SendNear architecture modernization

## Scope and compatibility

This describes the incremental refactoring of the shared engine, based on the
v1 transport and the existing native Windows and Android applications.
No application IDs, TLS ALPN identifiers, framing, progress ABI values,
consent policy or transfer limits are changed. Valid v1 manifests remain
interoperable; invalid or ambiguous manifests are rejected more strictly.

## Current source layout

```text
experiments/transfer-bench/
  Cargo.toml
  crates/
    domain/src/
      lib.rs
      manifest.rs          # path, count, size and digest-bearing entities
      progress.rs          # independent progress values and stable phases
      transfer.rs          # durable attempt state transitions
    application/src/lib.rs # injected transfer orchestration and store interface
  src/
    application/
      commands.rs          # typed local command validation
      service.rs           # native application composition
    infrastructure/
      transfer_store.rs    # SQLite lifecycle adapter
    config.rs              # bounded process configuration
    protocol/
      mod.rs
      manifest.rs          # bounded v1 JSON serialization and framing
    app_session.rs         # legacy session orchestration and dispatch
    offer.rs               # consent and offer orchestration
    control.rs             # authenticated control plane
    presence.rs            # presence and discovery lifecycle
    discovery.rs           # local network discovery
    disk.rs                # streaming and verification adapter
    owned_stage.rs         # staged file publication adapter
    android_destination.rs # Android publication integration
    progress.rs            # legacy synchronized progress and cancellation
    windows_bridge.rs      # Windows FFI entry
    android_bridge.rs      # Android JNI entry
    journal.rs             # SQLite checkpoint experiment
    resume.rs              # byte-offset resume experiment
    route.rs               # authenticated route experiment
    file_peer.rs           # experimental file transport
    peer.rs                # experimental peer entry
    lib.rs                 # engine module composition and bench harness
    main.rs                # CLI entry
apps/
  windows-preview/         # WinUI, C# presentation and EngineClient.cs
  android-preview/         # Java presentation, service and EngineClient.java
  android-qa/              # Android test harness
scripts/                   # builds, packaging and regression tests
docs/                      # architecture, verification and release records
```

## Dependency direction

- Domain depends only on the Rust standard library.
- The protocol adapter depends on the domain, Serde, BLAKE3 and Tokio I/O.
- The existing session and offer services depend on domain validation and
  the protocol adapter. Filesystem and networking remain outside the domain.
- Native bridges continue to expose the existing request and progress ABI.

## Manifest lifecycle

1. Sender validates the selected relative names and count before hashing.
2. File metadata is checked against the shared size policy; each source is
   hashed using the existing streaming integrity adapter.
3. The typed Manifest validates the complete file set and aggregate size.
4. The protocol adapter writes the existing four-byte big-endian length
   followed by the JSON array of name, size and hash entries.
5. Receiver bounds the frame at 32 KiB before allocating and deserializes
   directly into typed entries; duplicate fields, unknown fields, invalid
   types, invalid digests and domain violations fail closed.
6. Existing authenticated consent/count/byte checks, storage preflight,
   destination confinement, readback and acknowledgements remain in force.

The existing 32-file and 64 GiB limits are deliberately retained. Increasing
limits requires paginated manifests, resource budgets and queue scheduling,
not a constant-only change.

## Progress lifecycle

Progress values are independent, testable domain objects. The current
synchronization adapter still owns a single process-local instance and the
existing cancellation guard. Snapshot layout is unchanged:
`[phase, completed bytes, expected bytes]`.

| Code | Phase |
| --- | --- |
| 0 | Idle |
| 1 | Awaiting consent |
| 2 | Preparing and authenticating |
| 3 | Transferring |
| 4 | Finalizing |
| 5 | Verifying a file |

Verification counts are independent of aggregate payload counts. Transitions
remain compatible with the existing per-file cycle, and counters saturate
at their expected total. An inactive snapshot ignores progress events.

## Verification and migration boundaries

The domain and protocol unit tests run through the existing locked Cargo
regression suite. The native integration tests continue to verify encrypted
nested batches, independent file checksums, and destination junction
rejection. Windows and Android builds must be rebuilt with the same engine
revision, then their packaged native library hashes checked.

The workspace now has three members and one lockfile. The domain and application
crates do not depend on the native engine, Serde, SQLite or the network. The
engine composes the transfer service with a SQLite implementation and the
existing transport. Local FFI/JNI requests are parsed against 24 typed command
variants before dispatch. The original validated JSON remains available to the
legacy dispatcher to preserve exact offer equality and v1 compatibility.

## Persistent attempt lifecycle

Each actual send or receive begins a durable attempt before network execution.
The injected service transitions running attempts to completed, failed or
cancelled. The SQLite adapter holds an exclusive connection lock across the
attempt, uses transactions and parameterized statements, and bounds retention
to 1,000 rows. On the next attempt, an abandoned running record is marked
interrupted only after acquiring the exclusive database lock. Interrupted and
failed are operation outcomes, not proof that no files were published. A
completed transfer whose final journal write fails returns a warning rather
than encouraging an unsafe retry. This records attempt metadata only; it does
not persist file paths, credentials, or partial file checkpoints.

## Configuration and presentation

The native engine validates optional SENDNEAR_WORKER_THREADS (1–8, default 2)
and SENDNEAR_LEGACY_TIMEOUT_SECONDS (30–3600, default 180) at request entry.
The default control port and boundary sizes are centralized. Existing local
port preferences remain authoritative. The .env.example is documentation;
there is no dotenv loader and no required cloud configuration. The Windows
and Android EngineClient adapters isolate request/response handling and native
invocation; Android also owns per-request multicast lock cleanup.

## Remaining migration boundaries

The complete UI controllers, legacy dispatcher internals, transport, identity
storage and progress synchronization are not yet fully decomposed. The engine
still permits one active transfer per process. Persistent queues, byte-level
resume, full service injection, protocol negotiation beyond v1, OS-backed
identity keys and comprehensive fault-injection remain future work.

## Reproduce native v1 interoperability

Keep a previously verified Windows engine DLL outside the active build output.
After rebuilding the current engine, run from the repository root:

```powershell
python scripts/test_manifest_compatibility.py --old dist/SendNear-local-foundation-win-x64/sendnear_engine.dll --new dist/SendNear-local-architecture-win-x64/sendnear_engine.dll
```

This exercises the real C ABI, mutual TLS, nested names, empty files and
independent SHA-256 in both directions using isolated loopback workers.
It is not a physical-device or published-release compatibility certification.

## Previous refactor verification record (2026-12-10)

- 52 Rust tests passed, one optional benchmark ignored; strict host Clippy passed.
- The 156-version OSV inventory returned zero known matching advisories.
- Optimized Windows engine and WinUI application builds passed; the packaged
  DLL matched the freshly compiled engine SHA-256.
- Android ARM64 and x86-64 engine builds and unsigned, non-debuggable APK
  packaging passed. Both embedded native library hashes matched the build outputs.
- Encrypted nested transfers, Windows junction rejection and two-way native
  interoperability against the prior local foundation DLL passed.
- Android compiler warnings for Java 8 compatibility and deprecated APIs remain.
  No physical-device runtime, signing, installation or release publication was done.

## Transfer Engine V2 identity and control

Each new local attempt is assigned a cryptographically random 128-bit ID,
represented as 32 lowercase hexadecimal characters. IDs identify attempts,
not peer identities, consent tokens, or authorization to access files.
The active lease binds the ID to a canonical app root and direction. For
outgoing offers it also binds the authenticated remote fingerprint and session.
A stale local cancellation or remote decline cannot cancel a different lease.
The old numeric progress ABI and legacy cancellation export remain available
for older clients; the current Windows and Android screens capture the active
ID and submit the scoped cancellation command.

Local commands (existing request/response envelope):

- `{"op":"transfer_active"}` returns `data.transfer` (null when idle or owned
  by another root); otherwise ID, direction, phase, byte counts and cancellation
  flags. This bypasses the serialized request lease and works during a transfer.
- `{"op":"transfer_cancel","id":"<32 lowercase hex characters>"}` requests
  cancellation only for the matching active ID and root. A false result means
  no matching cancellable attempt; it is not permission to cancel a different one.
- `{"op":"transfer_history","limit":50}` is an idle-only read with limits
  1–100. It returns attempt metadata newest first and does not create a missing
  database. The existing exclusive database writer prevents a live reader
  from observing an uncommitted state. A pre-migration journal requires a new
  transfer before this query can return IDs.

The SQLite migration assigns IDs to existing rows in an exclusive transaction,
adds a unique index and records the schema version. A legacy insert trigger
assigns IDs when an older local client omits the new column. A successful
operation includes `transfer_id` in its response. History may contain an
abandoned running record until the next transfer acquires exclusive ownership
and marks it interrupted. An interrupted record is not evidence that data was
never published.

Verification command: `python scripts/test_transfer_v2_qa.py` after building
the release engine. The test uses synthetic identities, local temporary roots
and loopback sockets. It covers migration, stable identities, rollback-style
inserts, scoped cancellation and history bounds. CI includes this test and the
native application lifecycle QA.

This remains a one-active-transfer implementation. The global progress ABI,
serialized bridge, Android destination ownership and SQLite writer lease must
be redesigned before enabling concurrency. Queue scheduling, authenticated
byte checkpoints, reconnect negotiation and pause/resume remain unimplemented.
No wire-format change or automatic retry is introduced.

## V2.2 persistent queue

The dedicated `transfer-queue-v1.sqlite3` stores at most 32 queued or running
jobs plus bounded terminal metadata (up to 160 total rows; admission prunes
old terminal rows). Job IDs are random and become the actual attempt IDs.
The queue stores a BLAKE3 digest of a typed outgoing offer selection, including
the recipient certificate and paths, not the raw inputs. A digest is not an
encryption or secrecy guarantee. File contents are not snapshotted: the local
caller must reconfirm the files at dispatch; existing source checks and
streaming integrity verification still apply.

Local native commands:

- `queue_enqueue` with `request_json` (a JSON string containing a validated
  `offer_send` command) returns `id` and `state`. Only certificate-bound
  offers with absolute local paths and no transient file descriptors qualify.
- `queue_list` returns jobs in FIFO order and capacity. Missing database is
  an empty queue. `queue_cancel` with `id` cancels a waiting job only.
- `queue_run` with `id` and fresh `request_json` explicitly dispatches the
  oldest queued selection; the recipient and selection must match. The
  caller can refresh the session and address. Existing recipient consent,
  TLS authentication, local-subnet policy and file integrity remain mandatory.
- `queue_recover` takes the exclusive existing lifecycle lease and reconciles
  abandoned running jobs using their attempt records. Missing or running
  attempts become interrupted. Known terminal outcomes are retained. No replay.
- Running jobs use the existing `transfer_cancel` command and matching ID.

Queue mutations use short SQLite transactions and bounded admission. A live
transfer keeps the lifecycle writer lease; the queue is a separate database
so waiting jobs can be added or cancelled while a transfer is active. A crash
between the two database commits is reconciled explicitly. These databases
are not a single atomic transaction, and interrupted never proves publication
failed. No credentials, raw paths or file descriptors are persisted by the
queue. Existing direct operations remain independent of queue ordering.

Verify with `python scripts/test_transfer_queue_qa.py`; optional `--live`
adds a synthetic receiver on a locally attached private address and exercises
actual authenticated consent and publication. CI runs the portable subset.

This is an explicit-dispatch, single-worker intent scheduler, not an automatic
background queue runner or a concurrent transfer engine. Native queue UI,
Android persistent URI permission handling, persistent source snapshots,
per-peer admission, byte-level resume and automatic reconnect remain separate
work. No wire-format or public release change is introduced.

## V2.3 bounded parallel sends

The opt-in Windows native command `parallel_send` accepts exactly two
`requests` strings, each a fresh typed `offer_send` JSON request with
`direct:true`, durable absolute file paths and distinct authenticated
recipient certificates and session IDs. The aggregate command remains
bounded by the existing 32 KiB request limit. Invalid admission is rejected
before any transfer. Android rejects this command for now.

Both attempts are admitted under the existing exclusive app request gate
and lifecycle database writer lease. Their IDs are inserted atomically
before execution. Two scoped asynchronous futures share the existing runtime;
each owns its own progress and cancellation state. Neither future spawns a
detached transfer worker. The journal finalizes each result separately, and
the returned `data.transfers` array contains each ID, terminal state and
data or error (plus a warning on persistence failure). A crash leaves
running records for the existing interrupted-attempt recovery. A successful
send still requires the peer's explicit consent or existing approved receive
policy, authenticated TLS and exact file digest acknowledgement.

`transfer_active_list` reports active attempts for the supplied canonical
app root, including session, peer fingerprint, phase, byte counts and
cancelability. `transfer_cancel` targets an exact ID/root. The legacy
single-transfer progress and cancellation exports do not report or control
parallel jobs, even if only one remains. Remote decline remains bound to
the outgoing certificate and session. The local outgoing offer mailbox
allows two distinct recipients, one pending offer per recipient; incoming
admission limits are unchanged.

Run `python scripts/test_parallel_transfer_qa.py --portable` for portable
Windows native admission and failure checks. On an authorized development PC
`python scripts/test_parallel_transfer_qa.py` exercises separate synthetic
receivers on an attached private address, actual consent, independent
progress, cancellation and file integrity. CI runs only the portable subset.

This is a bounded multi-recipient send operation, not general concurrent
send/receive or automatic queue dispatch. The existing Windows and Android
UI flows continue to use their single-transfer commands. Android destination
callbacks, shared storage publication, simultaneous send/receive, per-peer
queue workers, adaptive bandwidth scheduling and physical-device performance
remain separate work. No protocol or public release version is changed.

## V2.4 mixed-direction transfers

Windows native command `parallel_exchange` accepts exactly two JSON request
strings, an outgoing direct `offer_send` followed by a manual `offer_accept`
for an authenticated pending direct connect-mode offer from a distinct peer.
The incoming offer must match the local mailbox entry exactly and is claimed
again at transport approval. Quick receive, QR automatic approval and custom
receive directories are excluded from this mixed path. The app's default
inbox uses the existing pinned directory and exclusive staging protections.

The scheduler records each direction and attempt ID in one admission
transaction. Both sessions own separate scoped progress and cancellation
state, while sharing the existing exclusive lifecycle database writer.
Incoming publication is sealed against cancellation before the first file
becomes visible. Once sealed, the incoming batch cannot be cancelled through
the transfer cancellation API; remaining transport and disk errors still
fail normally. This avoids reporting cancellation after known publication,
but does not provide an atomic all-or-nothing multi-file receive. Previously
published verified files can remain following subsequent errors.

Run `python scripts/test_parallel_exchange_qa.py --portable` for local
admission checks or omit `--portable` for isolated synthetic LAN peers,
actual encrypted exchange, independent cancellation and file integrity.
No native UI changes or protocol changes are made in this increment. Android
continues to reject parallel commands pending callback ownership redesign.
The operation is explicit and limited to two concurrent sessions; automatic
queue dispatch, arbitrary concurrent receives and durable byte resume remain
future work.

## V2.5 persistent byte-level checkpoints

The Windows-only native `checkpoint_plan` command takes a locally selected
absolute `path` and valid flat file `name`. It returns `recovery_id`, `name`,
`size` and BLAKE3 `hash`. The same descriptor must be explicitly supplied to
both endpoints. `checkpoint_receive` takes that descriptor and an IPv4
`address` (listener); `checkpoint_send` takes the descriptor, address and
locally selected source `path` (connector). Both must already be mutually
paired. Each attempt has its own ordinary lifecycle ID. A recovery ID is
not a peer credential or authorization to publish files.

The distinct TLS ALPN `sendnear-checkpoint/1` cannot silently downgrade to
legacy file exchange. Both peers validate the exact descriptor and pinned
certificate. The receiver binds retained state to its own and the sender's
certificate digests, descriptor and actual Windows file identity. The
receiver's exclusive handles reject reparse points and multiple hard links;
parent directory handles remain pinned. The app-selected destination is
`received/<recovery_id>/<name>`; no network-controlled path is accepted.

Retained data lives in `checkpoint-v1/<recovery_id>/payload.partial` and
`checkpoint.bin`. The latter contains two fixed 112-byte records with a
binding digest, offset, prefix digest and checksum. A record is committed
only after the corresponding payload chunk has been synchronized. The
highest valid record is reopened; a corrupted newest slot may fall back to
the previous valid record. This detects torn records, not every possible
power-loss/storage failure. If both slots are unusable, fail closed.
Offsets are multiples of 4 MiB or the complete file length. Both sides
rehash the retained prefix before the receiver truncates uncommitted tail
bytes. The sender holds a non-writable shared-read source handle throughout,
checks its digest, and sends only the remaining chunks. The receiver verifies
every chunk, the final whole-file digest, and a complete readback from the
same staging handle before sealing cancellation and publishing with the
existing no-overwrite Windows handle rename. Only then does it ACK the hash.
Success returns `resumed_bytes` and `transmitted_bytes` on each endpoint.

Maximum file size remains 64 GiB; 16 receiver storage slots bound the number
of retained jobs. The receiver checks free space. Completed journals are
retained as tombstones; incomplete or ambiguous storage is not automatically
deleted. Review retained local data explicitly before reclaiming space.
A completed destination rejects another dispatch of the same descriptor.
If publication happened but its ACK was lost, the sender may report failure;
inspect the destination instead of replaying the transfer. No automatic
retry or transport reconnect is introduced.

`python scripts/test_checkpoint_qa.py` exercises actual loopback TLS, wrong
peer/descriptor rejection, abrupt receiver process exit after a durable
checkpoint, corrupt retained prefix, hard-link alias and changed file ID,
truncation of an uncommitted tail, exact resumed offset and independent
SHA-256, existing-destination rejection and empty files. CI runs this test
on Windows; the Rust tests additionally cover record validation and previous
slot recovery. No new external dependencies are required.

The capability is a manually re-dispatched, single-file, Windows-only
checkpoint API, not integrated into nearby offer/queue/concurrent operations
or the visual UI. Android persistent document handles, explicit pause state,
automatic reconnect, multi-file resume, recovery listing/discard controls,
retention cleanup and matched physical-device throughput remain outstanding.

## V2.6 explicit pause and resume

`transfer_pause` takes the active attempt ID (not the recovery ID). Only
Windows checkpoint transfers can accept it; wrong-root, stale, ordinary
transfer and already sealed attempts reject it. `transfer_active` and
`transfer_active_list` now expose `recovery_id`, `pause_requested` and
`can_pause`. An accepted pause requests interruption, not a synchronous
confirmation that the transport has stopped. The local attempt returns
`Transfer paused` and a durable paused state when persistence succeeds.
The remote endpoint observes a failed/interrupted connection, not a new
wire-level pause signal. Bytes after the last synced ledger record may be
retransmitted. The sender seals before the final chunk (or before accepting
a full retained offset); the receiver seals before publication. This limits
late-pause ambiguity but does not resolve a lost acknowledgement.

The existing lifecycle database schema version stays at 1. An additional
`checkpoint_attempt` table links attempts to recovery IDs and records the
paused flag. A paused attempt is persisted atomically as an interrupted
base row plus pause metadata; newer history queries expose `paused`, older
clients see `interrupted`. Ordinary history entries have null recovery IDs.
Completed resumes create new attempt IDs linked to the same recovery ID;
paused attempts are terminal records and never reopened. The old queue
schema cannot contain a paused checkpoint transfer.

`checkpoint_status` takes recovery ID, file name, size and BLAKE3 hash. It
requires existing retained files, pins existing ancestor directories and
opens the payload and ledger exclusively. It revalidates the retained prefix
against the bound ledger and returns verified, remaining and total bytes.
It does not create missing folders, truncate data or alter the ledger. This
is a potentially expensive full prefix read, not a live progress poll.
`checkpoint_resume_receive` takes the same approved descriptor and a fresh
listener address, and refuses to initialize absent retained storage. The
sender reuses `checkpoint_send` with the original descriptor and local source
path. Both sides must explicitly reconnect, and the source must still match.

Run `python scripts/test_pause_resume_qa.py` for actual TLS sender/receiver
pause, persistent history, wrong-root and stale-ID rejection, resume-only
admission, retained-prefix status and exact SHA-256 after resuming. CI runs
this test. No new wire format or dependency is introduced. The Windows and
Android UI are unchanged. Android pause/resume, automatic reconnect, remote
pause notification, recovery listing/discard, multi-file resume and physical
network/power-loss testing remain outstanding.

## V2.7 bounded automatic network recovery

The Windows checkpoint commands accept optional `reconnect_attempts` (0–3,
default 0). `checkpoint_send` additionally accepts `fallback_addresses`,
up to three distinct local IPv4 endpoints, only with nonzero retry budget.
All routes must pass the existing local subnet and port policy; the sender
cycles through the explicitly supplied endpoints and rechecks local routing
before each attempt. Addresses are never accepted from a remote peer. The
receiver retains its originally bound listener. Initial receive authorization
can wait within the overall deadline; after an interrupted connection, each
new accept has a 30-second timeout. Each network operation has a 30-second
deadline, even without retries; the whole request (including source preparation)
is capped at one hour. Backoff is 250, 500, then 1000 ms. Exhaustion returns an
error; no persistent background job or unbounded retry loop is created.

Only explicitly classified transport I/O failures can be retried. TLS protocol
and certificate failures, manifest/prefix errors, storage errors and local
pause/cancel are not retries. Network failures after the sender's final-chunk
seal or receiver's publication seal are not retried. The previous lost-ACK
ambiguity is therefore preserved rather than silently re-sending published
files. Network EOF cannot distinguish a remote deliberate stop from a broken
connection, so an opted-in peer may continue its bounded wait/retry even if
the other peer paused. Local pause/cancel stops that local operation.

Retries retain the same lifecycle attempt and approved recovery descriptor.
The sender holds the original read-only file handle across reconnects. Each
connection reauthenticates the exact certificate using the same checkpoint
ALPN, verifies the descriptor and revalidates the durable retained prefix.
Progress resets to the newly negotiated offset instead of accumulating bytes
across failed attempts. Active snapshots expose `reconnects` and `reconnecting`;
success returns the reconnect count and last connection's resumed/transmitted
bytes (not total network bytes across failed attempts). Receiver/sender retry
counts may differ. No wire-format changes or external dependencies added.

`python scripts/test_reconnect_qa.py` uses isolated loopback sockets, a TCP
relay that resets both legs after part of the encrypted stream, and an explicitly
approved fallback endpoint. Tests confirm bounded unreachable-route failures,
wrong peer rejection, same-invocation recovery and independent SHA-256. CI runs
this test. Physical Wi-Fi disconnects, automatic address discovery/rebinding,
Android, multi-file retry, remote pause signaling and UI remain outstanding.

## V2.8 durable per-file retry

Windows native `batch_create` registers `direction` (send/receive) and a
list of checkpoint plan objects (`recovery_id`, `name`, `size`, `hash`).
The returned batch ID is local; each endpoint registers its own batch with
the same agreed file descriptors. Registration rejects duplicate recovery
IDs and case-colliding file names and enforces the existing 64 GiB aggregate
limit. Limits are 16 batches per app root, 16 flat files per batch, and four
explicit dispatch attempts per file. The existing 16 receiver checkpoint
storage slots still apply across batches, including completed tombstones.
There is no automatic deletion or reclaim operation. The batch stores local
file names, lengths, descriptor digests and the paired certificate binding,
not source paths, private keys or file handles.

`batch_file_run` takes `id` (local batch ID) and `request_json` (a typed
checkpoint_send, checkpoint_receive or checkpoint_resume_receive request).
The descriptor, direction and pairing must match registration. Eligible
states are pending, failed and paused with remaining attempt budget. A
registered recovery ID cannot be sent through the standalone checkpoint
commands in the current engine. Admission and outcome are in the same
SQLite transaction as the ordinary lifecycle attempt. The transport still
uses the existing authenticated checkpoint protocol; no batch wire format
is introduced. Reconnects inside a dispatch use their separate bounded
retry policy and do not consume additional explicit dispatch attempts.

`batch_status` is an idle read-only query returning per-file state, attempt
count, last attempt ID, size/name and coarse failure category; detailed
errors are returned by the attempted operation, not stored. `batch_recover`
acquires the exclusive lifecycle writer and marks abandoned running files
interrupted with publication_unknown. Interrupted and cancelled states are
not eligible for redispatch in this version; manual review is required and
no rearm command exists yet. Failed states can be explicitly retried, but
may also have ambiguous publication if an ACK was lost. The receiver still
refuses an existing destination, so blindly replaying a failed result is
not recommended. Completed states cannot be redispatched. Each successful
file is published to its own recovery-ID directory; no atomic multi-file
folder publication or automatic selection/dispatch is provided.

The database schema remains version 1 with additive checkpoint_batch and
checkpoint_batch_file tables. Older binaries do not enforce these new batch
rules, so do not dispatch registered recovery IDs through an older binary.
Use the same version on both endpoints for batch management. The new QA
`python scripts/test_batch_retry_qa.py` verifies real encrypted sends,
a TCP reset during a second file, retained-offset retry, preserved completed
file, exact independent SHA-256, retry exhaustion, pairing/descriptor binding,
standalone bypass rejection and process termination followed by explicit
recovery. CI runs the Windows test. Android and the visual UI do not yet
support this feature. Large folder manifests, retention cleanup, detailed
error taxonomy, explicit reconciliation of ambiguous publication, automatic
batch dispatch and physical-device verification remain outstanding.

## V2.9 large folder exchange

The Windows native `folder_plan` command takes a local absolute directory
`path` and returns a random `folder_id`, entry count, file/directory counts,
aggregate bytes and BLAKE3 manifest digest. Both peers explicitly approve
that descriptor: `folder_send` takes folder_id, entries, bytes, hash,
address and local path; `folder_receive` takes the same descriptor and
listener address, plus optional `resume:true`. This is a separate mutually
pinned TLS 1.3 ALPN `sendnear-folder/1` with no change to legacy or checkpoint
wire formats. Neither peer supplies an arbitrary local destination path.

The manifest uses sorted binary records in pages of at most 32 entries.
There are at most 4096 combined directory/file entries, 64 GiB aggregate,
512 UTF-8 bytes per relative path and 16 path components. V1 conservatively
accepts ASCII names without tilde; Windows Unicode case equivalence and
short-name aliases require further work. A declared parent directory must
precede each child. The entire bounded manifest is validated before any
receive tree is created, including cross-page collisions, directory/file
conflicts, path traversal, approved counts and digest. Memory is bounded by
the manifest ceiling, not by a constant number of pages: both peers retain
the complete manifest in memory. File streaming uses existing adaptive
bounded buffers and BLAKE3 verification. Source directory handles are pinned
while enumerating or opening a file, and source reparse points are refused.
The source is rescanned before dispatch; it is not an immutable snapshot.

The receive destination is `received-folders/<folder_id>/tree`, with a sibling
`work` directory for staging and a fixed 32-byte manifest marker bound to
both paired certificates, ID and manifest digest. Directory ancestors and
marker are held while receiving. File publication uses the existing exclusive
stage and no-overwrite handle rename; a full readback verifies each file.
Empty directories are explicitly created. An interrupted transfer retains
already verified files. On explicit resume, the receiver rehashes existing
files before requesting that the sender skip their payloads; a changed file
is rejected rather than overwritten. The receiver scans and hashes the
entire resulting tree before acknowledging final completion, including empty
directories and unexpected extra entries. Progress snapshots expose
folder_entries_completed and folder_entries_total, independent of byte counts.
The success response includes skipped_files and transmitted_bytes.

The receive root holds at most 16 folder sessions; at most 16 orphan staging
files can accumulate in a session after crashes. No automatic cleanup or
reclaim is introduced. Resume checks free space against the full approved
size conservatively. Files publish individually, not atomically as a tree;
interrupted folders remain partial. Explicit restart is at file boundaries:
partial bytes of an unfinished file are not resumed by this protocol. Local
concurrent file mutation between verification and final acknowledgement is
not fully prevented. No automatic network retry, Android or visual UI
integration for the folder protocol in this increment. Existing small batch
and single-file checkpoint paths remain available. `test_large_folder_qa.py`
exercises the large manifest, real TLS, process interruption, exact resumed
file skipping, corruption rejection, empty directories and no-overwrite.

## V3.0 adaptive stream resources

The dependency-free domain StreamPolicy controls the shared disk streaming
pipeline used by ordinary and folder transfers. Single sessions retain the
existing file-size-based 1 MiB maximum per buffer; two-session admissions
cap each at 512 KiB per buffer for their full lifetime. This bounds explicit
payload buffer storage at 2 MiB across both active jobs, not total process
memory. Two buffers remain allocated at their initial ceiling for large
files, with only the effective block length changing at runtime. Files
fitting one buffer allocate no read-ahead buffer. Hash preparation sizes
the allocation to the file, and the receive path reuses its first buffer
for independent readback after dropping the second. All previous sync,
length, digest and no-overwrite publication checks remain.

Three consecutive full pipeline iterations taking at least 24 ms halve
the effective block length (down to 64 KiB or the file-size ceiling);
eight at most 4 ms double it (up to its original ceiling). Partial samples
do not affect the controller. Intermediate samples reset the streaks.
The next read-ahead block may already be in progress when the policy
changes. Parallel sessions cooperatively yield between blocks; Tokio
still supplies the actual scheduling. This is a latency heuristic, not
a measured link-speed or CPU-load estimator, and does not promise equal
throughput.

Optional process configuration SENDNEAR_STREAM_KIB_PER_SECOND defaults to
zero (unlimited); other accepted values are 64..1048576 KiB/s. It paces
outgoing payload blocks before writes, excluding TLS/framing traffic.
A two-session admission reserves half for each potential sender, even
if one is a receiver, waiting or has finished; unused capacity is not
redistributed. The per-attempt timing state is shared across files. No
lock is held across a sleep. Rates are upper targets, not throughput
guarantees; I/O and timer overhead may reduce actual rates. Existing
overall transfer deadlines still apply. Set a compatible timeout for
large, deliberately throttled transfers. There are no OS/network settings
changes. Active snapshots expose stream_block_bytes, stream_buffer_bytes,
and stream_rate_bytes_per_second; the buffer counters describe explicit
shared-pipeline buffers only. They exclude TLS, allocator overhead and
OS caches. The separate fixed 4 MiB checkpoint protocol is unchanged
and is not covered by this rate limiter or buffer telemetry.

The live Windows QA test_stream_resources_qa.py checks two simultaneous
20 MiB transfers, actual buffer telemetry, configured equal rate shares,
completion and SHA-256. Its --portable mode checks paced single-session
loopback transfer and is included in CI. The optional --bench mode
compares the preceding packaged engine against the new DLL using
identical 256 MiB + 4-byte and 32-small-file fixtures, alternating run
order, verified TLS transfers and full receiver readback. Elapsed time
includes sender invocation and receiver completion, excludes the initial
listener wait and independent QA hash comparison. Local filesystem
caches, background load, process startup and timer variation can affect
results; no physical Wi-Fi or total-process CPU/RAM claim is made.

### V3.0 matched benchmark record

Local Windows loopback, three alternating paired runs, no rate cap. Both
versions used the same source bytes and existing TLS and receiver readback
checks, with independent SHA-256 outside the timed region.

| Fixture | V2.9 seconds (raw) | V3.0 seconds (raw) | Median time change |
|---|---|---|---|
| 256 MiB + 4 bytes | 4.779602, 4.892679, 4.579979 | 6.675265, 4.098851, 4.133306 | 4.779602 to 4.133306 s (-13.52%) |
| 32 small files | 0.223045, 0.263798, 0.320406 | 0.243938, 0.240461, 0.334371 | 0.263798 to 0.243938 s (-7.53%) |

The live two-recipient 20 MiB + 20 MiB test recorded 1 MiB peak explicit
stream buffers per sender (2 MiB combined), configured 4 MiB/s per sender,
6.54 s from receiver approval through completion, and matching SHA-256.
The portable 2 MiB + 17-byte test measured 524288 explicit buffer bytes
and 2.19 s under a 1 MiB/s outgoing ceiling. These are not whole-process
memory measurements or physical-network performance certification. The
first adaptive large-file run was slower; no guaranteed speedup is claimed.

## V3.1 native Transfer Center and file actions

Windows Activity is now a full-width Transfers destination, with responsive
Live, Queue, History and Received views. A dedicated presentation partial
(TransferCenter.cs) polls active native IDs only while that view is visible,
updates stable live cards, uses existing per-attempt ETA sampling, and
exposes actual native cancellation/pause capabilities and resource metrics.
History is read only while idle. Queue records are queried from the native
store; creation uses the current explicit source selection and recipient,
dispatch creates a fresh offer and verifies the stored intent, and removal
uses the native queue ID. Queue labels are session-local, so after restart
the user must reselect the original files and recipient. No automatic queue
dispatch, raw-path persistence or fake resume control is added.

RecoveryTransfer.cs provides an explicit paired-Windows file/folder workflow:
choose original source, generate/copy a descriptor, approve it on the
receiver and enter the receiver IPv4 endpoint. Reusing a descriptor allows
checkpoint or file-boundary folder continuation. Local pause is available
only when the native attempt advertises it. This is not integrated into
ordinary Nearby offers or Android. Received file rows now have primary
actions; on Windows an APK returns to Send for Android delivery, while
executable packages require confirmation before native shell launch.
Windows cannot natively install an APK. Notification file actions use the
same guarded path.

Android's Send tiles have neutral idle backgrounds and an intentional
180 ms scale/accent pulse, respecting application and system motion
preferences. Activity separates received files from native attempt history.
APK history rows explicitly offer Install APK; normal file rows open their
viewer. SharedInbox checks availability and content URI, uses the package
MIME type, and grants temporary read access to the selected viewer. With
REQUEST_INSTALL_PACKAGES declared, the app can request the Android installer
only after explicit user action and Android authorization. If authorization
is absent, a confirmation sheet opens the system's per-app unknown-source
settings. No settings changes or silent installs are performed. Split APK
bundles are not treated as standalone packages.

Verification on the actual Windows desktop used the opt-in
SendNearUiQa=true build with a separate synthetic root, hidden visibility,
and no production single-instance pipe. Test-TransferCenterUi.ps1 checks
actual UI controls: a 48 MiB encrypted checkpoint receive was paused
from its Live card, retained 12 MiB, then resumed from the UI and matched
independent SHA-256; queue removal, persistent history, received APK
selection and responsive navigation passed. Captured screenshots were
reviewed and redundant headings/repeated queue instructions removed.
The normal build does not include the QA launch branch.

Physical Android QA used a separate com.sendnear.uiqa package with an
isolated test-only signing key, explicit USB device serial, and no emulator.
The tested MIUI Android 13 device showed all six idle tile colors identical,
an intentional Files tap opened the native picker, and a 10,098,891-byte
locally built QA APK was sent from the PC over Wi-Fi and independently
SHA-256 checked on the phone. The received APK row opened its permission
sheet and the real Android ManageExternalSourcesActivity, then returned
without changing authorization. The native Transfers view showed completed.
UIAutomator did not reliably reach idle state on this device, so these
specific physical checks used app-only screenshots and targeted taps;
the fully automated phone script did not pass end-to-end. No received APK
was installed, no system security setting was changed, and phone-to-PC
APK sending was not retested in this increment.

The unsigned production Android candidate uses a separate candidate build
directory; both native ABI hashes were verified. Production signing and
publication remain outstanding. Automatic recovery negotiation and native
Android checkpoint/batch/large-folder support, complete concurrent
dispatch UI, durable queue selection restoration, accessible/localized
labels and wider visual/device coverage require further work.

## V3.1 native Transfer Center

Windows Live, Queue, History and Received tabs are backed by the existing
engine APIs. The paired-PC recovery dialog exposes the explicit single-file
checkpoint and folder protocols. The live card exposes real cancellation,
pause eligibility, per-attempt speed/ETA and progress; queue dispatch requires
reselecting the approved original source/recipient. This is not automatic
batch scheduling or a cross-platform checkpoint UI. Android Activity separates
received files from native attempt records; source-selection tiles have
neutral idle styling and tap-only, reduced-motion-aware feedback. Received
APK rows require explicit action and use Android's installer permission
handoff; no silent install. Windows forwards APKs instead of treating them
as Windows applications.

## V3.2 cross-device connection polish

Ordinary direct offers use the same authenticated protocol for Windows and
Android; a device's advertised platform is display metadata, not an access
control or protocol admission decision. Before source preparation and direct
offer submission, both clients now request device_probe for the selected
certificate and candidate routes. The engine races up to eight candidates.
Only an authenticated successful returned route from the supplied candidate
list is used. Unreachable or wrong-identity candidates cannot redirect the
offer. Legacy non-control offers retain their existing compatibility path.
This adds a preflight connection and does not guarantee that the link will
remain available during the transfer. It does not automatically replay an
offer after submission or implement reverse connection through blocked
firewalls. The already-implemented Windows checkpoint reconnect mechanism
is separate.

Device information includes the full fingerprint for manual comparison.
Duplicate friendly names receive a short identity suffix on device rows and
destination labels; the suffix is a convenience only, not authentication.
Android's manual address action appears before the potentially long device
list. Both clients support Send again from Received history without
automatically selecting a recipient or sending. Android uses existing
bounded cache staging from its recorded content URI; the original received
file is not altered. Forwarding may require additional local free space.
Windows reuses its normal validated file selection path.

Manual QA: scripts/test_cross_device_routes_qa.py uses three isolated
Windows engine processes on a private local interface. It verifies stale and
wrong-identity route rejection, successful selection of the correct route,
explicit consent and independent SHA-256 of empty, nested and synthetic
APK-named files in both directions. The physical QA helpers require an
explicit USB serial and an isolated QA app; no emulator is used for this
milestone. A second physical phone and a second physical PC are required
for corresponding two-hardware-device verification.

## V3.3 acceptance and native concurrency

Windows Send offers an explicit two-recipient operation for durable regular
file selections and two distinct direct-control peers. Each candidate route
is authenticated before offer preparation. Both receivers authorize their
own offer. The native parallel_send operation returns independent results;
Live cards identify recipients, retain independent cancellation and use the
engine's measured progress. Successful pairs clear the outgoing selection;
a partial or uncertain result preserves it and warns against blind replay.
Temporary text sources are excluded from this bounded path.

When a manual direct incoming offer arrives while a different recipient
and durable outgoing files are selected, Windows can offer Accept and send.
A second dialog identifies both actions, repeats the incoming security code
and explicitly explains that the mixed receive uses the engine-owned
verified inbox, not automatic publication to a custom receive directory.
Receive only and Decline remain available. The parallel_exchange operation
accepts only an exact authenticated pending offer. Each direction has its
own result. Received history supports saving a copy to the desired folder.
This is bounded, explicit two-job admission, not arbitrary dynamic
scheduling or background acceptance during an existing transfer.

The Windows single-file recovery dialog accepts up to three distinct
alternate receiver IPv4 endpoints when retry is enabled. The authenticated
checkpoint protocol remains responsible for validating every connection,
retained bytes and retry limits. The user supplies the alternate routes;
there is no automatic discovery of a new IP after an arbitrary network
change. Android checkpoint storage is still Windows-specific at the native
engine boundary; the platform guards are intentionally retained until an
Android private-storage, durable journal and verified publication adapter
is implemented and tested. Do not enable Windows-only checkpoint or
parallel commands by removing platform checks.

Manual native UI QA: seed_transfer_center_uiqa.py accepts Light or Dark;
Test-TransferCenterUi.ps1 exercises both themes, real checkpoint pause and
resume, queue removal, APK reselection, and narrow-window navigation.
test_concurrent_send_uiqa.py and test_mixed_transfer_uiqa.py use separately
spawned, local authenticated receiver processes, actual WinUI controls and
independent SHA-256. They require a desktop session, private local interface
and the explicitly isolated QA executable. Never run these UI tests against
a live user profile.

## V3.4 black defaults and Android checkpoint sender

Both native clients default to explicit Dark and pure-black surfaces
(#000000 background, #0B0B0B panels, #303030 lines), retaining the approved
brand and selectable accent palette. Explicitly persisted appearance choices
remain supported. The Windows QA seed's Default mode does not write a theme
preference so the native default can be exercised directly.

Android now compiles the authenticated single-file checkpoint sender and
descriptor planner shared with Windows. The Android receive/status guards
remain in place. The new Send action appears only for a single selected
file and a paired device. The private RecoverySource adapter copies only
explicitly selected content (persisted provider grant or validated app cache)
into one bounded app-private snapshot, with 128 MiB free-space reserve.
It uses an exclusive process-local lease, no-follow creation, owner and
regular-file checks, single-link policy, and cleanup of the owned snapshot.
The Rust sender reopens the fixed private snapshot relative to directory
handles, validates ownership/mode/type/link count, and rejects arbitrary
source paths. The underlying sender validates the full digest and each
receiver-proposed prefix before transmitting the remainder. No new wire
protocol or authentication exception is introduced.

The Android dialog exposes the descriptor, paired identity, receiver
address and bounded retry toggle. After an explicit Pause, the user must
reselect the original content and reuse the original descriptor on both
devices. The receiver's durable retained bytes remain on Windows; the
phone's ephemeral snapshot is reclaimed. The original selection is not
automatically released. There is no automatic source replay after a crash,
Android receiver ledger, or Android concurrent-transfer scheduling.
The new Android sender is cross-compiled and packaged, not yet certified
on physical hardware. Do not claim full recovery parity.

## V3.4 appearance correction — original dark palette

User clarified that dark means the original APK charcoal palette, not OLED
black. Both clients default to explicit Dark with OLED disabled by default.
Original colors are #131311 surface, #1B1A17 raised, #201F1B sunken,
#2E2C27 line, #F3F0E9 ink and Slate #C6D2E5 accent. Existing explicitly
saved theme preferences remain honored. This supersedes the earlier V3.4
pure-black default; recovery protocol behavior is unchanged.

## Official dark design identity

The user-approved screenshot confirms the original warm charcoal theme.
The canonical palette is branding/official-dark.json; both native clients
bind to OfficialDark constants and scripts/test_official_dark.py guards
palette values, bindings and default selection in CI. Dark / Slate / OLED
Off are the defaults. Existing explicit appearance choices remain honored.
The original uncompressed source colors take precedence over WebP encoding
noise in the reference. Native Windows and physical-phone QA screenshots
both sampled RGB (19,19,17) surface and (27,26,23) raised panel. Do not
change this visual identity without explicit design approval.

## Owner-approved monochrome branding integration

The SendNear Agent Integration overlay replaces only app identity artwork.
All 31 owner-supplied assets remain exact; the package's manifest is tracked
as branding/approved-vector-sha256.json with its own pinned SHA-256. The
verified prebuilt 10-frame ICO is a tracked source asset. The existing
resvg-py 0.5.0 pipeline produces an optional separate comparison file
instead of rewriting the approved icon. Android uses the supplied generated
740:158 lockup vectors, preserved even-odd paths, adaptive launcher
background/foreground, monochrome layer and all density fallbacks.
A deterministic 24dp white notification vector centers the exact request
geometry in a square viewport. Feedback and foreground-service notifications
use that resource. Request dialogs use uniform monochrome symbols without
the previous decorative orbit; general-purpose transfer status imagery
and motion remain unchanged. The approved charcoal app palette and user
theme choices are preserved; logo color is independent of app accent.
Windows EXE, window, tray, installer/uninstaller and shortcuts retain their
existing icon binding; installer build now rejects stale approved assets.
No package ID, version, permissions, signing policy, transfer engine,
network protocol or storage changes were made in this branding task.

## V3.5 Android recovery and bounded parallel send
Android checkpoint receive uses an app-private, directory-handle-relative
storage implementation. It validates regular single-link owner-only files,
holds exclusive advisory locks, binds the durable two-slot ledger to the
paired certificate, descriptor and file identity, rehashes retained bytes,
and publishes verified data using a no-replace rename. Interrupted data
stays private. The receiver UI requires the existing paired identity and
an explicit descriptor and local address. The normal inbox publishes only
verified files. Retained payload and replay record limits remain bounded;
a dedicated recovery-data management interface remains future work.
Android's parallel send is deliberately limited to two distinct recipients
and the same selected single file. An app-private immutable-by-app snapshot
is held through both sessions; each opens an independent file description.
Both recipients must approve. Results, cancellation and live progress are
tracked separately. Android mixed send/receive is not enabled. Windows
retains its existing broader parallel and folder capabilities.
Automatic address rediscovery across a network change remains incomplete:
the current authenticated candidate probe and bounded retry with explicit
fallback endpoints are not a complete mid-transfer Wi-Fi handoff.
