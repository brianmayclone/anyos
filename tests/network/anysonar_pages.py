"""Open each new anySonar page on the shared-baseline desktop and capture it."""
import argparse,json,re,sys,time
from pathlib import Path
from types import SimpleNamespace
ROOT=Path(__file__).resolve().parents[2]
sys.path.insert(0,str(ROOT/'tests/compat'))
from common_base import overlay
from overlay_files import inject_esp_kernel
from linux_gui import boot
from qmp_mouse import pointer

def main():
 p=argparse.ArgumentParser(description=__doc__)
 for name in ['base','kernel','app','output']:p.add_argument('--'+name,type=Path,required=True)
 a=p.parse_args();a.output=a.output.resolve();a.output.mkdir(parents=True,exist_ok=True);base=a.base.resolve();disk=a.output/'vm.qcow2'
 overlay(base,disk,[(a.kernel.resolve(),'/System/kernel.bin'),(a.app.resolve(),'/Applications/anysonar.app/anysonar')]);inject_esp_kernel(base/'anyos-uefi.img',disk,a.kernel.resolve())
 (a.output/'baseline.json').write_text((base/'manifest.json').read_text())
 opts=SimpleNamespace(output=a.output,qemu='qemu-system-x86_64',ovmf='/usr/share/qemu/OVMF.fd',host_gpu=None)
 with boot(opts,disk,fresh=True,qmp=a.output/"qmp.sock")as guest:
  for page in [8,9,10,11]:
   guest.enter(f'/Applications/anysonar.app/anysonar --page {page}')
   result=guest.wait(rb"PERM_NEEDED for |spawn: '/Applications/anysonar.app(?:/anysonar)?' -> T(\d+) ")
   if b'PERM_NEEDED' in result:
    guest.wait(rb'\[permdialog\] entering event loop',12);time.sleep(.6);guest.key('ret');result=guest.wait(rb"spawn: '/Applications/anysonar.app(?:/anysonar)?' -> T(\d+) ")
   tid=re.findall(rb"spawn: '/Applications/anysonar.app(?:/anysonar)?' -> T(\d+) ",result)[-1];guest.wait(rb'first_present tid='+tid+rb'\b',25);time.sleep(2)
   guest.send(f'screendump "{a.output/f"page-{page}.ppm"}"')
   if page in [8,9,10]:
    with pointer(guest,str(a.output/"qmp.sock"))as mouse:
     mouse((850,500),*["wheel-down"]*7)
    time.sleep(.7);guest.send(f'screendump "{a.output/f"page-{page}-scroll.ppm"}"')
   guest.key('alt-f4');time.sleep(1)
  print('PASS four new anySonar pages first presentation')
if __name__=='__main__':main()
