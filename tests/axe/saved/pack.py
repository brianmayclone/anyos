#!/usr/bin/env python3
"""pack.py FROM TO: the data folder of a 2FAS test run as the first versions of AXE kept it, before sealing"""
import struct,sys
from pathlib import Path
src,out=Path(sys.argv[1]),Path(sys.argv[2]); b=struct.pack(">i",0x41584531)
utf=lambda s:struct.pack(">H",len(s.encode()))+s.encode()
keys=[]
for f in (src/"misc/axe/keystore").iterdir():
    d=f.read_bytes(); n=struct.unpack(">H",d[4:6])[0]; alias=d[6:6+n].decode(); p=6+n+8; t,=struct.unpack(">q",d[p:p+8]); l,=struct.unpack(">i",d[p+8:p+12]); keys.append((alias,t,d[p+12:p+12+l])); print("key",alias,l)
b+=struct.pack(">i",len(keys))
for a,t,s in keys: assert len(s)==32; b+=utf(a)+struct.pack(">q",t)+s
n=0
for root,pre in ((src/"user/0/com.twofasapp",""),(src/"user_de/0/com.twofasapp","device/")):
    for f in sorted(root.rglob("*")):
        r=str(f.relative_to(root))
        if f.is_file() and not f.is_symlink() and not r.startswith(("cache/","code_cache/")) and not r.endswith("-shm") and f.stat().st_size<=8<<20: d=f.read_bytes(); b+=utf(pre+r)+struct.pack(">i",len(d))+d; n+=1
out.parent.mkdir(parents=True,exist_ok=True); out.write_bytes(b+utf("")); print(n,"files",len(b))
