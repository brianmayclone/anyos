#include <stdint.h>
typedef uint32_t U; typedef uintptr_t H;
#define API __declspec(dllimport)
#define C __stdcall
typedef struct{U size;int w,h;uint16_t planes,depth;U comp,bytes;int a,b;U used,imp;U colors[256];}BI;
API void C ExitProcess(U); API H C CreateCompatibleDC(H); API H C GetDC(H); API int C GdiFlush(void);
API H C CreateDIBSection(H,const BI*,U,uint8_t**,H,U); API U C GetDIBColorTable(H,U,U,U*); API U C SetDIBColorTable(H,U,U,const U*);
API H C SelectObject(H,H); API U C GetPixel(H,int,int); API U C SetPixel(H,int,int,U); API int C DeleteObject(H); API int C SetDIBits(H,H,U,U,const void*,const BI*,U);
#define K(x) if(!(x))ExitProcess(__LINE__*10+(depth&7)+(depth==8?8:0))
static BI i; static U out[256];
static U rb(U c){return (c&0xff00)|(c>>16&255)|(c&255)<<16;}
void mainCRTStartup(void){int depth=0;H s=GetDC(0),d=CreateCompatibleDC(s);K(s&&d);
 for(depth=1;depth<=8;depth*=2){if(depth==2)continue;for(int top=0;top<2;top++){int n=1<<depth;uint8_t*p=0;
  i.size=40;i.w=9;i.h=top?-3:3;i.planes=1;i.depth=depth;i.used=0;for(int k=0;k<n;k++)i.colors[k]=(k*37&255)<<16|(255-k)<<8|k;
  H m=CreateDIBSection(s,&i,0,&p,0,0);K(m&&p);H o=SelectObject(d,m);K(o);
  int st=((9*depth+31)/32)*4,last=n-1;K(GetPixel(d,0,0)==rb(i.colors[0]));
  p[st*(top?0:2)]=0xff;K(GetPixel(d,0,0)==rb(i.colors[last]));
  K(SetPixel(d,8,1,rb(i.colors[1]))!=0xffffffff);GdiFlush();
  int bit=8*depth;K(((p[st+bit/8]>>(8-depth-(bit&7)))&(n-1))==1);
  K(GetDIBColorTable(d,0,n,out)==(U)n&&out[1]==i.colors[1]&&out[last]==i.colors[last]);
  U red=0xff0000;K(SetDIBColorTable(d,1,1,&red)==1);K(GetPixel(d,8,1)==0xff);K(GetDIBColorTable(d,n,1,out)==0);
  SelectObject(d,o);K(DeleteObject(m));}}
 ExitProcess(0);}
