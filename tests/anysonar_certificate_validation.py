"""Validate the app's BearSSL adapter against temporary OpenSSL certificates."""
from pathlib import Path
import subprocess
import tempfile
ROOT = Path(__file__).resolve().parents[1]

def run(args, cwd):
    subprocess.run(args, cwd=cwd, check=True, stdout=subprocess.PIPE, stderr=subprocess.PIPE)

with tempfile.TemporaryDirectory(prefix="anysonar-certificate-") as directory:
    work = Path(directory)
    run(["openssl", "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-subj", "/CN=SonarTestRoot", "-keyout", "ca.key", "-out", "ca.pem", "-days", "2"], work)
    run(["openssl", "req", "-newkey", "rsa:2048", "-nodes", "-subj", "/CN=localhost", "-keyout", "leaf.key", "-out", "leaf.csr"], work)
    run(["openssl", "x509", "-req", "-in", "leaf.csr", "-CA", "ca.pem", "-CAkey", "ca.key", "-CAcreateserial", "-out", "leaf.pem", "-days", "1"], work)
    run(["openssl", "req", "-newkey", "rsa:2048", "-nodes", "-subj", "/CN=SonarIntermediate", "-keyout", "intermediate.key", "-out", "intermediate.csr"], work)
    (work/"intermediate.ext").write_text("basicConstraints=critical,CA:TRUE\nkeyUsage=critical,keyCertSign,cRLSign\n")
    run(["openssl", "x509", "-req", "-in", "intermediate.csr", "-CA", "ca.pem", "-CAkey", "ca.key", "-CAcreateserial", "-out", "intermediate.pem", "-days", "1", "-extfile", "intermediate.ext"], work)
    run(["openssl", "x509", "-req", "-in", "leaf.csr", "-CA", "intermediate.pem", "-CAkey", "intermediate.key", "-CAcreateserial", "-out", "chained.pem", "-days", "1"], work)
    for name in ["ca", "leaf", "intermediate", "chained"]:
        run(["openssl", "x509", "-in", name+".pem", "-outform", "DER", "-out", name+".der"], work)
    (work/"test.c").write_text(r'''
#include <stdio.h>
#include <stdint.h>
#include <time.h>
unsigned anysonar_verify_chain(const unsigned char*,size_t,const unsigned char*,size_t,const char*,unsigned,unsigned);
int main(void){unsigned char root[8192],chain[8192];FILE*f=fopen("ca.der","rb");if(!f)return 2;size_t r=fread(root,1,sizeof(root),f);fclose(f);f=fopen("leaf.der","rb");if(!f)return 2;size_t n=fread(chain+4,1,sizeof(chain)-4,f);fclose(f);chain[0]=n;chain[1]=n>>8;chain[2]=n>>16;chain[3]=n>>24;time_t t=time(0);unsigned days=t/86400+719528,secs=t%86400;unsigned good=anysonar_verify_chain(chain,n+4,root,r,"localhost",days,secs);unsigned bad=anysonar_verify_chain(chain,n+4,root,r,"wrong.invalid",days,secs);unsigned expired=anysonar_verify_chain(chain,n+4,root,r,"localhost",days+10,secs);printf("trusted=%u hostname_mismatch=%u expired=%u\n",good,bad,expired);f=fopen("chained.der","rb");n=fread(chain+4,1,4096,f);fclose(f);chain[0]=n;chain[1]=n>>8;chain[2]=n>>16;chain[3]=n>>24;size_t offset=n+4;f=fopen("intermediate.der","rb");size_t m=fread(chain+offset+4,1,4096,f);fclose(f);chain[offset]=m;chain[offset+1]=m>>8;chain[offset+2]=m>>16;chain[offset+3]=m>>24;unsigned chained=anysonar_verify_chain(chain,offset+m+4,root,r,"localhost",days,secs);printf("intermediate=%u\n",chained);return good||!bad||!expired||chained;}
''')
    run(["cc", "-no-pie", "-I", str(ROOT/"third_party/bearssl/inc"), str(work/"test.c"), str(ROOT/"apps/anysonar/cert_validate.c"), str(ROOT/"third_party/bearssl/build_x64/libbearssl_x64.a"), "-o", str(work/"test")], work)
    subprocess.run([str(work/"test")], cwd=work, check=True)
