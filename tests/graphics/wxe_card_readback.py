#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Check serial card_proof runs against the Windows llvmpipe card model."""
import argparse
from pathlib import Path
import re


def require(ok, reason):
    if not ok:
        raise ValueError(reason)


def check(log, api):
    """Serial logs only. Loader lines have no process ID."""
    starts = list(re.finditer(
        rf"wxe spawn: '/system/bin/proof-d3d{api}\.exe' -> T(\d+) \(pe32\+,", log, re.I))
    require(len(starts) == 1, 'expected one PE32+ probe')
    start = starts[0]
    tid = start[1]
    ends = list(re.finditer(rf'wxe run: process {tid} exited with (-?\d+)\s*$', log, re.M))
    require(len(ends) == 1 and ends[0][1] == '0' and ends[0].start() > start.end(),
            f'T{tid} missing or unsuccessful exit')
    part = log[start.end():ends[0].start()]
    require(not re.search(r'wxe spawn: .*proof-', part, re.I), 'overlapping probes')
    history = log[:ends[0].start()]
    service = history.rpartition('Graphics service: starts with the Windows driver ')
    require(service[1] and service[2].splitlines()[0] == r'C:\anyos-card\card.json',
            'no Windows model service')
    require("Graphics service: Vulkan is ready" in service[2], 'service not ready')
    worker = part if len(service[2]) > len(part) else service[2]
    for dll in ('as_card', 'real'):
        require(f"wxe loader: loaded '/System/var/wxe/drive_c/anyos-card/{dll}.dll'" in worker,
                f'missing model driver {dll}')
    require(re.search(r'graphics service: llvmpipe \([^)]+\) is ready', worker), 'no model worker')
    require('the processor draws' not in service[2], 'service fallback')
    libraries = re.findall(r"wxe loader: loaded '[^']*/([^/']+\.dll)'", part.lower())
    for dll in ('wxe-vulkan-card.dll', 'wxe-d3d11.dll' if api == 11 else 'd3d12core.dll'):
        require(dll in libraries, f'missing {dll}')
    require('wxe-vulkan.dll' not in libraries, 'local Vulkan loader fallback')
    lines = re.findall(rf'PROOF Direct3D-{api} ([^\r\n]+)', part)
    cards = [line for line in lines if line.startswith('card ')]
    require(len(cards) == 2 and cards[0] == cards[1] and re.fullmatch(
        r'card "Virtio-GPU Venus \(llvmpipe \([^)]+\)\)" 10005:0000 ' +
        (r'level b000, .+' if api == 11 else 'memory shared with the processor'), cards[0]),
        'missing, changed or unexpected adapter')
    require(lines[-1] == 'PASS' and lines.count('PASS') == 1 and 'FAIL' not in lines, 'probe failed')
    for stage in ('scene', 'window', 'work', 'work at the end', 'scene at the end'):
        points = '16384 points wrong, 0' if stage.startswith('work') else '303818 points wrong, 90949'
        require([line for line in lines if line.startswith(stage + ':')] ==
                [f'{stage}: 0 of {points} on cubes'], f'invalid {stage} readback')
    speed = [line for line in lines if 'pictures per second in the window' in line]
    require(len(speed) == 1, 'missing or ambiguous frame measurement')
    rate = re.fullmatch(r'speed: (\d+\.\d) pictures per second in the window, (\d+) in (\d+\.\d) s', speed[0])
    require(rate and all(float(v) > 0 for v in rate.groups()), 'invalid frame measurement')
    return f'D3D{api} T{tid} Windows service, no local fallback observed, {cards[0]}, {speed[0]}'


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('log', type=Path)
    parser.add_argument('--api', type=int, choices=(11, 12))
    args = parser.parse_args()
    text = args.log.read_bytes().decode('utf8', errors='replace')
    for number in [args.api] if args.api else [11, 12]:
        print(check(text, number))
