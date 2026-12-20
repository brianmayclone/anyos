"""Isolated SMB enumeration and mounted file roundtrip against Impacket."""
import argparse,json,os,socket,subprocess,sys,time
from pathlib import Path
from types import SimpleNamespace
ROOT=Path(__file__).resolve().parents[2]
sys.path.insert(0,str(ROOT/'tests/compat'))
from common_base import overlay
from overlay_files import inject_esp_kernel
from linux_gui import boot

def main():
 p=argparse.ArgumentParser(description=__doc__);p.add_argument('--auth',action='store_true');p.add_argument('--login',action='store_true');p.add_argument('--compositor',type=Path);p.add_argument('--base',type=Path,default=ROOT/'build/common-base/clean');p.add_argument('--output',type=Path,required=True);p.add_argument('--kernel',type=Path,required=True);p.add_argument('--app',type=Path,required=True);a=p.parse_args();a.auth=a.auth or a.login;a.output=a.output.resolve();a.output.mkdir(parents=True,exist_ok=True)
 share=a.output/'share';share.mkdir(exist_ok=True)
 listener=socket.socket();listener.bind(('127.0.0.1',0));port=listener.getsockname()[1];listener.close()
 server=a.output/'server.py';server.write_text('from impacket.smbserver import SimpleSMBServer\nimport sys\ns=SimpleSMBServer(listenAddress="127.0.0.1",listenPort=int(sys.argv[1]));s.addShare("DATA",sys.argv[2]);s.setSMB2Support(True)\nif len(sys.argv)>3:\n from impacket.ntlm import compute_lmhash,compute_nthash\n s.addCredential("sonar-test",0,compute_lmhash("local-test-fixture").hex(),compute_nthash("local-test-fixture").hex())\ns.start()\n')
 relay=a.output/'relay.py';relay.write_text('import socket,sys,threading\ns=socket.create_connection(("127.0.0.1",int(sys.argv[1])))\ndef send():\n while True:\n  b=sys.stdin.buffer.read1(65536)\n  if not b:break\n  s.sendall(b)\n s.shutdown(socket.SHUT_WR)\nthreading.Thread(target=send,daemon=True).start()\nwhile True:\n b=s.recv(65536)\n if not b:break\n sys.stdout.buffer.write(b);sys.stdout.buffer.flush()\n')
 env=os.environ.copy();env['PYTHONPATH']=str(ROOT/'build/anysonar-test-deps')
 with (a.output/'server.log').open('w')as log:
  service=subprocess.Popen([sys.executable,str(server),str(port),str(share)]+(['auth']if a.auth else[]),stdout=log,stderr=subprocess.STDOUT,env=env)
  try:
   for _ in range(100):
    try:
     with socket.create_connection(('127.0.0.1',port),timeout=.1):break
    except OSError:time.sleep(.1)
   else:raise RuntimeError('SMB fixture failed to start')
   base=a.base.resolve();disk=a.output/'vm.qcow2';overlay(base,disk,[(a.kernel.resolve(),'/System/kernel.bin'),(a.app.resolve(),'/Applications/anysonar.app/anysonar')]+([(a.compositor.resolve(),'/System/compositor/compositor')]if a.compositor else[]));inject_esp_kernel(base/'anyos-uefi.img',disk,a.kernel.resolve())
   (a.output/'baseline.json').write_text((base/'manifest.json').read_text())
   args=SimpleNamespace(output=a.output,qemu='qemu-system-x86_64',ovmf='/usr/share/qemu/OVMF.fd',host_gpu=None,guestfwd=f'tcp:10.0.2.100:445-cmd:{sys.executable} {relay} {port}')
   if a.login:
    if not a.compositor:raise RuntimeError('--login requires --compositor')
    args.persistent_overlay=True
    with boot(args,disk,fresh=True,online=True)as vm:
     vm.key('alt-r');vm.wait(rb'first_present tid=[\s\S]{0,256}?size=580x64\b');time.sleep(.3);vm.enter('anysonar')
     launched=vm.wait(rb"PERM_NEEDED for |spawn: '/Applications/anysonar.app' -> T(\d+) ")
     if b'PERM_NEEDED for 'in launched:
      vm.wait(rb'\[permdialog\] entering event loop',12);time.sleep(.7);vm.key('ret')
      vm.wait(rb"spawn: '/Applications/anysonar.app' -> T(\d+) ")
     time.sleep(2)
     vm.open_terminal()
     result=vm.command('/applications/anysonar.app/anysonar --nas-auto-launch-setup',timeout=90)
     if b'ANYSONAR_AUTO_SETUP_OK'not in result:raise RuntimeError('Login setup failed')
     vm.command('sync',timeout=30)
    (a.output/'verify.log').rename(a.output/'setup.log')
    with boot(args,disk,fresh=False,online=True)as vm:
     result=vm.command('/applications/anysonar.app/anysonar --nas-auto-verify',timeout=90)
     if b'ANYSONAR_AUTO_LOGIN_OK'not in result:raise RuntimeError('Login reconnect failed')
    print('PASS persisted login reconnect, keyring retrieval and mounted file I/O')
   else:
    with boot(args,disk,fresh=True,online=True)as vm:
     result=vm.command('/applications/anysonar.app/anysonar '+('--nas-auth-selftest'if a.auth else'--nas-selftest'),timeout=120)
     if b'ANYSONAR_NAS_OK'not in result:raise RuntimeError('NAS self-test failed')
    print('PASS SMB enumeration, write/read, statfs and unmount')
  finally:
   service.terminate();service.wait(timeout=10)
if __name__=='__main__':main()
