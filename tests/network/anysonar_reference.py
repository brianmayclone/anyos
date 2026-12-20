#!/usr/bin/env python3
"""Run anySonar's real health worker against private dual-family DNS/HTTP peers.

Requires Linux user/network namespaces, iproute2, a TAP device and KVM. The
network namespace is created for every invocation and destroyed on exit.
"""
import argparse
import hashlib
import ipaddress
import json
import os
from pathlib import Path
import re
import socket
import socketserver
import struct
import subprocess
import sys
import threading
import tempfile
import time
from contextlib import ExitStack
from types import SimpleNamespace

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / 'tests/compat'))
from common_base import overlay
from overlay_files import inject_esp_kernel
from linux_gui import boot

V4 = '10.72.0.1'
V6 = 'fd72::1'
CASES = ('happy', 'nxdomain', 'transport-fail', 'portal', 'split', 'http-fail', 'http-timeout', 'tcp-fail', 'upstream-fail', 'cancel', 'local')
FAMILIES = ('ipv4-only', 'ipv6-only', 'dual')


def decode_question(data):
    if len(data) < 17 or struct.unpack_from('!H', data, 4)[0] != 1:
        raise ValueError('invalid question')
    pos = 12
    labels = []
    while pos < len(data) and data[pos]:
        size = data[pos]
        if size > 63 or pos + size + 1 >= len(data):
            raise ValueError('invalid label')
        labels.append(data[pos+1:pos+1+size].decode('ascii'))
        pos += size + 1
    if pos + 5 > len(data):
        raise ValueError('short question')
    kind, cls = struct.unpack_from('!HH', data, pos + 1)
    if cls != 1:
        raise ValueError('invalid class')
    return '.'.join(labels).lower(), kind, data[12:pos+5]


def answer(query, question, kind, *, rcode=0, truncated=False, wrong_question=False):
    payload = b''
    if wrong_question:
        question = b'\x05wrong\x04test\x00' + struct.pack('!HH', kind, 1)
    if not rcode and not truncated and kind in (1, 28):
        data = ipaddress.ip_address(V4 if kind == 1 else V6).packed
        payload = b'\xc0\x0c' + struct.pack('!HHIH', kind, 1, 60, len(data)) + data
    flags = 0x8180 | rcode | (0x0200 if truncated else 0)
    return query[:2] + struct.pack('!HHHHH', flags, 1, bool(payload), 0, 0) + question + payload


def recv_exact(conn, size):
    result = bytearray()
    while len(result) < size:
        chunk = conn.recv(size - len(result))
        if not chunk:
            raise EOFError('short DNS TCP message')
        result.extend(chunk)
    return bytes(result)


class Fixture:
    def __init__(self, output, family):
        self.output = output
        self.addresses = [addr for addr, excluded in ((V4, 'ipv6-only'), (V6, 'ipv4-only')) if family != excluded]
        self.mode = 'happy'
        self.lock = threading.Lock()
        self.events = []

    def log(self, family, protocol, peer, **fields):
        with self.lock:
            entry = dict(case=self.mode, family=family, protocol=protocol, peer=peer[0], **fields)
            self.events.append(entry)
            with (self.output / 'requests.jsonl').open('a') as stream:
                stream.write(json.dumps(entry) + '\n')

    def dns(self, query, family, peer, tcp):
        name, kind, question = decode_question(query)
        if name not in ('health.test', 'portal.health.test', 'compare.health.test'):
            return []
        mode = self.mode
        protocol = 'dns-tcp' if tcp else 'dns-udp'
        self.log(family, protocol, peer, name=name, kind=kind)
        if name == 'health.test' and mode == 'transport-fail':
            return []
        negative = name == 'health.test' and (mode == 'nxdomain' or mode == 'split' and family == 'ipv4')
        if negative:
            # A plausible answer to the wrong question must not hide NXDOMAIN.
            responses = [] if tcp else [answer(query, question, kind, wrong_question=True)]
            return responses + [answer(query, question, kind, rcode=3)]
        if not tcp and kind == 28:
            return [answer(query, question, kind, truncated=True)]
        wrong = [] if tcp else [answer(query, question, kind, rcode=3, wrong_question=True)]
        return wrong + [answer(query, question, kind)]

    def start(self, stack):
        fixture = self
        class Udp(socketserver.BaseRequestHandler):
            def handle(self):
                data, sock = self.request
                try:
                    for reply in fixture.dns(data, self.server.label, self.client_address, False):
                        sock.sendto(reply, self.client_address)
                except (ValueError, UnicodeError, OSError):
                    pass

        class TcpDns(socketserver.BaseRequestHandler):
            def handle(self):
                try:
                    self.request.settimeout(2)
                    size = struct.unpack('!H', recv_exact(self.request, 2))[0]
                    if size > 4096:
                        return
                    msg = recv_exact(self.request, size)
                    for reply in fixture.dns(msg, self.server.label, self.client_address, True):
                        self.request.sendall(struct.pack('!H', len(reply)) + reply)
                except (ValueError, UnicodeError, EOFError, OSError):
                    pass

        class Http(socketserver.BaseRequestHandler):
            def handle(self):
                try:
                    self.request.settimeout(3)
                    data = b''
                    while b'\r\n\r\n' not in data and len(data) < 4096:
                        chunk = self.request.recv(1024)
                        if not chunk:
                            return
                        data += chunk
                    line = data.split(b'\r\n')[0].decode('ascii', errors='replace')
                    fixture.log(self.server.label, 'http', self.client_address, request=line)
                    if fixture.mode == 'http-timeout':
                        time.sleep(4)
                        return
                    if fixture.mode == 'portal':
                        reply = b'HTTP/1.1 302 Found\r\nLocation: http://portal.health.test/login\r\nContent-Length: 0\r\nConnection: close\r\n\r\n'
                    elif fixture.mode in ('http-fail', 'upstream-fail'):
                        reply = b'HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n'
                    else:
                        reply = b'HTTP/1.1 204 No Content\r\nContent-Length: 0\r\nConnection: close\r\n\r\n'
                    self.request.sendall(reply)
                except OSError:
                    pass

        class TcpReachability(socketserver.BaseRequestHandler):
            def handle(self):
                fixture.log(self.server.label, 'tcp', self.client_address)

        for addr in self.addresses:
            label = 'ipv6' if ':' in addr else 'ipv4'
            for port, handler, transport in ((53, Udp, socketserver.ThreadingUDPServer),
                                             (53, TcpDns, socketserver.ThreadingTCPServer),
                                             (80, Http, socketserver.ThreadingTCPServer),
                                             (443, TcpReachability, socketserver.ThreadingTCPServer)):
                if self.mode in ('tcp-fail', 'upstream-fail') and port == 443:
                    continue
                class Server(transport):
                    address_family = socket.AF_INET6 if ':' in addr else socket.AF_INET
                    daemon_threads = True
                    allow_reuse_address = True
                server = stack.enter_context(Server((addr, port), handler))
                server.label = label
                threading.Thread(target=server.serve_forever, kwargs={'poll_interval': .05}, daemon=True).start()
                stack.callback(server.shutdown)


def configure_network(family):
    # Fail closed if the invocation is outside the newly created network namespace.
    interfaces = json.loads(subprocess.check_output(['ip', '-j', 'link']))
    if os.geteuid() != 0 or [i['ifname'] for i in interfaces] != ['lo']:
        raise RuntimeError('expected a new user/network namespace containing only loopback')
    subprocess.run(['ip', 'link', 'set', 'lo', 'up'], check=True)
    subprocess.run(['ip', 'tuntap', 'add', 'dev', 'sonar0', 'mode', 'tap'], check=True)
    if family != 'ipv6-only':
        subprocess.run(['ip', 'addr', 'add', V4 + '/24', 'dev', 'sonar0'], check=True)
    if family != 'ipv4-only':
        subprocess.run(['ip', '-6', 'addr', 'add', V6 + '/64', 'dev', 'sonar0', 'nodad'], check=True)
        subprocess.run(['ip', '-6', 'addr', 'add', 'fe80::1/64', 'dev', 'sonar0', 'nodad'], check=True)
    subprocess.run(['ip', 'link', 'set', 'sonar0', 'up'], check=True)
    for family_flag in ('-4', '-6'):
        if subprocess.check_output(['ip', family_flag, 'route', 'show', 'default']).strip():
            raise RuntimeError('external default route in fixture namespace')


def build_setup(output, anyelf):
    output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=output) as tmp:
        work = Path(tmp)
        (work / 'Cargo.toml').write_text(f'''[workspace]
[package]
name = "sonarreferencesetup"
version = "0.1.0"
edition = "2021"
[dependencies]
anyos_std = {{path = "{ROOT / 'libs/stdlib'}"}}
[[bin]]
name = "sonarreferencesetup"
path = "{Path(__file__).with_name('anysonar_reference_setup.rs').resolve()}"
''')
        target = output / 'setup-target'
        with (output / 'setup-build.log').open('w') as log:
            subprocess.run(['cargo', 'rustc', '--offline', '--release', '--manifest-path', work / 'Cargo.toml',
                            '--target-dir', target, '--target', ROOT / 'x86_64-anyos-user.json',
                            '-Zbuild-std=core,alloc', '-Zbuild-std-features=compiler-builtins-mem', '--',
                            f'-Clink-arg=-T{ROOT / "libs/stdlib/link.ld"}'], check=True, cwd=ROOT, stdout=log, stderr=subprocess.STDOUT)
        probe = output / 'sonarreferencesetup'
        subprocess.run([anyelf, 'bin', target / 'x86_64-anyos-user/release/sonarreferencesetup.elf', probe], check=True)
        return probe


def run(args):
    configure_network(args.family)
    args.output.mkdir(parents=True, exist_ok=True)
    output = args.output.resolve()
    base = args.base.resolve(strict=True)
    app = args.app.resolve(strict=True)
    kernel = args.kernel.resolve(strict=True)
    # Static IPv4 prevents DHCP retry from interfering with the reference run.
    interfaces = output / 'interfaces'
    static = 'iface eth0 static\n'
    if args.family != 'ipv6-only':
        static += ' address 10.72.0.10\n netmask 255.255.255.0\n gateway 10.72.0.1\n dns 10.72.0.1\n'
    if args.family != 'ipv4-only':
        static += ' ipv6_address fd72::10/64\n ipv6_gateway fd72::1\n ipv6_dns fd72::1\n'
    interfaces.write_text(static)
    files = [(app, '/System/bin/anysonartest'), (kernel, '/System/kernel.bin'),
             (interfaces, '/System/etc/network/interfaces'),
             (args.setup_bin.resolve(strict=True), '/System/bin/sonarreferencesetup')]
    disk = output / 'vm.qcow2'
    overlay(base, disk, files)
    inject_esp_kernel(base / 'anyos-uefi.img', disk, kernel)
    manifest = json.loads((base / 'manifest.json').read_text())
    (output / 'baseline.json').write_text(json.dumps(dict(
        baseline=manifest, family=args.family, cases=args.cases,
        injected={guest: hashlib.sha256(local.read_bytes()).hexdigest() for local, guest in files},
        network='private Linux user and network namespace, TAP only, no default route'), indent=2) + '\n')
    opts = SimpleNamespace(output=output, qemu='qemu-system-x86_64', ovmf='/usr/share/qemu/OVMF.fd',
                           host_gpu=None, netdev='tap,id=n0,ifname=sonar0,script=no,downscript=no')
    fixture = Fixture(output, args.family)
    with boot(opts, disk, fresh=True) as guest:
        loaded = re.search(rb'Found kernel:.*?\(0x([0-9A-Fa-f]+) bytes\)', (output / 'verify.log').read_bytes())
        if loaded is None or int(loaded[1], 16) != kernel.stat().st_size:
            raise RuntimeError('UEFI loaded unexpected kernel')
        result = guest.command('sonarreferencesetup')
        (output / 'setup.log').write_bytes(result)
        if b'SONAR_REFERENCE_SETUP_OK' not in result:
            raise RuntimeError('guest static network setup failed')
        for mode in args.cases:
            if mode == 'split' and args.family != 'dual':
                continue
            fixture.mode = mode
            with ExitStack() as stack:
                fixture.start(stack)
                command = 'anysonartest --health-reference-selftest ' + mode
                if args.family != 'dual':
                    command += ' --' + args.family
                result = guest.command(command, timeout=180)
                (output / f'{mode}.log').write_bytes(result)
                if b'SONAR_HEALTH_REFERENCE_OK' not in result or b'SONAR_HEALTH_REFERENCE_FAIL' in result:
                    raise RuntimeError(f'{args.family}/{mode} failed')
            if mode != 'cancel':
                for label in ('ipv4', 'ipv6'):
                    if args.family != 'dual' and args.family != label + '-only':
                        continue
                    events = [e for e in fixture.events if e['case'] == mode and e['family'] == label]
                    expected_peer = '10.72.0.10' if label == 'ipv4' else 'fd72::10'
                    if any(e['peer'] != expected_peer for e in events):
                        raise RuntimeError(f'{mode}/{label}: unexpected source address')
                    observed = {e['protocol'] for e in events}
                    health_queries = {e['kind'] for e in events if e.get('name') == 'health.test'}
                    if health_queries != {1, 28}:
                        raise RuntimeError(f'{mode}/{label}: missing health A/AAAA queries')
                    if 'dns-udp' not in observed or 'dns-tcp' not in observed and mode not in ('nxdomain', 'split', 'transport-fail'):
                        raise RuntimeError(f'{mode}/{label}: missing native DNS traffic')
                    if mode == 'local':
                        if observed & {'http', 'tcp'} or any(e.get('name') in ('portal.health.test', 'compare.health.test') for e in events):
                            raise RuntimeError(f'{mode}/{label}: external traffic despite disabled probes')
                        continue
                    if not any(e.get('request') in ('GET /generate_204 HTTP/1.1', 'GET /generate_204 HTTP/1.0') for e in events):
                        raise RuntimeError(f'{mode}/{label}: missing native HTTP traffic')
                    if mode not in ('tcp-fail', 'upstream-fail') and 'tcp' not in observed:
                        raise RuntimeError(f'{mode}/{label}: missing native TCP traffic')
            print(f'PASS {args.family}/{mode}', flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ('base', 'kernel', 'app', 'output'):
        parser.add_argument('--' + arg, type=Path, required=True)
    parser.add_argument('--setup-bin', type=Path, help='reuse a compiled native setup probe')
    parser.add_argument('--family', choices=FAMILIES, default='dual')
    parser.add_argument('--cases', nargs='+', choices=CASES, default=list(CASES))
    args = parser.parse_args()
    # Re-exec once in an isolated network namespace; the only external device
    # opened by QEMU is a newly created private TAP. No uplink joins the namespace.
    if os.environ.get('ANYSONAR_REFERENCE_NAMESPACE') != '1':
        env = dict(os.environ, ANYSONAR_REFERENCE_NAMESPACE='1')
        command = ['unshare', '-Urn', sys.executable, str(Path(__file__).resolve()), *sys.argv[1:]]
        if args.setup_bin is None:
            probe = build_setup(args.output.resolve(), args.base.resolve() / 'buildsystem/anyelf')
            command += ['--setup-bin', str(probe)]
        subprocess.run(command, env=env, check=True)
        return
    run(args)


if __name__ == '__main__':
    main()
