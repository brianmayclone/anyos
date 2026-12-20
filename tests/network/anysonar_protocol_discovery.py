"""Native file/storage protocol discovery against isolated bounded fixtures."""
import argparse,json,socket,struct,sys,threading,time,queue,ssl,subprocess
from pathlib import Path
from types import SimpleNamespace
ROOT=Path(__file__).resolve().parents[2]
sys.path.insert(0,str(ROOT/'tests/compat'))
from common_base import overlay
from overlay_files import inject_esp_kernel
from linux_gui import boot

def exact(s,n):
 b=b''
 while len(b)<n:
  p=s.recv(n-len(b))
  if not p:raise EOFError()
  b+=p
 return b

def fragmented(s,b):
 for pos in range(0,len(b),37):s.sendall(b[pos:pos+37])
def iscsi(s,calls):
 stat=0
 while True:
  h=exact(s,48);n=int.from_bytes(h[5:8],'big');data=exact(s,(n+3)&~3)[:n];op=h[0]&63
  r=bytearray(48);r[16:20]=h[16:20];r[24:28]=stat.to_bytes(4,'big');stat+=1;r[28:32]=(1).to_bytes(4,'big');r[32:36]=(16).to_bytes(4,'big');body=b''
  if op==3:
   assert b'SessionType=Discovery\0'in data or h[1]&12==4
   calls.append('iscsi-login');r[0]=0x23;r[1]=h[1];r[8:16]=h[8:16]
  elif op==4:
   assert data==b'SendTargets=All\0';calls.append('sendtargets');r[0]=0x24;r[1]=0x80;body=b'TargetName=iqn.2026-01.org.anyos:fixture\0TargetAddress=10.0.2.110:3260,1\0';r[20:24]=b'\xff'*4
  elif op==6:r[0]=0x26;r[1]=0x80
  else:raise ValueError('unexpected iscsi opcode')
  r[5:8]=len(body).to_bytes(3,'big');fragmented(s,r+body+b'\0'*((-len(body))%4))
  if op==6:return

def nvme(s,calls):
 ic=exact(s,128);assert ic[0]==0 and ic[2]==128
 r=bytearray(128);r[0]=1;r[2]=128;r[4:8]=(128).to_bytes(4,'little');r[12:16]=(65536).to_bytes(4,'little');fragmented(s,r);calls.append('nvme-ic')
 while True:
  h=exact(s,8);n=int.from_bytes(h[4:8],'little');assert h[0]==4 and 72<=n<=131072
  body=exact(s,n-8);c=body[:64];cid=c[2:4]
  if c[0]==0x7f and c[4]==1:
   assert b'nqn.2014-08.org.nvmexpress.discovery'in body[64:];calls.append('nvme-connect')
  elif c[0]==0x7f:assert c[4]==0;calls.append('nvme-enable')
  elif c[0]==2:
   assert c[40]==0x70;calls.append('nvme-log');size=(int.from_bytes(c[42:44],'little')+1)*4
   log=bytearray(2048);log[8:16]=(1).to_bytes(8,'little');log[1024]=3;log[1025]=1;log[1026]=2
   for off,text in [(1056,b'4420'),(1280,b'nqn.2026-01.org.anyos:fixture'),(1536,b'10.0.2.110')]:log[off:off+len(text)]=text
   p=bytearray(24);p[0]=7;p[1]=4;p[2]=24;p[3]=24;p[4:8]=(24+size).to_bytes(4,'little');p[8:10]=cid;p[16:20]=size.to_bytes(4,'little');fragmented(s,p+log[:size])
  else:raise ValueError('unexpected nvme command')
  p=bytearray(24);p[0]=5;p[2]=24;p[4:8]=(24).to_bytes(4,'little');p[20:22]=cid;fragmented(s,p)

DATA=queue.Queue()
TLS=None
def ftp_data(s,calls):
 event=threading.Event();DATA.put((s,event));event.wait(20)
def ftp(s,calls):
 fragmented(s,b'220 fixture FTP\r\n');f=s.makefile('rb');secure=False
 while True:
  line=f.readline(4096)
  if not line:return
  verb=line.split(b' ')[0].decode().strip().upper();calls.append('ftp-'+verb)
  if verb=='FEAT':fragmented(s,b'211-Features\r\n AUTH TLS\r\n211 End\r\n')
  elif verb=='AUTH':
   s.sendall(b'234 TLS ready\r\n');f.close();s=TLS.wrap_socket(s,server_side=True);f=s.makefile('rb');secure=True
  elif verb=='USER':s.sendall(b'331 Password\r\n')
  elif verb=='PASS':s.sendall(b'230 Logged in\r\n')
  elif verb in ('PBSZ','PROT'):s.sendall(b'200 OK\r\n')
  elif verb=='CWD':s.sendall(b'250 OK\r\n')
  elif verb=='EPSV':s.sendall(b'229 Entering Extended Passive Mode (|||21000|)\r\n')
  elif verb=='MLSD':
   s.sendall(b'150 Listing\r\n');data,event=DATA.get(timeout=8)
   try:
    if secure:data=TLS.wrap_socket(data,server_side=True)
    fragmented(data,b'type=dir; docs\r\ntype=file;size=12; hello.txt\r\n')
    if secure:
     try:data.unwrap()
     except OSError:pass
   finally:data.close();event.set()
   s.sendall(b'226 Complete\r\n');calls.append('ftps-list'if secure else'ftp-list')
  elif verb=='QUIT':s.sendall(b'221 Bye\r\n');return
  else:s.sendall(b'500 Unsupported\r\n')
def dav(s,calls):
 req=b''
 while b'\r\n\r\n'not in req:
  part=s.recv(4096)
  if not part:return
  req+=part
  if len(req)>16384:raise ValueError('headers too large')
 assert req.startswith((b'OPTIONS ',b'PROPFIND '));calls.append('dav')
 if req.startswith(b'PROPFIND '):
  calls.append('dav-list');body=b'<D:multistatus xmlns:D="DAV:"><D:response><D:href>/docs/</D:href></D:response><D:response><D:href>/hello&amp;world</D:href></D:response></D:multistatus>'
  chunks=[body[:43],body[43:]];wire=b''.join(hex(len(c))[2:].encode()+b'\r\n'+c+b'\r\n'for c in chunks)+b'0\r\n\r\n'
  fragmented(s,b'HTTP/1.1 207 Multi-Status\r\nDAV: 1, 2\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n'+wire)
 else:fragmented(s,b'HTTP/1.1 200 OK\r\nDAV: 1, 2\r\nContent-Length: 0\r\nConnection: close\r\n\r\n')
def dav_tls(s,calls):
 with TLS.wrap_socket(s,server_side=True)as secure:dav(secure,calls)
def main():
 p=argparse.ArgumentParser(description=__doc__)
 for name in ['base','kernel','app','output']:p.add_argument('--'+name,type=Path,required=True)
 a=p.parse_args();a.output=a.output.resolve();a.output.mkdir(parents=True,exist_ok=True);calls=[];errors=[];listeners=[]
 global TLS
 cert=a.output/'fixture-cert.pem';key=a.output/'fixture-key.pem'
 subprocess.run(['openssl','req','-x509','-newkey','rsa:2048','-nodes','-days','2','-subj','/CN=10.0.2.110','-addext','subjectAltName=IP:10.0.2.110','-addext','basicConstraints=critical,CA:TRUE','-keyout',str(key),'-out',str(cert)],check=True,stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
 TLS=ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER);TLS.load_cert_chain(cert,key)
 def serve(listener,handler):
  def client(s):
   with s:
    s.settimeout(8)
    try:handler(s,calls)
    except (EOFError,ssl.SSLError,ConnectionResetError,BrokenPipeError):pass
    except Exception as e:errors.append(repr(e))
  while True:
   try:s,_=listener.accept()
   except OSError:return
   threading.Thread(target=client,args=(s,),daemon=True).start()
 relay=a.output/'relay.py';relay.write_text('import socket,sys,threading\ns=socket.create_connection(("127.0.0.1",int(sys.argv[1])))\ndef send():\n while True:\n  b=sys.stdin.buffer.read1(65536)\n  if not b:break\n  s.sendall(b)\n s.shutdown(socket.SHUT_WR)\nthreading.Thread(target=send,daemon=True).start()\nwhile True:\n b=s.recv(65536)\n if not b:break\n sys.stdout.buffer.write(b);sys.stdout.buffer.flush()\n')
 forwards=[]
 for port,handler in [(21,ftp),(80,dav),(443,dav_tls),(21000,ftp_data),(3260,iscsi),(8009,nvme)]:
  s=socket.socket();s.bind(('127.0.0.1',0));s.listen();listeners.append(s);threading.Thread(target=serve,args=(s,handler),daemon=True).start();forwards.append(f'tcp:10.0.2.110:{port}-cmd:{sys.executable} {relay} {s.getsockname()[1]}')
 s=socket.socket();s.bind(('127.0.0.1',0));s.listen();listeners.append(s)
 def wrong_host(peer,calls):
  calls.append('wronghost-tls');dav_tls(peer,calls)
 threading.Thread(target=serve,args=(s,wrong_host),daemon=True).start();forwards.append(f'tcp:10.0.2.111:443-cmd:{sys.executable} {relay} {s.getsockname()[1]}')
 try:
  base=a.base.resolve();disk=a.output/'vm.qcow2';overlay(base,disk,[(a.kernel.resolve(),'/System/kernel.bin'),(a.app.resolve(),'/Applications/anysonar.app/anysonar'),(cert.resolve(),'/System/etc/ssl/certs/ca-certificates.crt')]);inject_esp_kernel(base/'anyos-uefi.img',disk,a.kernel.resolve());(a.output/'baseline.json').write_text((base/'manifest.json').read_text())
  opts=SimpleNamespace(output=a.output,qemu='qemu-system-x86_64',ovmf='/usr/share/qemu/OVMF.fd',host_gpu=None,guestfwd=',guestfwd='.join(forwards))
  with boot(opts,disk,fresh=True,online=True)as vm:
   result=vm.command('/applications/anysonar.app/anysonar --protocol-discovery-selftest',timeout=180)
   assert b'ANYSONAR_PROTOCOL_DISCOVERY_OK'in result,'native selftest failed'
  assert not errors,errors
  assert all(c in calls for c in ['sendtargets','nvme-log','dav','ftp-list','ftps-list','wronghost-tls']),calls
  assert calls.count('dav-list')==2,calls
  (a.output/'calls.json').write_text(json.dumps(calls,indent=2));print('PASS native FTP/WebDAV/iSCSI/NVMeTCP discovery')
 finally:
  for s in listeners:s.close()
if __name__=='__main__':main()
