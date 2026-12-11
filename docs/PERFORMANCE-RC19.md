# RC19 receiver-mode benchmark — December 11, 2026

Internal candidate, not a public release. Source changes are on perf/benchmark-hardening.

## Measured result

Matched 1 GiB synthetic fixture, isolated Windows TLS sender and receiver on the
same physical PC, fresh destination per attempt, alternating order. Timer starts
at receiver acceptance and ends when both native calls return. Preparation and
offer time are separately recorded. Independent SHA-256 is outside timed interval.

| Trial | Fast Transfer (s) | Secure Storage (s) |
| --- | ---: | ---: |
| 1 | 10.0853061 | 15.0080688 |
| 2 | 11.8450358 | 16.4990877 |
| 3 | 13.4575924 | 16.3429072 |
| Mean | 11.7959781 | 15.9500212 |

Fast reduces mean completion time by 26.04%, saving 4.154 seconds per GiB in
this test; throughput ratio is 1.352. All six independently verified.
Total including prepare and offer: 11.8840375 vs 16.0423204 seconds.
Evidence: verification/receive-mode-1gib-local.json.
Reproduce with scripts/benchmark_receive_modes.py and the existing synthetic
1 GiB fixture, using --trials 3.

## Safety and scope

Both modes retain mandatory streaming BLAKE3, exact length, authenticated
TLS, consent and no-overwrite publication. Secure Storage retains sync_all
and full descriptor readback. Fast uses ordinary OS writeback; it cannot
promise equivalent crash or power-loss durability. Missing/invalid native
preferences and batch, recovery and Android custom-provider fallback remain
strict. Only explicitly approved ordinary flat single files are eligible.
No wire protocol or approved brand changes.

72 native tests passed (one optional benchmark ignored), strict Clippy passed,
five local receiver-policy cases passed with six SHA-256 checks, and 100 MiB
100-file same-PC TLS regression passed in 3.960 seconds with 100 hashes.
Windows isolated UI QA build and both Android ABIs built; Android QA package
remains unsigned and is not installed. Existing official Android 0.11.1
installed and launched in 922 ms, but it does not contain RC19.

## Competitive status

Historical physical batch result RC11 9.202 s mean vs LocalSend 1.19.0
10.970 s mean: observed 16.1% less completion time, differing timing boundaries.
Historical 1 GiB best RC14 59.122 s vs LocalSend 56.525 s; RC19 local timings
must not be compared to Wi-Fi times. No new LocalSend head-to-head result,
no 10x claim. A new physical comparison needs the signed RC19 QA receiver
and LocalSend 1.19.0, with matched fixtures, checksum policy, network,
destination, acceptance timing, and repeated runs.
No push, release replacement or personal data deletion authorized or performed.

## Fresh physical baseline, December 11

Identical 1 GiB source fixture, same physical phone and Wi-Fi, manual approvals,
sequential tests. RC19 Windows sender -> published Android 0.11.1 receiver:
61.642071 s offer-to-native-completion, independent SHA-256 matched. The raw
first script's 63.359160 s field includes the checksum check, not solely
publication observation; the script now records publication before hashing.
LocalSend CLI 1.19.0 -> Android 1.19.0: 85.860572 s CLI invocation-to-exit,
86.125141 s to observed publication, independent SHA-256 matched. Its own CLI
reported 51 s for the transfer. Manual approval/discovery and timing boundaries
are not matched, so these results do not establish competitive superiority.
Historical comparator remains 56.524871 s. RC19 Fast receiver still untested
on physical Android because the QA APK is not signed/installed. Both synthetic
received files are retained; no app settings, user files or releases changed.
Scripts: benchmark_official_phone.py and benchmark_localsend_phone.py.
