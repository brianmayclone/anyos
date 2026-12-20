# iSCSI and NVMe/TCP mounts

Shell and anySonar attach a LUN/namespace and mount its existing exFAT volume or CoreFS
partition. No formatting or repartitioning occurs.

```sh
mount -t iscsi 'iscsi://192.168.1.10:3260/iqn.2026-01.example:disk?lun=0&fs=auto' /mnt/iscsi
mount -t nvme-tcp 'nvme+tcp://192.168.1.10:4420/nqn.2026-01.example:disk?nsid=1&fs=auto' /mnt/nvme
umount /mnt/iscsi
```

The URI also permits type autodetection. Options are `lun` (0–255, default 0), `nsid`
(nonzero 32-bit, default 1), `fs` (auto/exfat/corefs), and `part` (one-based partition, 0
selects a whole volume). Quote URIs containing `&`. Automatic selection requires exactly
one recognized volume. Use numeric IPv4 hosts.

In anySonar select a target, set `/mnt/name`, and use **Verbinden**/**Trennen**. **Target
prüfen** repeats discovery. User/password fields remain empty; block mounts have no login
automation.

Current limits are 512-byte logical sectors, 2 TiB capacity, anonymous iSCSI without
CHAP/digests, and plain NVMe/TCP with zero CPDA/no metadata. TLS/RDMA/FC are unsupported.
Filesystem and network capabilities and the initial network namespace are required. Disk
IDs 26–31 retire after detach, allowing six registered attachments per boot without
stale-I/O aliases.

Connections outlive the mount process. Per-session yielding mutexes serialize I/O without
the legacy global disk lock. Whole-transfer bounds precede any write. Writes are
synchronous/ordered; ambiguous failures poison the session without retry. Unmount checks
open files, flushes filesystem metadata and remote caches, and retains the volume if
flushing fails. Forced detach after target loss is not exposed.

`tests/network/network_block_mount.py` checks private exFAT targets through shell and
anySonar, persistent writes/reads, capacity and busy/clean unmount. `--ui` captures
buttons; `--fault-only` checks probe disconnect and 4K rejection. Coordinated derived
baselines/artifacts are in `build/network-block-verification`, based on commit
56b108d8f9b67c2bdf83367ed4b67fdd07cc5c88 with the kernel hash recorded separately.
Physical target interoperability remains separate.

Tracked in [issue #1481](https://github.com/brianmayclone/anyos/issues/1481).

Writable targets are single-host filesystems; no cluster locking or multi-initiator
coherence is provided. Target-initiated iSCSI NOP/async handling and automatic
reconnect are not implemented. Unsupported protocol events fail the session.

Kernel, mount, umount and anySonar must be updated together. UEFI installations
need the matching kernel in both the data filesystem and ESP boot copy.

Verified release artifacts are collected in `/daten1/development/brian/anyos/build/network-block-release-49ce304af823-cc4430ea`. Native shell/API,
GUI, failed-probe and failed-flush runs passed for both protocols. Four host
regressions cover URI parsing and complete-transfer bounds. Hardware NAS
interoperability is not claimed by these fixture runs.
