#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Write a synthetic ALSA-only configuration with no host hardware routes."""
import math
from pathlib import Path
import struct
import sys

directory = Path(sys.argv[1]).resolve()
directory.mkdir(parents=True, exist_ok=True)
tone = directory / "tone.raw"
period = bytearray()
for i in range(48):
    sample = round(10000 * math.sin(math.tau * i / 48))
    period.extend(struct.pack("<hh", sample, sample))
tone.write_bytes(period * 60000)
(directory / "alsa.conf").write_text(
    'pcm.silent { type null }\n'
    f'pcm.synth {{ type file slave.pcm "silent" file "/dev/null" infile "{tone}" format "raw" }}\n'
)
