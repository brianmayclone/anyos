#!/usr/bin/env python3
"""Two emulated I2C controllers: a touchpad with an interrupt next to a device
that never answers, and a second touchpad that has to be polled.

    iasl -p DIR/pads tests/drivers/i2c_several_pads.asl
    i2c_several.py --disk IMAGE --aml DIR/pads.aml --log LOG

For two functions of the same Skylake PCI device, add -D SKYLAKE to
iasl and --skylake to this script. On an AMD host use -D AMD and --amd
for two AMDI0010 controllers with dedicated interrupts. Add --elan to
use the 04F3:313A HID fixture on the second bus. For an AMDI0019 bus
without a PSP, use -D AMD -D NO_PSP and --amd --no-psp instead.
Add --recover to refuse one transfer on each active pad before motion.
With -D ELAN_OWN and --elan-own both pads speak the protocol of ELAN instead
of HID. They do not tell a palm from a finger, so that check is left out.
With --sleep the computer suspends to RAM afterwards, and both pads have to
move the pointer again. The emulated pads keep their power meanwhile.
With --key the key of the touchpad (Ctrl+Windows+F24) switches both off and on.
Use --held with --recover to keep contact ID 1 down across the abort.
With --windows a driver from Windows has each controller, 8086:02E8 and
8086:51E8, and the disk has to hold the packages. "stall" needs Intel's: both
pads work with them, then the controllers stop. "start" needs drivers that fail
during the start, "dead" one that does nothing and Intel's, whose controller
never ends a transfer. The built-in driver has to take over each time.
It proves nothing about real hardware. See i2c_pad.py for the emulation."""
import argparse
import json
import os
from contextlib import ExitStack
from pathlib import Path
import re
import socket
import subprocess
import sys
import tempfile
import time

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / 'compat'))
from common_base import check_baseline
from run import Guest, check, guest_diagnostics
from serial_log import serial_log
from vm_process import vm_process


def idle_wakes(log):
    """How often both processors wake in a second while nobody touches a pad.
    The kernel writes its counts once in a minute."""
    begin = len(log.read_bytes())

    def counts():
        found = re.findall(rb'(?m)^(?:\[\d+\] )?idle cpu=(\d+).* wakes=(\d+)', log.read_bytes()[begin:])
        return [int(n) for _, n in found]

    deadline = time.monotonic() + 150
    while len(counts()) < 4:
        check(time.monotonic() < deadline, 'no counts of the processors')
        time.sleep(1)
    first, second, third, fourth = counts()[:4]
    return (third + fourth - first - second) / 60


def taken_over(log, built_in, before=0):
    """Wait until both pads work, through the built-in driver or that of Windows"""
    begin = time.monotonic()
    while log.read_bytes().count(b'I2C-HID touchpad initialized') < before + 2:
        check(time.monotonic() - begin < 90, 'a touchpad without a driver')
        time.sleep(.2)
    text = log.read_bytes()
    used = text.count(b'I2C-HID: using the bus of the Windows driver')
    check(built_in or used >= 2, f'{used} controllers with a driver from Windows')
    if built_in:
        check(text.count(b'the built-in driver has the device') + text.count(b'NT driver') > 0,
              'no driver from Windows was there')
    print(f'PASS both touchpads work after {time.monotonic() - begin:.0f} s, '
          f'{"built-in driver" if built_in else "drivers from Windows"}', flush=True)


def corner(guest, name):
    """The pixels where the arrow is when it is in the corner of the screen"""
    path = guest.log.with_name(f'{guest.log.stem}-{name}.ppm')
    time.sleep(.6)
    guest.send(f'screendump "{path}"')
    header, _, pixels = path.read_bytes().partition(b'\n255\n')
    path.unlink()
    width = int(header.split()[1])
    return b''.join(pixels[3 * width * y:3 * (width * y + 12)] for y in range(16))


def order(control, *lines):
    with socket.socket(socket.AF_UNIX) as s:
        s.connect(str(control))
        for line in lines:
            s.sendall(line.encode() + b'\n')
            time.sleep(.5)


def check_isolation(active, protected):
    """The same register tracing must see traffic on the working bus."""
    for trace in (active, protected):
        check('controller attached' in trace and 'computer gone' not in trace, 'missing or detached model')
    check(' r ' in active and ' w ' in active, 'missing AMDI0010 register traffic')
    recovery = active.partition('abort observed 0x2c')[2]
    if recovery:
        before_motion = recovery.partition('order finger-cycle')[0]
        check(' r ' in before_motion and ' w ' in before_motion, 'missing recovery traffic')
    accesses = [line for line in protected.splitlines() if ' r ' in line or ' w ' in line]
    check(not accesses, f'AMDI0019 MMIO without PSP: {accesses[:4]}')


def check_elan(trace):
    """Check one initialization, without borrowing reports from a later reset."""
    check(trace.count('pad reset') == 1, 'expected one ELAN reset')
    before, _, after = trace.partition('pad reset')
    mode = after.find('pad report 22 00 33 03 23 00 05 00 03 03 00 precision')
    switches = after.find('pad report 22 00 35 03 23 00 05 00 05 03 00 precision')
    check('pad on' in before and 'pad on' not in after[:mode], 'incorrect ELAN power sequence')
    check(0 <= mode < switches, 'missing or misplaced ELAN mode or switches')


def switch(guest, controls, home_again):
    """Off, neither pad moves the pointer or clicks. On again, both do."""
    home = corner(guest, 'switch-home')
    for on in (False, True):
        # QEMU has no F24 on PS/2. On USB this number becomes usage 0x73, F24.
        guest.send('sendkey ctrl-meta_l-0x64')
        time.sleep(.6)
        guest.screenshot('touchpad-on' if on else 'touchpad-off')
        for i, control in enumerate(controls):
            order(control, 'finger-cycle', 'lift')
            moved = corner(guest, 'switch-away') != home
            check(moved == on, f'touchpad {i} {"does not move" if on else "moves"} the pointer')
            if on:
                order(control, *home_again)
                check(corner(guest, 'switch-back') == home, f'touchpad {i} does not move the pointer back')
    print('PASS the key switches both touchpads off and on', flush=True)
    # The Windows key alone opens the apps and closes them again
    for name in ('apps-open', 'apps-closed'):
        guest.send('sendkey meta_l')
        time.sleep(1)
        guest.screenshot(name)


def suspend(guest, log, controls, home_again, route, kind):
    """Suspend to RAM, wake up and move the pointer with each pad."""
    sys.path.insert(0, str(HERE.parent / 'power'))
    from sleep_soak import SOURCE, put, until
    started = log.read_bytes().count(kind + b' touchpad initialized')
    put(guest, 's', SOURCE)
    guest.enter('chmod 755 /tmp/s')
    guest.enter('/tmp/s')
    until('never asleep', lambda: b'suspended' in guest.send('info status'))
    time.sleep(1)
    guest.send('system_wakeup')
    until('does not wake up', lambda: b'[sleep] awake after' in log.read_bytes())
    route()
    until('a touchpad did not start again',
          lambda: log.read_bytes().count(kind + b' touchpad initialized') >= started + len(controls))
    time.sleep(3)
    order(controls[0], *home_again)
    home = corner(guest, 'slept-home')
    for i, control in enumerate(controls):
        order(control, 'finger-cycle', 'lift')
        check(corner(guest, 'slept-away') != home, f'touchpad {i} does not move the pointer after sleep')
        order(control, *home_again)
        check(corner(guest, 'slept-back') == home, f'touchpad {i} does not move the pointer back after sleep')
    guest.screenshot('slept')
    print('PASS both touchpads after suspend to RAM', flush=True)


def stop(model):
    model.terminate()
    try:
        model.wait(timeout=10)
    except subprocess.TimeoutExpired:
        model.kill()
        model.wait()


def run(args, work, stack):
    log = args.log.absolute()
    log.write_text('')
    with args.disk.open('rb') as image:
        fmt = 'qcow2' if image.read(4) == b'QFI\xfb' else 'raw'
    check_baseline(args.disk, fmt)
    controls = [work / f'input{i}' for i in range(2)]
    models, devices = [], []
    ids = ("a160", "a161") if args.skylake else ("02e8", "51e8" if args.windows else "02e8")
    ids = args.ids or ids
    for i, control in enumerate(controls):
        path = work / f'pad{i}'
        out = stack.enter_context(log.with_name(f'{log.stem}-pad{i}.log').open('w'))
        options = ['--plain'] if args.amd else []
        if args.elan and i == 1:
            options.append('--elan')
        if args.windows == 'dead' and i == 1:
            options.append('--stalled')
        if args.elan_own:
            options.append('--elan-own')
        model = subprocess.Popen(
            [sys.executable, HERE / 'i2c_pad.py', '--id', ids[i],
             '--socket', path, '--control-socket', control, *options],
            env=dict(os.environ, PADLOG='1') if args.no_psp else None,
            stdout=out,
        )
        stack.callback(stop, model)
        models.append(model)
        controller = f'15.{i}' if args.skylake else f'{15 + i}.0'
        for address, end in ((controller, ''), (f'{5 + i}.0', '.line')):
            device = {
                'driver': 'vfio-user-pci', 'addr': address,
                'socket': {'type': 'unix', 'path': f'{path}{end}'},
            }
            if args.skylake and i == 0 and not end:
                device['multifunction'] = True
            devices += ['-device', json.dumps(device)]
    if args.key:
        devices += ['-device', 'qemu-xhci,id=keys,addr=9.0', '-device', 'usb-kbd,bus=keys.0']
    monitor = work / 'monitor'
    serial = stack.enter_context(serial_log(log))
    cmd = [
        args.qemu, '-machine', 'q35', '-enable-kvm', '-cpu', 'host', '-smp', '2', '-m', '2048',
        '-display', 'none', '-vga', 'std', '-no-reboot', '-nic', 'none',
        '-drive', f'if=pflash,readonly=on,format=raw,file={args.firmware}',
        '-drive', f'if=none,id=os,format={fmt},snapshot=on,file={args.disk.absolute()}',
        '-device', 'ide-hd,drive=os,bus=ide.0,bootindex=1',
        '-acpitable', f'file={args.aml}', '-global', 'ICH9-LPC.disable_s3=0',
        '-audiodev', 'none,id=audio', '-device', 'intel-hda,addr=8.0',
        '-device', 'hda-duplex,audiodev=audio',
        '-serial', serial, '-monitor', f'unix:{monitor},server=on,wait=off', *devices,
    ]
    for _ in range(100):
        check(all(m.poll() is None for m in models), 'model exited during startup')
        if all(c.exists() for c in controls):
            break
        time.sleep(.1)
    check(all(c.exists() for c in controls), 'models unavailable')
    proc = stack.enter_context(vm_process(cmd))
    with socket.socket(socket.AF_UNIX) as sock:
        sock.settimeout(5)
        for _ in range(100):
            if monitor.exists() or proc.poll() is not None:
                break
            time.sleep(.1)
        sock.connect(str(monitor))
        guest = Guest(proc, sock, log, False)
        guest.wait(rb'\[UEFI\] Framebuffer:')
        # QEMU sends the interrupt of a passed device to the old controller
        # until its route is off.
        def route():
            guest.send('o /4 0xcf8 0x8000f868')
            guest.send('o /1 0xcfd 0x80')
        route()
        if args.amd:
            # Slot 6 uses the next Q35 route (PIRQ G, GSI 22).
            guest.send('o /1 0xcfe 0x80')
            # Back the ACPI windows with the two QEMU register models.
            guest.send('stop')
            for slot, base in ((0x15, 0xfedc3000), (0x16, 0xfedc4000)):
                guest.send(f'o /4 0xcf8 {0x80000010 | slot << 11:#x}')
                guest.send(f'o /4 0xcfc {base:#x}')
            guest.send('cont')
        guest.offset = 0
        guest.login(False)
        check(b'[OK] Intel HDA initialized' in log.read_bytes(), 'HDA did not start')
        if args.skylake:
            for fn, ident in enumerate(ids):
                check(f'PCI 00:15.{fn} 8086:{ident}'.encode() in log.read_bytes(),
                      f'missing PCI function {fn} ({ident})')
        if args.amd:
            for base in (0xfedc3000, 0xfedc4000):
                check(f'AMD FCH at {base:#x} address=0x2c'.encode() in log.read_bytes(),
                      f'missing ACPI controller at {base:#x}')
        kind = b'I2C-ELAN' if args.elan_own else b'I2C-HID'
        if args.windows:
            taken_over(log, args.windows != 'stall')
        found = log.read_bytes().count(kind + b' touchpad initialized')
        if args.no_psp:
            controls = controls[:1]
        check(found == len(controls), f'{found} touchpads instead of {len(controls)}')
        if args.elan:
            trace = log.with_name(f'{log.stem}-pad1.log').read_text()
            check_elan(trace)
            print('PASS ELAN power sequence, mode and switches', flush=True)
        print(f'PASS {found} touchpad(s) next to a silent device', flush=True)
        back = ('touch 3900 3900', 'move -3600 -3600', 'lift') * 4
        order(controls[0], *back)
        home = corner(guest, 'home')
        for i, control in enumerate(controls):
            if args.held:
                order(control, 'touch 100 100', 'fail 1', 'touch 2100 2100')
                check(corner(guest, 'held') == home, f'touchpad {i} jumped across an abort')
                order(control, 'move 1200 1200', 'lift')
                check(corner(guest, 'continued') != home, f'touchpad {i} lost motion after abort')
                order(control, *back)
                check(corner(guest, 'returned') == home, f'touchpad {i} failed to return after abort')
                print(f'PASS touchpad {i} held contact across abort and subsequent motion', flush=True)
            elif args.recover:
                order(control, 'fail 1')
            if not args.elan_own:
                order(control, 'palm-cycle')
                check(corner(guest, 'resume') == home, f'touchpad {i} jumped across a palm')
            order(control, 'lift', 'finger-cycle', 'lift')
            check(corner(guest, 'away') != home, f'touchpad {i} does not move the pointer')
            order(control, *back)
            check(corner(guest, 'back') == home, f'touchpad {i} does not move the pointer back')
            if args.recover:
                trace = log.with_name(f'{log.stem}-pad{i}.log').read_text()
                injection = trace.find('injected abort 0x2c')
                observed = trace.find('abort observed 0x2c', injection)
                motion = trace.find('order touch 2100 2100' if args.held else 'order finger-cycle', observed)
                check(trace.count('injected abort 0x2c') == 1 and 0 <= injection < observed < motion,
                      f'touchpad {i} missing abort before motion')
                if args.amd and args.elan and i == 1:
                    check_elan(trace[observed:motion])
                    print('PASS ELAN mode and switches after AMD transfer abort', flush=True)
                print(f'PASS touchpad {i} transfer abort and recovery', flush=True)
        if args.windows == 'stall':
            for control in controls:
                order(control, 'stall', 'touch 3900 3900')
            taken_over(log, True, found)
            time.sleep(1)
            order(controls[0], 'lift', *back)
            check(corner(guest, 'taken-home') == home, 'the pointer is not back in its corner')
            for i, control in enumerate(controls):
                order(control, 'lift', 'finger-cycle', 'lift')
                check(corner(guest, 'taken-away') != home, f'touchpad {i} does not move the pointer after the change')
                order(control, *back)
        print('PASS motion and return' if args.elan_own else 'PASS palm rejection, motion and return', flush=True)
        if args.idle:
            print(f'IDLE {idle_wakes(log):.0f} wakes per second', flush=True)
        if args.key:
            switch(guest, controls, back)
        if args.sleep:
            suspend(guest, log, controls, back, route, kind)
        if args.amd:
            trace = log.read_bytes().splitlines()
            for irq in (21, 22):
                check(any(f'I2C-HID: interrupt GSI {irq}'.encode() in line for line in trace),
                      f'missing GSI {irq}')
            check(not any(b'I2C-HID:' in line and b'polling' in line for line in trace),
                  'AMD touchpad fell back to polling')
            if args.no_psp:
                check_isolation(*(log.with_name(f'{log.stem}-pad{i}.log').read_text() for i in range(2)))
                print('PASS no AMDI0019 MMIO without PSP', flush=True)
            else:
                print('PASS both AMD lines without polling fallback', flush=True)
        check(b'panic' not in log.read_bytes().lower(), 'panic')
    errors = guest_diagnostics(log.read_bytes())
    check(not errors, str(errors))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument('--held', action='store_true', help='hold a contact across transfer failure')
    parser.add_argument('--recover', action='store_true', help='fail one transfer per active pad')
    parser.add_argument('--elan', action='store_true', help='use 04F3:313A on the second bus')
    parser.add_argument('--elan-own', action='store_true', help='both pads with the protocol of ELAN, SSDT built using -D ELAN_OWN')
    parser.add_argument('--sleep', action='store_true', help='suspend to RAM and try both pads again')
    parser.add_argument('--idle', action='store_true', help='measure how often an idle guest wakes, takes two minutes')
    parser.add_argument('--key', action='store_true', help='switch both pads off and on with their key')
    parser.add_argument('--no-psp', action='store_true', help='AMDI0019 on the second bus without a PSP')
    parser.add_argument('--windows', choices=('stall', 'start', 'dead'), help='the disk has drivers from Windows for both controllers')
    parser.add_argument('--ids', nargs=2, metavar='ID', help='other Intel controllers, such as 9d60 34e8')
    platform = parser.add_mutually_exclusive_group()
    platform.add_argument('--amd', action='store_true', help='two AMDI0010 buses with SSDT built using -D AMD')
    platform.add_argument('--skylake', action='store_true', help='A160 and A161 with SSDT built using -D SKYLAKE')
    parser.add_argument('--disk', type=Path, required=True)
    parser.add_argument('--aml', type=Path, required=True)
    parser.add_argument('--log', type=Path, required=True)
    parser.add_argument('--qemu', default='qemu-system-x86_64')
    parser.add_argument('--firmware', default='/usr/share/OVMF/OVMF_CODE_4M.fd')
    args = parser.parse_args()
    if args.held and not args.recover:
        parser.error('--held requires --recover')
    if args.windows and (args.amd or args.skylake or args.elan_own or args.sleep):
        parser.error('--windows needs the usual controllers')
    if args.no_psp and (not args.amd or args.elan):
        parser.error('--no-psp requires --amd and excludes --elan')
    if args.sleep and args.amd:
        parser.error('--sleep needs the Intel controllers')
    if args.elan_own and (args.elan or args.held):
        parser.error('--elan-own excludes --elan and --held')
    with tempfile.TemporaryDirectory() as directory, ExitStack() as stack:
        run(args, Path(directory), stack)
