"""Run versions on a disposable common-base overlay, then read the stopped disk.

Example: python3 tests/storage/version_client.py --base build/common-base/current
    --kernel build/kernel.bin --versions build/sysroot/System/bin/versions
    --output build/client-test
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / 'tests/compat'))
from common_base import overlay
from guest_files import read
from guest_probe import build_probe
from linux_gui import boot
from overlay_files import inject_esp_kernel
from run import check


def options():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ('base', 'kernel', 'versions', 'output'):
        parser.add_argument('--' + name, type=Path, required=True)
    parser.add_argument('--ovmf', default='/usr/share/qemu/OVMF.fd')
    parser.add_argument('--qemu', default='qemu-system-x86_64')
    args = parser.parse_args()
    args.persistent_overlay = True
    args.nvme = True
    return args


def run(args, extra=(), desktop=None):
    base = args.base.resolve(strict=True)
    print('Guest base', json.loads((base / 'manifest.json').read_text())['commit'])
    output = args.output.resolve()
    output.mkdir(parents=True)
    disk = output / 'client.qcow2'
    os.environ.update(CARGO_INCREMENTAL='0', CARGO_BUILD_JOBS='3')
    tool = build_probe(output, base / 'buildsystem/anyelf', Path(__file__).with_suffix('.rs'), 'versionclient')
    files = [(tool, '/System/bin/versionclient'), (args.versions, '/System/bin/versions'),
             (args.kernel, '/System/kernel.bin'), *extra]
    for file, target in files:
        print(hashlib.sha256(file.read_bytes()).hexdigest(), target)
    overlay(base, disk, files)
    inject_esp_kernel(base / 'anyos-uefi.img', disk, args.kernel.resolve())
    with tempfile.TemporaryDirectory() as tmp:
        qmp = tmp + '/pointer'
        with boot(args, disk, fresh=True, qmp=qmp, online=False) as guest:
            result = guest.command('versionclient', timeout=420, expected_status=0)
            for line in result.splitlines():
                if b'VC3203' in line:
                    print(line.decode(errors='replace'))
            check(b'VC3203 COMMANDS_OK' in result and b'VC3203 PREVIEW_READY' in result, 'missing result')
            if desktop:
                desktop(guest, qmp)
            guest.command('sync', timeout=120, expected_status=0)
    root = '/Users/root/Client3203/'
    original = b'First page of the saved version\n'.ljust(8191, b' ') + '🦀 Second page of the saved version.\n'.encode()
    expected = {root + 'Über Datei.txt': original, root + 'Saved copy.txt': b'preserve'}
    check(read(disk, list(expected)) == expected, 'restored file or occupied destination changed')
    print('VC3203 READBACK_OK')


if __name__ == '__main__':
    run(options())
