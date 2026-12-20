"""Native certificate-tool acceptance against an isolated TLS fixture."""
import argparse
import json
from pathlib import Path
import socketserver
import ssl
import subprocess
import sys
import tempfile
import threading
from types import SimpleNamespace
REPO=Path(__file__).resolve().parents[2]
sys.path.insert(0,str(REPO/'tests/compat'))
from common_base import overlay
from overlay_files import inject_esp_kernel
from linux_gui import boot

def run(args,cwd):
    subprocess.run(args,cwd=cwd,check=True,stdout=subprocess.PIPE,stderr=subprocess.PIPE)

class Server(socketserver.ThreadingTCPServer):
    allow_reuse_address=True
    daemon_threads=True
class Handler(socketserver.BaseRequestHandler):
    def handle(self):
        try:
            self.request.settimeout(10)
            with self.server.context.wrap_socket(self.request,server_side=True) as stream:
                stream.recv(1)
        except (ssl.SSLError,OSError):
            pass

def main():
    p=argparse.ArgumentParser(description=__doc__)
    for key in ['base','kernel','app','output']:p.add_argument('--'+key,type=Path,required=True)
    args=p.parse_args();args.output.mkdir(parents=True,exist_ok=True)
    with tempfile.TemporaryDirectory(prefix='sonar-tls-') as temp:
        work=Path(temp)
        run(['openssl','req','-x509','-newkey','rsa:2048','-nodes','-subj','/CN=SonarRoot','-keyout','ca.key','-out','ca.pem','-days','2'],work)
        run(['openssl','req','-newkey','rsa:2048','-nodes','-subj','/CN=SonarIntermediate','-keyout','intermediate.key','-out','intermediate.csr'],work)
        (work/'intermediate.ext').write_text('basicConstraints=critical,CA:TRUE\nkeyUsage=critical,keyCertSign,cRLSign\n')
        run(['openssl','x509','-req','-in','intermediate.csr','-CA','ca.pem','-CAkey','ca.key','-CAcreateserial','-out','intermediate.pem','-days','1','-extfile','intermediate.ext'],work)
        run(['openssl','req','-newkey','rsa:2048','-nodes','-subj','/CN=localhost','-keyout','leaf.key','-out','leaf.csr'],work)
        (work/'leaf.ext').write_text('subjectAltName=DNS:localhost\nbasicConstraints=CA:FALSE\nkeyUsage=digitalSignature,keyEncipherment\nextendedKeyUsage=serverAuth\n')
        run(['openssl','x509','-req','-in','leaf.csr','-CA','intermediate.pem','-CAkey','intermediate.key','-CAcreateserial','-out','leaf.pem','-days','1','-extfile','leaf.ext'],work)
        (work/'chain.pem').write_bytes((work/'leaf.pem').read_bytes()+(work/'intermediate.pem').read_bytes())
        context=ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        context.minimum_version=ssl.TLSVersion.TLSv1_2
        context.maximum_version=ssl.TLSVersion.TLSv1_2
        context.load_cert_chain(work/'chain.pem',work/'leaf.key')
        with Server(('127.0.0.1',0),Handler) as server:
            server.context=context
            threading.Thread(target=server.serve_forever,daemon=True).start()
            try:
                base=args.base.resolve(strict=True)
                (args.output/'baseline.json').write_text((base/'manifest.json').read_text())
                disk=args.output/'vm.qcow2'
                overlay(base,disk,[(args.kernel.resolve(),'/System/kernel.bin'),(args.app.resolve(),'/System/bin/anysonartest'),(work/'ca.pem','/System/etc/sonar-test-ca.pem')])
                inject_esp_kernel(base/'anyos-uefi.img',disk,args.kernel.resolve())
                options=SimpleNamespace(output=args.output,qemu='qemu-system-x86_64',ovmf='/usr/share/qemu/OVMF.fd',host_gpu=None,ipv6_only=False)
                with boot(options,disk,fresh=True,online=True) as guest:
                    result=guest.command(f'anysonartest --tools-selftest 10.0.2.2:{server.server_address[1]} /System/etc/sonar-test-ca.pem',timeout=90)
                    (args.output/'result.log').write_bytes(result)
                    if b'TOOLS_SELFTEST_OK' not in result:raise RuntimeError('Native TLS fixture acceptance failed')
                    print('PASS native TLS intermediate chain, wrong hostname and expiry validation')
            finally:
                server.shutdown()
if __name__=='__main__':main()
