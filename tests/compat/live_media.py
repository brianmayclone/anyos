#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Boot a hybrid installer ISO on private writable media, one guest at a time."""
import argparse
import hashlib
import os
from pathlib import Path
import re
import shutil
import socket
import struct
import subprocess
import tempfile

from live_boot import Machine, check, disc, disk, firmware_options

CASES = ('file', 'internal', 'late', 'stick', 'installer')


def digest(path):
    with path.open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def medium(iso, path):
    with iso.open('rb') as source, path.open('xb') as target:
        shutil.copyfileobj(source, target, 4 << 20)
        target.truncate(iso.stat().st_size + (512 << 20))
        # Finish preparing the raw image before the guest starts issuing
        # flushes. Do not flush on its behalf between persistence boots.
        target.flush()
        os.fsync(target.fileno())
    return path


def check_stick(iso, stick):
    """Only the second partition entry may change inside the ISO."""
    size = iso.stat().st_size
    with iso.open('rb') as original, stick.open('rb') as saved:
        before, after = original.read(512), saved.read(512)
        check(before[462:478] == bytes(16) and after[466] == 0xda,
              'missing new live partition')
        first, count = struct.unpack_from('<II', after, 470)
        check(first * 512 >= size and count > 0 and (first + count) * 512 <= stick.stat().st_size,
              'live partition overlaps ISO or extends past the medium')
        check(before[:462] == after[:462] and before[478:] == after[478:], 'unexpected MBR change')
        while chunk := original.read(4 << 20):
            check(saved.read(len(chunk)) == chunk, 'ISO changed on USB stick')


def verify_params(data, installer, optical=False):
    params = re.findall(rb'Boot params: "([^"]*)"', data)
    check(len(params) == 1, 'missing or repeated boot parameters')
    flags = params[0].split()
    roles = [x for x in flags if x == b'setup' or x.startswith(b'live')]
    transports = [x for x in flags if x in (b'iso_cd', b'iso_disk')]
    check(roles == [b'setup' if installer else b'live=save'], f'wrong menu entry: {flags}')
    check(transports == [b'iso_cd' if optical else b'iso_disk'], f'wrong transport: {flags}')


def check_writes(control, drives):
    from xhci_hub import Qmp
    with socket.socket(socket.AF_UNIX) as sock:
        sock.settimeout(10)
        sock.connect(str(control))
        with sock.makefile('rb') as stream:
            qmp = Qmp(sock, stream)
            qmp.command('stop')
            verify_counters(qmp.command('query-blockstats'), drives)


def verify_counters(stats, drives):
    rows = {r['device']: r['stats'] for r in stats if 'device' in r}
    for name in drives:
        check(name in rows, f'missing block counters for {name}')
        for key in ('wr_operations', 'wr_bytes', 'unmap_operations', 'unmap_bytes'):
            check(rows[name].get(key) == 0, f'{name} {key}={rows[name].get(key)}')
        print(name, 'zero writes and discards', flush=True)


def run(args, work, case, uefi):
    name = ('uefi-' if uefi else 'bios-') + case
    print(name, flush=True)
    os.environ['ANYOS_VM_PREVIEW_LABEL'] = f'Codex Drivers/{name} live media'
    if case == 'installer':
        with Machine(args, work, name, disc(args.iso), uefi) as vm:
            vm.select(0)
            vm.guest.wait(rb'installer: ui ready', 120)
            verify_params(vm.log.read_bytes(), True, True)
            vm.shot('ready')
            vm.finish()
        return

    with tempfile.TemporaryDirectory(dir=work) as tmp:
        folder = Path(tmp)
        control = folder / 'qmp'
        media = ['-device', 'qemu-xhci,id=xhci', '-qmp', f'unix:{control},server=on,wait=off']
        unchanged = {}
        if case != 'stick':
            internal = folder / 'internal.raw'
            if case == 'file':
                # A file on an internal data volume, distinct from a raw hybrid MBR.
                subprocess.run(['xorriso', '-as', 'mkisofs', '-quiet', '-iso-level', '3',
                                '-o', str(internal), '-graft-points', 'anyos.iso=' + str(args.iso)], check=True)
                with internal.open('ab') as volume:
                    volume.truncate(internal.stat().st_size + (512 << 20))
                media += disc(args.iso)
            else:
                medium(args.iso, internal)
            media += disk(internal)
            unchanged['hd'] = (internal, digest(internal))
        if case in ('stick', 'late'):
            stick = medium(args.iso, folder / 'stick.raw')
            media += ['-drive', f'if=none,id=stick,format=raw,file={stick}']
            device = 'usb-storage,drive=stick,bus=xhci.0,removable=on'
            if case == 'stick':
                media += ['-device', device + ',bootindex=1']
            else:
                unchanged['stick'] = (stick, digest(stick))
        try:
            with Machine(args, work, name, media, uefi) as vm:
                vm.start(2, 'saved' if case == 'stick' else 'memory', device if case == 'late' else None)
                verify_params(vm.log.read_bytes(), False, case == 'file')
                try:
                    vm.guest.command('cp /System/version /Users/live/note', expected_status=0)
                    vm.guest.command('sync', expected_status=0)
                    vm.finish()
                finally:
                    # Even a failed shell command must leave write evidence.
                    if unchanged:
                        check_writes(control, unchanged)
        finally:
            for path, before in unchanged.values():
                after = digest(path)
                print(name, path.name, before, after, flush=True)
                check(after == before, f'{path.name} changed')
        if case == 'stick':
            with Machine(args, work, name + '-again', media, uefi) as vm:
                vm.start(2, 'saved')
                verify_params(vm.log.read_bytes(), False)
                vm.guest.command('grep 0. /Users/live/note', expected_status=0)
                vm.finish()
            check_stick(args.iso, stick)


if __name__ == '__main__':
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument('--iso', type=Path, required=True)
    firmware_options(cli)
    cli.add_argument('--case', choices=CASES, action='append')
    cli.add_argument('--boot', choices=('bios', 'uefi'), action='append')
    args = cli.parse_args()
    args.iso = args.iso.resolve(strict=True)
    check(args.iso.is_file() and ',' not in str(args.iso), 'expected a regular ISO file')
    work = Path(tempfile.mkdtemp(prefix='media-', dir='build')).resolve()
    print(work, digest(args.iso), flush=True)
    failures = []
    for mode in args.boot or ('uefi', 'bios'):
        for case in args.case or CASES:
            try:
                run(args, work, case, mode == 'uefi')
            except Exception as error:
                failures.append((mode, case, str(error)))
                print('FAIL', failures[-1], flush=True)
            else:
                print('PASS', mode, case, flush=True)
    check(not failures, str(failures))
