# Performance comparisons after 0.6.8798

Compare **A**, release 0.6.8798 (`4952f96b2e34`), with **B**, a pinned
main commit. Record the date, both full commit IDs and image manifests
for every series. Start a new series when either build or a workload changes.

| Workload | Measurement | Unit |
|---|---|---|
| Boot | VM start to usable desktop | ms |
| Native launch | Launch to first application frame | ms |
| LXE launch | Launch to first application frame | ms |
| WXE launch | Launch to first application frame | ms |
| MXE launch | Thunderbird ARM64, Enter to first presentation by the launched process | ms |
| AXE launch | Orbit, AXE spawn to first copied window frame | ms |
| Sequential read | Second 64 MiB exFAT read in 64 KiB requests, cache residency unknown | MiB/s |
| Sequential write | 64 MiB in 64 KiB requests through fsync and close | MiB/s |
| Small files | Write and close 1,024 new 4 KiB files, then reread all, then delete all, without fsync | ms |
| Network | Verified payload on a fixed route in one direction | Mbit/s |
| 2D | 16,384 offscreen rectangle and copy passes at 640 × 480 | ms |
| 3D | 256 software depth-tested triangle passes at 640 × 480 through finish | ms |
| Surf | Navigation to verified rendering of the same page | ms |
| Office installation | Installer start to verified completion with identical input files | ms |

## Running a comparison

- Use a quiet host, one guest at a time and a fresh private guest disk
  in `/dev/shm`. Keep the original images intact. Check free memory first.
  Record host load and I/O pressure before and during each run.
- Pin the workload, input hashes, clock, start and stop markers, CPU count,
  memory, display, device models, profile and cache preparation per row.
  Use the same settings on both sides. Compare each workload with itself.
- Run at least three complete pairs in alternating order (AB, BA, AB).
  Log every attempt, including failed controls, timeouts and interruptions.
  Repeat an invalid pair in the same order. Keep failed attempts visible.
- Check application usability separately from first presentation. A first
  frame can be blank. Check transfer sizes and contents, rendered pixels and
  installation results. Timings through process exit belong in a separate
  control for short programs. Record diagnostics alongside functional failures.
- Report all paired values, medians for A and B and the range of paired
  changes. Lower elapsed times and higher throughput are better. Mark missing
  data as pending. Withhold speed claims for failed checks, mismatched runs
  or inconsistent gains. Only adopt a speed optimization when the paired
  runs demonstrate an improvement. Include verified comparisons in the release notes.
