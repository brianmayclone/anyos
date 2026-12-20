"""Run the scoped IPv6 ABI probe against a private shared-baseline overlay."""
import argparse
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
from types import SimpleNamespace
REPO=Path(__file__).resolve().parents[2]
sys.path.insert(0,str(REPO/'tests/compat'))
from common_base import overlay
from overlay_files import inject_esp_kernel
from linux_gui import boot

def build_probe(output, anyelf):
    source=Path(__file__).with_suffix('.rs')
    with tempfile.TemporaryDirectory(dir=output)as tmp:
        work=Path(tmp)
        (work/'Cargo.toml').write_text(f'''[workspace]
[package]
name="ipv6scopetest"
version="0.1.0"
edition="2021"
[dependencies]
anyos_std={{path="{REPO/'libs/stdlib'}"}}
[[bin]]
name="ipv6scopetest"
path="probe.rs"
''')
        shutil.copyfile(source,work/'probe.rs')
        subprocess.run(['cargo','rustc','--offline','--release','--manifest-path',work/'Cargo.toml','--target-dir',output.parent/'probe-target','--target',REPO/'x86_64-anyos-user.json','-Zbuild-std=core,alloc','-Zbuild-std-features=compiler-builtins-mem','--',f'-Clink-arg=-T{REPO/"libs/stdlib/link.ld"}'],check=True,cwd=REPO)
        binary=output/'ipv6scopetest'
        subprocess.run([anyelf,'bin',output.parent/'probe-target/x86_64-anyos-user/release/ipv6scopetest.elf',binary],check=True)
        return binary

def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--base',type=Path,default=REPO/'build/common-base/current')
    parser.add_argument('--output',type=Path,required=True)
    parser.add_argument('--kernel',type=Path,help='override the baseline kernel with a flat kernel binary')
    parser.add_argument('--ipv6-only', action='store_true', help='disable IPv4 on the virtual network')
    parser.add_argument('--wire',action='store_true',help='also echo IPv6 TCP data through the QEMU host to a private local test server')
    parser.add_argument('--app',type=Path,help='new flat anySonar binary')
    args=parser.parse_args();args.output.mkdir(parents=True,exist_ok=True)
    base=args.base.resolve(strict=True);manifest=json.loads((base/'manifest.json').read_text())
    probe=build_probe(args.output,base/'buildsystem/anyelf')
    files=[(probe.resolve(),'/System/bin/ipv6scopetest')]
    if args.kernel:
        files.append((args.kernel.resolve(),'/System/kernel.bin'))
    if args.app:files.append((args.app.resolve(),'/Applications/anysonar.app/anysonar'))
    disk=args.output/'vm.qcow2'
    overlay(base,disk,files)
    injected = [guest for _, guest in files]
    if args.kernel:
        inject_esp_kernel(base/'anyos-uefi.img',disk,args.kernel.resolve())
        injected.append('@ESP/System/kernel.bin')
    (args.output/'baseline.json').write_text(json.dumps({'baseline':manifest,'injected':injected},indent=2)+'\n')
    options=SimpleNamespace(output=args.output,qemu='qemu-system-x86_64',ovmf='/usr/share/qemu/OVMF.fd',host_gpu=None,ipv6_only=args.ipv6_only)
    import socket,threading
    listener=None;wire_errors=[];wire_ok=[]
    if args.wire:
        listener=socket.create_server(('::1',0),family=socket.AF_INET6)
        listener.settimeout(90)
        def echo():
            try:
                with listener.accept()[0]as client:
                    client.settimeout(5);data=bytearray()
                    while len(data)<4096:
                        chunk=client.recv(4096-len(data))
                        if not chunk:raise RuntimeError('short wire transfer')
                        data.extend(chunk)
                    if data!=bytes(i%251 for i in range(4096)):raise RuntimeError('corrupt wire transfer')
                    client.sendall(data);wire_ok.append(True)
            except Exception as exc:wire_errors.append(str(exc))
        worker=threading.Thread(target=echo,daemon=True);worker.start()
    try:
        with boot(options,disk,fresh=True,online=args.wire)as guest:
            import re
            loaded=re.search(rb'Found kernel:.*?\(0x([0-9A-Fa-f]+) bytes\)',(args.output/'verify.log').read_bytes())
            if loaded is None or (args.kernel and int(loaded[1],16)!=args.kernel.stat().st_size):raise RuntimeError('UEFI loaded an unexpected kernel copy')
            command='ipv6scopetest'+(' '+str(listener.getsockname()[1])if listener else'')
            result=guest.command(command,timeout=60)
            if b'IPV6_SCOPED_OK'not in result:raise RuntimeError('IPv6 probe did not finish')
            if args.wire and b'IPV6_WIRE_OK'not in result:raise RuntimeError('IPv6 wire test did not finish')
            guest.send(f'screendump "{args.output.resolve()/"desktop.ppm"}"')
            if args.app:
                import time
                guest.key('alt-r');guest.wait(rb'first_present tid=[\s\S]{0,256}?size=580x64\b');time.sleep(.3);guest.enter('anysonar')
                launched=guest.wait(rb"PERM_NEEDED for |spawn: '/Applications/anysonar.app' -> T(\d+) ")
                if b'PERM_NEEDED for ' in launched:
                    guest.wait(rb'\[permdialog\] entering event loop',12)
                    time.sleep(.7);guest.key('ret')
                    launched=guest.wait(rb"spawn: '/Applications/anysonar.app' -> T(\d+) ")
                tid=re.search(rb'-> T(\d+) ',launched)[1]
                guest.wait(rb'first_present tid='+tid+rb'\b|win=\d+ size=984x\d+',20)
                time.sleep(2);guest.send(f'screendump "{args.output.resolve()/"anysonar.ppm"}"')
                print('PASS anySonar GUI startup',flush=True)
        if listener:
            worker.join(5)
            if wire_errors or not wire_ok:raise RuntimeError('IPv6 host echo failed: '+str(wire_errors))
    finally:
        if listener:listener.close()
    print('PASS scoped IPv6 ping, UDP ingress, TCP, traceroute and namespace isolation')
if __name__=='__main__':main()
