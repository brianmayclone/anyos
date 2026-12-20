"""Native mixed SMB/NFS range discovery against disposable local services."""
import argparse, os, re, socket, struct, subprocess, sys, threading, time
from pathlib import Path
from types import SimpleNamespace
ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT/'tests/compat'))
from common_base import overlay
from overlay_files import inject_esp_kernel
from linux_gui import boot
from qmp_mouse import pointer

def word(n): return struct.pack('!I', n)
def opaque(s):
    b=s.encode(); return word(len(b))+b+b'\0'*((-len(b))%4)
def exact(s,n):
    data=b''
    while len(data)<n:
        b=s.recv(n-len(data))
        if not b: raise EOFError()
        data+=b
    return data

def rpc_service(listener, mountport, calls):
    def client(s):
        with s:
            s.settimeout(5)
            try:
                while True:
                    header=struct.unpack('!I',exact(s,4))[0]
                    if not header&0x80000000 or header&0x7fffffff>65536: return
                    request=exact(s,header&0x7fffffff)
                    xid,kind,rpc,program,version,procedure=struct.unpack('!6I',request[:24])
                    calls.append((program,version,procedure))
                    if (program,procedure)==(100000,3): payload=word(mountport)
                    elif program==100005 and procedure==5:
                        payload=word(1)+opaque('/exports/docs')+word(0)+word(0)
                    else: payload=word(0)
                    reply=word(xid)+word(1)+word(0)+word(0)+word(0)+word(0)+payload
                    # Exercise record reassembly across three RPC fragments.
                    parts=[reply[:7],reply[7:19],reply[19:]]
                    for i,part in enumerate(parts):
                        s.sendall(word((0x80000000 if i==len(parts)-1 else 0)|len(part))+part)
            except (OSError,EOFError,ValueError,struct.error): pass
    while True:
        try:s,_=listener.accept()
        except OSError:return
        threading.Thread(target=client,args=(s,),daemon=True).start()

def main():
    p=argparse.ArgumentParser(description=__doc__)
    for name in ['base','kernel','app','output']:p.add_argument('--'+name,type=Path,required=True)
    p.add_argument('--ui',action='store_true')
    a=p.parse_args();a.output=a.output.resolve();a.output.mkdir(parents=True,exist_ok=True)
    share=a.output/'share';share.mkdir(exist_ok=True)
    server=a.output/'smb.py'
    server.write_text('from impacket.smbserver import SimpleSMBServer\nimport sys\ns=SimpleSMBServer(listenAddress="127.0.0.1",listenPort=int(sys.argv[1]));s.addShare("DATA",sys.argv[2]);s.setSMB2Support(True);s.start()\n')
    relay=a.output/'relay.py'
    relay.write_text('import socket,sys,threading\ns=socket.create_connection(("127.0.0.1",int(sys.argv[1])))\ndef send():\n while True:\n  b=sys.stdin.buffer.read1(65536)\n  if not b:break\n  s.sendall(b)\n s.shutdown(socket.SHUT_WR)\nthreading.Thread(target=send,daemon=True).start()\nwhile True:\n b=s.recv(65536)\n if not b:break\n sys.stdout.buffer.write(b);sys.stdout.buffer.flush()\n')
    listeners=[]
    for _ in range(3):
        s=socket.socket();s.bind(('127.0.0.1',0));s.listen();listeners.append(s)
    ports=[s.getsockname()[1]for s in listeners];listeners[0].close();calls=[]
    for s in listeners[1:]:threading.Thread(target=rpc_service,args=(s,20048,calls),daemon=True).start()
    env=os.environ.copy();env['PYTHONPATH']=str(ROOT/'build/anysonar-test-deps')
    with (a.output/'smb.log').open('w')as log:
        proc=subprocess.Popen([sys.executable,str(server),str(ports[0]),str(share)],env=env,stdout=log,stderr=subprocess.STDOUT)
        try:
            for _ in range(100):
                try:
                    with socket.create_connection(('127.0.0.1',ports[0]),timeout=.1):break
                except OSError:time.sleep(.1)
            else:raise RuntimeError('SMB fixture unavailable')
            base=a.base.resolve();disk=a.output/'vm.qcow2'
            overlay(base,disk,[(a.kernel.resolve(),'/System/kernel.bin'),(a.app.resolve(),'/Applications/anysonar.app/anysonar')]);inject_esp_kernel(base/'anyos-uefi.img',disk,a.kernel.resolve())
            (a.output/'baseline.json').write_text((base/'manifest.json').read_text())
            forwards=[]
            for ip,port,local in [('10.0.2.100',445,ports[0]),('10.0.2.101',111,ports[1]),('10.0.2.101',20048,ports[2])]:
                forwards.append(f'tcp:{ip}:{port}-cmd:{sys.executable} {relay} {local}')
            opts=SimpleNamespace(output=a.output,qemu='qemu-system-x86_64',ovmf='/usr/share/qemu/OVMF.fd',host_gpu=None,guestfwd=',guestfwd='.join(forwards))
            with boot(opts,disk,fresh=True,online=True,qmp=a.output/"qmp.sock")as vm:
                result=vm.command('/applications/anysonar.app/anysonar --drive-discovery-selftest',timeout=180)
                if b'ANYSONAR_DISCOVERY_OK'not in result:raise RuntimeError('Mixed range discovery failed')
                if a.ui:
                    vm.enter('/Applications/anysonar.app/anysonar --page 8')
                    r=vm.wait(rb"spawn: '/Applications/anysonar.app/anysonar' -> T(\d+) ")
                    tid=re.findall(rb"spawn: '/Applications/anysonar.app/anysonar' -> T(\d+) ",r)[-1]
                    vm.wait(rb'first_present tid='+tid+rb'\b',25);time.sleep(2)
                    with pointer(vm,str(a.output/'qmp.sock'))as mouse:
                        mouse((450,165),'left-down','left-up')
                        vm.key('ctrl-a');vm.enter('10.0.2.100-102')
                        mouse((790,165),'left-down','left-up');time.sleep(14)
                        mouse((850,500),*['wheel-down']*7);time.sleep(1)
                        vm.send(f'screendump "{a.output/"discovery-results.ppm"}"')
                        mouse((480,288),'left-down','left-up',*['wheel-up']*7);time.sleep(1)
                        vm.send(f'screendump "{a.output/"discovery-selected.ppm"}"')

            assert any(c[0]==100005 and c[2]==5 for c in calls),calls
            print('PASS native mixed range SMB shares and NFS exports')
        finally:
            proc.terminate();proc.wait(timeout=10)
            for s in listeners[1:]:s.close()
if __name__=='__main__':main()
