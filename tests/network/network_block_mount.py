"""Disposable network block targets and native filesystem roundtrip acceptance."""
import argparse,json,socket,struct,sys,threading,subprocess,hashlib,os,time,re
from pathlib import Path
from types import SimpleNamespace
ROOT=Path(__file__).resolve().parents[2];sys.path.insert(0,str(ROOT/'tests/compat'))
from common_base import overlay
from overlay_files import inject_esp_kernel
from linux_gui import boot
from qmp_mouse import pointer

def exact(s,n):
 b=bytearray()
 while len(b)<n:
  p=s.recv(n-len(b))
  if not p:raise EOFError()
  b.extend(p)
 return bytes(b)
def fragmented(s,b):
 for p in range(0,len(b),997):s.sendall(b[p:p+997])
class Disk:
 def __init__(self,path):self.path=path;self.lock=threading.Lock();self.sectors=path.stat().st_size//512;self.writes=0;self.flushes=0
 def read(self,lba,n):
  assert lba+n<=self.sectors
  with self.lock,self.path.open('rb')as f:f.seek(lba*512);return f.read(n*512)
 def write(self,lba,b):
  assert len(b)%512==0 and lba+len(b)//512<=self.sectors
  with self.lock,self.path.open('r+b')as f:f.seek(lba*512);f.write(b);f.flush();self.writes+=1

def flush_disk(d):
 with d.lock,d.path.open('r+b')as f:f.flush();os.fsync(f.fileno());d.flushes+=1

def iscsi(s,d):
 stat=0
 def reply(h,op,flags=128,data=b''):
  nonlocal stat
  r=bytearray(48);r[0]=op;r[1]=flags;r[16:20]=h[16:20];r[24:28]=stat.to_bytes(4,'big');stat+=int(op!=0x31);r[28:32]=(int.from_bytes(h[24:28],'big')+1).to_bytes(4,'big');r[32:36]=(100000).to_bytes(4,'big');r[5:8]=len(data).to_bytes(3,'big');return r
 while True:
  h=exact(s,48);assert int.from_bytes(h[28:32],'big')==stat; n=int.from_bytes(h[5:8],'big');body=exact(s,(n+3)&~3)[:n];op=h[0]&63
  if op==3:
   assert b'SessionType=Normal\0'in body or h[1]&12==4,body
   if h[1]&12==0:assert b'TargetName=iqn.2026-01.org.anyos:fixture\0'in body
   keys=b'MaxRecvDataSegmentLength=4096\0' if h[1]&12==4 else b''
   r=reply(h,0x23,h[1],keys);r[8:16]=h[8:16];fragmented(s,r+keys+b'\0'*((-len(keys))%4))
  elif op==6:return
  elif op==1:
   c=h[32:48];length=int.from_bytes(h[20:24],'big')
   if c[0]==0x9e:data=(d.sectors-1).to_bytes(8,'big')+(512).to_bytes(4,'big')+bytes(20)
   elif c[0]==0x88:
    if getattr(d,'disconnect_read',False):d.faults+=1;return
    data=d.read(int.from_bytes(c[2:10],'big'),int.from_bytes(c[10:14],'big'))
   elif c[0]==0x8a:
    r=reply(h,0x31);r[20:24]=(1).to_bytes(4,'big');r[44:48]=length.to_bytes(4,'big');fragmented(s,r);data=bytearray()
    while len(data)<length:
     dh=exact(s,48);size=int.from_bytes(dh[5:8],'big');assert dh[0]&63==5 and dh[16:20]==h[16:20] and dh[20:24]==(1).to_bytes(4,'big') and dh[8:16]==h[8:16] and size<=4096 and int.from_bytes(dh[36:40],'big')==len(data)//4096 and bool(dh[1]&128)==(len(data)+size==length) and int.from_bytes(dh[40:44],'big')==len(data);data.extend(exact(s,(size+3)&~3)[:size])
    d.write(int.from_bytes(c[2:10],'big'),data);fragmented(s,reply(h,0x21));continue
   elif c[0]in(0x91,0x35):
    if getattr(d,'flush_fault',False):d.faults+=1;r=reply(h,0x21);r[3]=2;fragmented(s,r)
    else:flush_disk(d);fragmented(s,reply(h,0x21))
    continue
   else:raise AssertionError(('SCSI opcode',c[0]))
   assert len(data)==length
   r=reply(h,0x25,0x81,data);fragmented(s,r+data+b'\0'*((-len(data))%4))
  else:raise AssertionError(('iscsi opcode',op))
def nvme(s,d):
 ic=exact(s,128);assert ic[0]==0 and ic[2]==128
 r=bytearray(128);r[0]=1;r[2]=128;r[4:8]=(128).to_bytes(4,'little');r[12:16]=(65536).to_bytes(4,'little');fragmented(s,r)
 def complete(cid,result=0,status=0):
  r=bytearray(24);r[0]=5;r[2]=24;r[4:8]=(24).to_bytes(4,'little');r[8:12]=result.to_bytes(4,'little');r[20:22]=cid;r[22:24]=(status<<1).to_bytes(2,'little');fragmented(s,r)
 def send_data(cid,data):
  r=bytearray(24);r[0]=7;r[1]=4;r[2]=24;r[3]=24;r[4:8]=(24+len(data)).to_bytes(4,'little');r[8:10]=cid;r[16:20]=len(data).to_bytes(4,'little');fragmented(s,r+data);complete(cid)
 while True:
  h=exact(s,8);n=int.from_bytes(h[4:8],'little');assert h[0]==4 and 72<=n<=131072
  b=exact(s,n-8);c=b[:64];cid=c[2:4];op=c[0]
  if op==0x7f:
   if c[4]==1:
    assert n==1096 and int.from_bytes(c[42:44],'little')in(0,1) and b'nqn.2026-01.org.anyos:fixture' in b[64:];complete(cid,1)
   elif c[4]==4:
    assert int.from_bytes(c[44:48],'little')==0x1c;complete(cid,1)
   elif c[4]==0:
    assert int.from_bytes(c[44:48],'little')==0x14 and int.from_bytes(c[48:56],'little')&1;complete(cid)
   else:raise AssertionError(('fabrics type',c[4]))
  elif op==6:
   data=bytearray(4096)
   if c[40]==1:data[512]=0x66;data[513]=0x44
   else:
    assert c[40]==0 and int.from_bytes(c[4:8],'little')==1
    if getattr(d,'four_k',False):d.faults+=1
    data[:8]=d.sectors.to_bytes(8,'little');data[8:16]=d.sectors.to_bytes(8,'little');data[130]=12 if getattr(d,'four_k',False) else 9
   send_data(cid,data)
  elif op==9:
   assert c[40]==7;complete(cid)
  elif op==2:
   lba=int.from_bytes(c[40:48],'little');count=int.from_bytes(c[48:50],'little')+1;send_data(cid,d.read(lba,count))
  elif op==1:
   length=(int.from_bytes(c[48:50],'little')+1)*512;r=bytearray(24);r[0]=9;r[2]=24;r[4:8]=(24).to_bytes(4,'little');r[8:10]=cid;r[10:12]=(1).to_bytes(2,'little');r[16:20]=length.to_bytes(4,'little');fragmented(s,r);data=bytearray()
   while len(data)<length:
    dh=exact(s,8);size=int.from_bytes(dh[4:8],'little');p=dh+exact(s,size-8);assert p[0]==6 and p[8:10]==cid and int.from_bytes(p[12:16],'little')==len(data);data.extend(p[p[3]:])
   d.write(int.from_bytes(c[40:48],'little'),data);complete(cid)
  elif op==0:
   if getattr(d,'flush_fault',False):d.faults+=1;complete(cid,status=6)
   else:flush_disk(d);complete(cid)
  else:raise AssertionError(('nvme opcode',op))
def main():
 p=argparse.ArgumentParser(description=__doc__)
 for name in ['base','kernel','app','mount','output']:p.add_argument('--'+name,type=Path,required=True)
 p.add_argument('--ui',action='store_true')
 p.add_argument('--ui-only',action='store_true')
 p.add_argument('--identity',action='store_true')
 p.add_argument('--fault-only',action='store_true')
 p.add_argument('--flush-fault',action='store_true')
 p.add_argument('--umount',type=Path)
 p.add_argument('--mkfs',type=Path,default=ROOT/'build/network-block-tools/extracted/usr/sbin/mkfs.exfat')
 a=p.parse_args();a.output=a.output.resolve();a.output.mkdir(parents=True,exist_ok=True);errors=[];listeners=[];disks=[]
 relay=a.output/'relay.py';relay.write_text('import socket,sys,threading\ns=socket.create_connection(("127.0.0.1",int(sys.argv[1])))\ndef send():\n while True:\n  b=sys.stdin.buffer.read1(65536)\n  if not b:break\n  s.sendall(b)\n s.shutdown(socket.SHUT_WR)\nthreading.Thread(target=send,daemon=True).start()\nwhile True:\n b=s.recv(65536)\n if not b:break\n sys.stdout.buffer.write(b);sys.stdout.buffer.flush()\n')
 def serve(listener,handler,disk):
  def client(s):
   with s:
    s.settimeout(120)
    try:handler(s,disk)
    except (EOFError,ConnectionResetError,BrokenPipeError):pass
    except Exception as e:errors.append(repr(e))
  while True:
   try:s,_=listener.accept()
   except OSError:return
   threading.Thread(target=client,args=(s,),daemon=True).start()
 forwards=[]
 for port,handler in [(3260,iscsi),(4420,nvme)]:
  path=a.output/f'disk-{port}.img';path.write_bytes(bytes(32*1024*1024));subprocess.run([str(a.mkfs.resolve()),str(path)],check=True,stdout=subprocess.DEVNULL);d=Disk(path);d.faults=0;d.flush_fault=a.flush_fault;d.disconnect_read=a.fault_only and port==3260;d.four_k=a.fault_only and port==4420;disks.append(d)
  s=socket.socket();s.bind(('127.0.0.1',0));s.listen();listeners.append(s);threading.Thread(target=serve,args=(s,handler,d),daemon=True).start();forwards.append(f'tcp:{"10.0.2.121" if a.fault_only else "10.0.2.120"}:{port}-cmd:{sys.executable} {relay} {s.getsockname()[1]}')
 try:
  base=a.base.resolve();disk=a.output/'vm.qcow2';meta=json.loads((base/'manifest.json').read_text());matches=meta.get('kernel_patch_sha256')==hashlib.sha256(a.kernel.read_bytes()).hexdigest();files=[(a.app.resolve(),'/Applications/anysonar.app/anysonar'),(a.mount.resolve(),'/System/bin/mount')];files+=([(a.umount.resolve(),'/System/bin/umount')]if a.umount else[]);files+=[]if matches else[(a.kernel.resolve(),'/System/kernel.bin')]
  if a.identity:
   from guest_probe import build_probe
   probe=build_probe(a.output,base/'buildsystem/anyelf',Path(__file__).with_name('raw_identity.rs'),'rawidentity')
   files.append((probe,'/System/bin/rawidentity'))
  overlay(base,disk,files)
  if not matches:inject_esp_kernel(base/'anyos-uefi.img',disk,a.kernel.resolve())
  (a.output/'baseline.json').write_text((base/'manifest.json').read_text());opts=SimpleNamespace(output=a.output,qemu='qemu-system-x86_64',ovmf='/usr/share/qemu/OVMF.fd',host_gpu=None,guestfwd=',guestfwd='.join(forwards))
  with boot(opts,disk,fresh=True,online=True,qmp=a.output/"qmp.sock")as vm:
   if a.identity:
    ids=[]
    vm.command('mkdir /mnt/identity',timeout=30)
    for uri in ['iscsi://10.0.2.120:3260/iqn.2026-01.org.anyos:fixture',
                'nvme+tcp://10.0.2.120:4420/nqn.2026-01.org.anyos:fixture'] * 3:
     vm.command('mount '+uri+' /mnt/identity',timeout=180)
     reply=vm.command(' '.join(['rawidentity']+ids),timeout=30)
     match=re.search(rb'RAW_ID_OK (\d+)',reply)
     assert match,reply[-1000:]
     ids.append(match[1].decode())
     vm.command('umount /mnt/identity',timeout=90)
    assert not errors,errors
    print('PASS stale raw handles rejected across network disks',ids)
    return
   if a.flush_fault:
    for scheme,port,target in [('iscsi',3260,'iqn.2026-01.org.anyos:fixture'),('nvme+tcp',4420,'nqn.2026-01.org.anyos:fixture')]:
     uri=f'{scheme}://10.0.2.120:{port}/{target}';mp='/mnt/flush-'+str(port)
     vm.command('mkdir '+mp,timeout=30);vm.command('mount '+uri+' '+mp,timeout=180)
     vm.command('umount '+mp,timeout=90,expected_status=1)
     mounts=vm.command('mount',timeout=30);assert (mp+' type').encode()in mounts,mounts[-2000:]
    assert all(d.faults>0 and d.writes==0 for d in disks)
    assert not errors,errors
    print('PASS failed protocol flush keeps mount and reports nonzero umount')
    return
   if a.fault_only:
    for scheme,port,target in [('iscsi',3260,'iqn.2026-01.org.anyos:fixture'),('nvme+tcp',4420,'nqn.2026-01.org.anyos:fixture')]:
     uri=f'{scheme}://10.0.2.121:{port}/{target}'
     vm.command('mkdir /mnt/netblock-fault',timeout=30)
     result=vm.command('mount '+uri+' /mnt/netblock-fault',timeout=180,expected_status=1)
     assert b'failed to mount'in result or b'mount failed'in result,result[-2000:]
     mounts=vm.command('mount',timeout=30);assert b'/mnt/netblock-fault type'not in mounts,mounts[-2000:]
    assert all(d.faults>0 for d in disks)
    assert all(d.writes==0 for d in disks)
    print('PASS failed network mounts leave no phantom mount or disk writes')
    return
   for scheme,port,target in ([] if a.ui_only else [('iscsi',3260,'iqn.2026-01.org.anyos:fixture'),('nvme+tcp',4420,'nqn.2026-01.org.anyos:fixture')]):
    uri=f'{scheme}://10.0.2.120:{port}/{target}?fs=auto'
    vm.command('mkdir /mnt/netblock-shell',timeout=30)
    vm.command('mount '+uri+' /mnt/netblock-shell',timeout=180)
    vm.command('/System/bin/echo shell-network-block > /mnt/netblock-shell/shell.txt',timeout=60)
    proof=vm.command('cat /mnt/netblock-shell/shell.txt',timeout=60);assert b'shell-network-block'in proof,proof[-2000:]
    vm.command('umount /mnt/netblock-shell',timeout=90)
    result=vm.command('/applications/anysonar.app/anysonar --network-block-selftest '+uri,timeout=180);assert b'ANYSONAR_NETWORK_BLOCK_OK'in result,result[-2000:]
   if a.ui or a.ui_only:
    vm.enter('/Applications/anysonar.app/anysonar --page 8')
    r=vm.wait(rb"spawn: '/Applications/anysonar.app/anysonar' -> T(\d+) ")
    tid=re.findall(rb"spawn: '/Applications/anysonar.app/anysonar' -> T(\d+) ",r)[-1];vm.wait(rb'first_present tid='+tid+rb'\b',25);time.sleep(2)
    def type_text(text):
     keys={'y':'z','z':'y','.':'dot','/':'shift-7','-':'slash',':':'shift-dot','?':'shift-minus','=':'shift-0','&':'shift-6','+':'bracket_right','_':'shift-slash'}
     for ch in text:vm.key(keys.get(ch,ch));time.sleep(.08)
    with pointer(vm,str(a.output/'qmp.sock'))as mouse:
     for scheme,port,target in [('iscsi',3260,'iqn.2026-01.org.anyos:fixture'),('nvme+tcp',4420,'nqn.2026-01.org.anyos:fixture')]:
      uri=f'{scheme}://10.0.2.120:{port}/{target}'
      mouse((450,230),'left-down','left-up');vm.key('ctrl-a');time.sleep(.2);type_text(uri);time.sleep(.3);vm.key('end');time.sleep(.2)
      mouse((450,290),'left-down','left-up');vm.key('ctrl-a');time.sleep(.2);type_text('/mnt/gui-block');time.sleep(.3)
      mouse((350,403),'left-down','left-up');time.sleep(12)
      vm.send(f'screendump "{a.output/(scheme+"-connected.ppm")}"')
      mouse((480,403),'left-down','left-up');time.sleep(5)
      vm.send(f'screendump "{a.output/(scheme+"-disconnected.ppm")}"')
    vm.key('alt-f4');time.sleep(1)
    mounts=vm.command('mount',timeout=30);assert b'/mnt/gui-block type'not in mounts,mounts[-2000:]
    evidence=(a.output/'verify.log').read_bytes();assert evidence.count(b"Mounted exFAT at '/mnt/gui-block'")>=2,evidence[-4000:]
  assert not errors,errors
  if not a.ui_only:
   for d in disks:assert d.writes>0 and d.flushes>0 and b'anyOS network block roundtrip' in d.path.read_bytes()
  print('PASS network block mounted filesystem roundtrip',[(d.writes,d.flushes)for d in disks])
 finally:
  for s in listeners:s.close()
if __name__=='__main__':main()
