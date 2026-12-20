"""Native anySonar speed/subnet/security acceptance on a private baseline overlay."""
import argparse
import json
from pathlib import Path
import socketserver
import sys
import threading
from types import SimpleNamespace
from anysonar_speed_endpoint import Handler, ThreadingHTTPServer
REPO = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(REPO / 'tests/compat'))
from common_base import overlay
from overlay_files import inject_esp_kernel
from linux_gui import boot

class Peer(socketserver.BaseRequestHandler):
    def handle(self):
        self.request.settimeout(30)
        def receive(count):
            while count:
                data = self.request.recv(min(count,65536))
                if not data:
                    raise ConnectionError('short peer input')
                count -= len(data)
        try:
            greeting = b''
            while len(greeting) < 8:
                data = self.request.recv(8-len(greeting))
                if not data:
                    return
                greeting += data
            if greeting != b'ASONAR01':
                return
            self.request.sendall(greeting)
            for count in [65536, 32*1024*1024]:
                receive(count)
                block = b'\xa7'*65536
                for _ in range(count//len(block)):
                    self.request.sendall(block)
        except (TimeoutError, ConnectionError, OSError):
            pass

class PeerServer(socketserver.ThreadingTCPServer):
    allow_reuse_address = True
    daemon_threads = True

def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--base',type=Path,required=True)
    parser.add_argument('--kernel',type=Path,required=True)
    parser.add_argument('--app',type=Path,required=True)
    parser.add_argument('--output',type=Path,required=True)
    args=parser.parse_args();args.output.mkdir(parents=True,exist_ok=True)
    http=ThreadingHTTPServer(('127.0.0.1',0),Handler)
    # Peer port is immediately after the explicit HTTP endpoint.
    peer=PeerServer(('127.0.0.1',http.server_port+1),Peer)
    for server in [http,peer]:threading.Thread(target=server.serve_forever,daemon=True).start()
    try:
        base=args.base.resolve(strict=True)
        manifest=json.loads((base/'manifest.json').read_text())
        (args.output/'baseline.json').write_text(json.dumps(manifest,indent=2)+'\n')
        disk=args.output/'vm.qcow2'
        overlay(base,disk,[(args.kernel.resolve(),'/System/kernel.bin'),(args.app.resolve(),'/System/bin/anysonartest')])
        inject_esp_kernel(base/'anyos-uefi.img',disk,args.kernel.resolve())
        options=SimpleNamespace(output=args.output,qemu='qemu-system-x86_64',ovmf='/usr/share/qemu/OVMF.fd',host_gpu=None,ipv6_only=False)
        with boot(options,disk,fresh=True,online=True) as guest:
            result=guest.command(f'anysonartest --speed-selftest http://10.0.2.2:{http.server_port}/',timeout=240)
            (args.output/'result.log').write_bytes(result)
            required=[b'SONAR_SUBNET_OK',b'SONAR_SECURITY_OK',b'SONAR_FS_OK',b'SONAR_HTTP_OK',b'SONAR_PEER_OK',b'SONAR_SPEED_ACCEPTANCE_OK']
            for marker in required:
                if marker not in result:raise RuntimeError('Missing '+marker.decode())
            print('PASS native subnet/security/filesystem/HTTP4/LAN4 acceptance')
    finally:
        http.shutdown();http.server_close();peer.shutdown();peer.server_close()
if __name__=='__main__':main()
