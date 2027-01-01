"""Check an isolated exFAT full-volume probe report (#3203), without mounting it.

Use a quiet disposable volume with whole-cluster files, one update copy and
two ordinary versions. Pre-create an empty append target. Sample before OPEN,
with one version open, and after appending until a one-cluster write fails.
Read physical free bytes from the bitmap independently of statfs. All sizes
are bytes. Verify all content in the probe, including PUT_BACK of the update
after the last space sample. See test_version_space.py for the JSON format.
"""

import json
import sys
from pathlib import Path


def check(report):
    cluster = report["cluster"]
    if type(cluster) is not int or cluster < 512 or cluster & (cluster - 1):
        raise ValueError("invalid cluster size")

    def size(record, key):
        value = record[key]
        if type(value) is not int or value < 0 or value % cluster:
            raise ValueError(f"invalid byte count for {key}")
        return value

    def snapshot(stage):
        row = report[stage]
        physical = size(row, "bitmap_free")
        reclaimable = size(row, "reclaimable")
        if size(row, "statfs_free") != physical + reclaimable:
            raise ValueError(f"{stage}: statfs must count only free and reclaimable space")
        return physical, reclaimable, size(row, "fixed")

    free, history, update = snapshot("ready")
    if not update:
        raise ValueError("missing protected update")
    pinned = size(report, "opened_size")
    if not 0 < pinned < history:
        raise ValueError("need both an open and a reclaimable version")
    if snapshot("open") != (free, history - pinned, update + pinned):
        raise ValueError("OPEN must move the held version from reclaimable to fixed")
    if size(report, "appended") != free + history - pinned:
        raise ValueError("writer did not receive exactly the advertised space")
    if report["next_write"] != "NoSpace" or snapshot("full") != (0, 0, update + pinned):
        raise ValueError("NoSpace expected only after reclaiming all available space")
    for key in ("current_ok", "appended_ok", "open_read_ok", "put_back_ok"):
        if report[key] is not True:
            raise ValueError(f"content verification failed: {key}")


if __name__ == "__main__":
    check(json.loads(Path(sys.argv[1]).read_text()))
    print("PASS exFAT full-volume report")
