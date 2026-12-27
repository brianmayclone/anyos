// Freestanding benchmark, the same source for every processor.
typedef unsigned char u8; typedef unsigned int u32; typedef unsigned long u64; typedef unsigned short u16;
typedef float f4 __attribute__((vector_size(16))); typedef u8 b16 __attribute__((vector_size(16))); typedef u16 h8 __attribute__((vector_size(16))); typedef u32 w4 __attribute__((vector_size(16)));
#ifdef __aarch64__
static long sys(long n,long a,long b,long c){register long x8 asm("x8")=n,x0 asm("x0")=a,x1 asm("x1")=b,x2 asm("x2")=c;asm volatile("svc 0":"+r"(x0):"r"(x8),"r"(x1),"r"(x2):"memory");return x0;}
enum{WRITE=64,EXIT=93,CLOCK=113};
#else
static long sys(long n,long a,long b,long c){long r;asm volatile("syscall":"=a"(r):"a"(n),"D"(a),"S"(b),"d"(c):"rcx","r11","memory");return r;}
enum{WRITE=1,EXIT=60,CLOCK=228};
#endif
void*memcpy(void*d,const void*s,u64 n){u8*a=d;const u8*b=s;while(n>=16){*(b16*)a=*(const b16*)b;a+=16;b+=16;n-=16;}while(n--)*a++=*b++;return d;}
void*memset(void*d,int c,u64 n){u8*a=d;while(n--){*a++=c;asm("");}return d;}
static u64 now(void){long t[2];sys(CLOCK,1,(long)t,0);return t[0]*1000000000ul+t[1];}
static u8 A[1<<20] __attribute__((aligned(64))),B[1<<20] __attribute__((aligned(64)));
static u32 rng=1;static u32 rnd(void){return rng=rng*1664525u+1013904223u;}
#define ROR(x,n) (((x)>>(n))|((x)<<(32-(n))))
static u32 hash(int n){u32 h[8]={1,2,3,4,5,6,7,8};for(int r=0;r<n;r++)for(int o=0;o<65536;o+=64){u32 w[64];for(int i=0;i<16;i++)w[i]=__builtin_bswap32(((u32*)(A+o))[i]);for(int i=16;i<64;i++)w[i]=w[i-16]+(ROR(w[i-15],7)^ROR(w[i-15],18)^w[i-15]>>3)+w[i-7]+(ROR(w[i-2],17)^ROR(w[i-2],19)^w[i-2]>>10);u32 a=h[0],b=h[1],c=h[2],d=h[3],e=h[4],f=h[5],g=h[6],k=h[7];for(int i=0;i<64;i++){u32 t=k+(ROR(e,6)^ROR(e,11)^ROR(e,25))+((e&f)^(~e&g))+i*0x9e3779b9u+w[i],s=(ROR(a,2)^ROR(a,13)^ROR(a,22))+((a&b)^(a&c)^(b&c));k=g;g=f;f=e;e=d+t;d=c;c=b;b=a;a=t+s;}h[0]+=a;h[1]+=b;h[2]+=c;h[3]+=d;h[4]+=e;h[5]+=f;h[6]+=g;h[7]+=k;}return h[0]^h[7];}
static u32 sort(int n){u32*a=(u32*)B,s=0;for(int r=0;r<n;r++){int m=50000;rng=7;for(int i=0;i<m;i++)a[i]=rnd()>>4;for(int g=m/2;g;g=g==2?1:g*5/11)for(int i=g;i<m;i++){u32 t=a[i];int j=i;for(;j>=g&&a[j-g]>t;j-=g)a[j]=a[j-g];a[j]=t;}s+=a[m/2];}return s;}
static __attribute__((noinline)) u32 fib(u32 n){asm("");return n<2?n:fib(n-1)+fib(n-2);}
static u32 interp(int n){static const u8 code[]={0,1,2,3,4,1,5,2,0,3,6,1,4,7};static void*const op[]={&&o0,&&o1,&&o2,&&o3,&&o4,&&o5,&&o6,&&o7};u32 a=1,b=2,pc=0;
#define NEXT goto *op[code[pc++]]
NEXT;o0:a+=b;NEXT;o1:b^=a>>3;NEXT;o2:a=a*5+1;NEXT;o3:b+=a&255;NEXT;o4:a-=b;NEXT;o5:b=b<<1|b>>31;NEXT;o6:a^=0x55;NEXT;o7:pc=0;if(--n)NEXT;return a^b;}
static __attribute__((noinline)) u32 m0(u32 x){asm("");return x+3;}static __attribute__((noinline)) u32 m1(u32 x){asm("");return x^9;}static __attribute__((noinline)) u32 m2(u32 x){asm("");return x*3;}
static u32 virt(int n){static u32(*volatile f[])(u32)={m0,m1,m2,m1};u32 x=1;for(int i=0;i<n;i++)x=f[i&3](x);return x;}
static __attribute__((noinline)) u32 get(const u32*p,u32 i){asm("");return p[i&255];}static __attribute__((noinline)) u32 most(u32 a,u32 b){asm("");if(a>b){asm("");return a^b;}return b-a;}
static u32 leaf(int n){u32*t=(u32*)A,x=1;for(int i=0;i<n;i++)x=most(x+i,get(t,x)>>3);return x;}
static u32 copy(int n){for(int i=0;i<n;i++){A[i&1023]++;memcpy(B,A,1<<20);asm volatile("":::"memory");}return B[5];}
static u32 table(int n){u32*t=(u32*)B,s=0;for(int i=0;i<1<<18;i++)t[i]=0;for(int i=0;i<n;i++){u32 h=rnd()>>14;t[h]+=i;s+=t[h*7&0x3ffff];}return s;}
static u32 nbody(int n){double x[5][3]={{0,0,0},{4.8,-1.1,-.1},{8.3,4.1,-.4},{12.8,-15.1,-.2},{15.3,-25.9,.1}},v[5][3]={{0,-.0028,0},{.6,2.8,-.02},{-1,1.8,.008},{1.08,.86,-.01},{.97,.59,-.03}},m[5]={39,.03,.01,.0017,.002};for(int s=0;s<n;s++){for(int i=0;i<5;i++)for(int j=i+1;j<5;j++){double d[3],q=0;for(int k=0;k<3;k++){d[k]=x[i][k]-x[j][k];q+=d[k]*d[k];}double g=.01/(q*__builtin_sqrt(q));for(int k=0;k<3;k++){v[i][k]-=d[k]*m[j]*g;v[j][k]+=d[k]*m[i]*g;}}for(int i=0;i<5;i++)for(int k=0;k<3;k++)x[i][k]+=.01*v[i][k];}return (u32)(int)(x[1][0]*1000);}
static u32 mandel(int n){u32 s=0;for(int y=0;y<n;y++)for(int x=0;x<n;x++){float a=0,b=0,cr=x*3.f/n-2,ci=y*2.f/n-1;int i=0;for(;i<200&&a*a+b*b<4;i++){float t=a*a-b*b+cr;b=2*a*b+ci;a=t;}s+=i;}return s;}
static u32 blend(int n){for(int r=0;r<n;r++)for(int i=0;i<1<<19;i+=16){b16 a=*(b16*)(A+i),b=*(b16*)(B+i);h8 l=__builtin_convertvector(__builtin_shufflevector(a,a,0,1,2,3,4,5,6,7),h8)*180+__builtin_convertvector(__builtin_shufflevector(b,b,0,1,2,3,4,5,6,7),h8)*75,h=__builtin_convertvector(__builtin_shufflevector(a,a,8,9,10,11,12,13,14,15),h8)*180+__builtin_convertvector(__builtin_shufflevector(b,b,8,9,10,11,12,13,14,15),h8)*75;l>>=8;h>>=8;*(b16*)(B+i)=__builtin_shufflevector((b16)l,(b16)h,0,2,4,6,8,10,12,14,16,18,20,22,24,26,28,30);}return B[99];}
static u32 matrix(int n){f4 m[4]={{1,.1,0,0},{0,.9,.1,0},{.1,0,1,0},{0,0,.1,.9}},v={1,2,3,4};for(int i=0;i<n;i++){f4 r=m[0]*v[0]+m[1]*v[1]+m[2]*v[2]+m[3]*v[3];v=r*.5f+(f4){1,2,3,4};}return (u32)(int)(v[0]*1e6f);}
static u32 atomic(int n){static u32 x;for(int i=0;i<n;i++){__atomic_fetch_add(&x,3,__ATOMIC_SEQ_CST);u32 e=x;__atomic_compare_exchange_n(&x,&e,e^1,0,__ATOMIC_ACQ_REL,__ATOMIC_ACQUIRE);__atomic_store_n(&x,x+1,__ATOMIC_RELEASE);}return x;}
static void put(const char*s,u64 v,int w){char b[64];int n=0;if(s)while(s[n]){b[n]=s[n];n++;}else{char t[24];int k=0;do t[k++]='0'+v%10;while(v/=10);while(n<w-k)b[n++]=' ';while(k)b[n++]=t[--k];}sys(WRITE,1,(long)b,n);}
static void run(const char*name,u32(*f)(int),int n){f(n/20+1);rng=1;u64 t=now();u32 r=f(n);t=now()-t;put(name,0,0);put(0,t/1000,9);put(" us ",0,0);put(0,r,11);put("\n",0,0);}
static u32 fibn(int n){return fib(n>20?n:20);}
void start_c(void){for(int i=0;i<1<<20;i++)A[i]=i*7;run("hash   ",hash,400);run("sort   ",sort,30);run("calls  ",fibn,36);run("interp ",interp,8000000);run("virtual",virt,60000000);run("leaf   ",leaf,60000000);run("copy   ",copy,3000);run("table  ",table,30000000);run("nbody  ",nbody,1200000);run("mandel ",mandel,500);run("blend  ",blend,1500);run("matrix ",matrix,30000000);run("atomic ",atomic,15000000);sys(EXIT,0,0,0);for(;;);}
#ifdef __aarch64__
asm(".globl _start\n_start: mov x29,#0\n mov x30,#0\n bl start_c\n");
#else
asm(".globl _start\n_start: xor %ebp,%ebp\n and $-16,%rsp\n call start_c\n");
#endif
