// x0 = number of the thread. Four threads; results are fixed if atomics hold.
typedef unsigned long u64; typedef unsigned u32;
static long sys(long n,long a,long b,long c){register long x8 asm("x8")=n,x0 asm("x0")=a,x1 asm("x1")=b,x2 asm("x2")=c;asm volatile("svc 0":"+r"(x0):"r"(x8),"r"(x1),"r"(x2):"memory");return x0;}
static u64 A __attribute__((aligned(64))),B __attribute__((aligned(64))),P __attribute__((aligned(64))),Q[2] __attribute__((aligned(64))),W[2] __attribute__((aligned(64)));
static u32 lock __attribute__((aligned(64))),flag[2][2] __attribute__((aligned(64))),turn[2] __attribute__((aligned(64))),done;
static void put(u64 v){char b[24];int k=24;b[--k]='\n';do b[--k]='0'+v%10;while(v/=10);sys(64,1,(long)b+k,24-k);}
void run(u64 id){
  for(int i=0;i<1000000;i++){
    asm volatile("ldadd %1,xzr,[%0]"::"r"(&A),"r"(1ul):"memory");
    u64 t;u32 f;asm volatile("1: ldxr %0,[%2]\n add %0,%0,#1\n stxr %w1,%0,[%2]\n cbnz %w1,1b":"=&r"(t),"=&r"(f):"r"(&B):"memory");
    asm volatile("1: ldaxr %w0,[%1]\n cbnz %w0,1b\n stxr %w0,%w2,[%1]\n cbnz %w0,1b":"=&r"(f):"r"(&lock),"r"(1):"memory");
    P++;asm volatile("stlr wzr,[%0]"::"r"(&lock):"memory");
    // Two pairs of threads, each with Peterson's algorithm.
    int pair=id>>1,me=id&1;__atomic_store_n(&flag[pair][me],1,__ATOMIC_SEQ_CST);__atomic_store_n(&turn[pair],1-me,__ATOMIC_SEQ_CST);
    while(__atomic_load_n(&flag[pair][1-me],__ATOMIC_SEQ_CST)&&__atomic_load_n(&turn[pair],__ATOMIC_SEQ_CST)==1-me)asm("yield");
    ((volatile u64*)W)[pair]++;__atomic_store_n(&flag[pair][me],0,__ATOMIC_RELEASE);
    u64 lo,hi;asm volatile("1: ldaxp %0,%1,[%3]\n add %0,%0,#1\n add %1,%1,#1\n stlxp %w2,%0,%1,[%3]\n cbnz %w2,1b":"=&r"(lo),"=&r"(hi),"=&r"(f):"r"(Q):"memory");
  }
  if(__atomic_add_fetch(&done,1,__ATOMIC_SEQ_CST)==4){put(A);put(B);put(P);put(W[0]);put(W[1]);put(Q[0]);put(Q[1]);sys(93,0,0,0);}
  sys(93,1,0,0);
}
asm(".globl _start\n_start: b run\n");
