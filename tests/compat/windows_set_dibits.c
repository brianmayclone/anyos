#include <stdint.h>
typedef uint32_t U; typedef uintptr_t H;
#define API __declspec(dllimport)
#define C __stdcall
typedef struct{U size;int w,h;uint16_t planes,depth;U comp,bytes;int a,b;U used,imp;U colors[256];}BI;
API void C ExitProcess(U); API H C CreateCompatibleDC(H); API H C CreateCompatibleBitmap(H,int,int); API H C GetDC(H);
API H C SelectObject(H,H); API U C GetPixel(H,int,int); API int C SetDIBits(H,H,U,U,const void*,const BI*,U);
#define K(x) if(!(x))ExitProcess(__LINE__)
static BI i; static uint8_t b[4*3*4];
void mainCRTStartup(void){H s=GetDC(0),d=CreateCompatibleDC(s),m=CreateCompatibleBitmap(s,4,3);K(d&&m);
 for(int depth=8;depth<=32;depth+=depth==8?16:8)for(int top=0;top<2;top++){
  i.size=40;i.w=4;i.h=top?-3:3;i.planes=1;i.depth=depth;i.used=0;for(int k=0;k<256;k++)i.colors[k]=k<<16|k<<8|k;
  int st=(4*depth/8+3)&~3;for(int y=0;y<3;y++)for(int x=0;x<4;x++)for(int c=0;c<depth/8;c++)b[y*st+x*(depth/8)+c]=10*(y+1)+x;
  K(SetDIBits(s,m,0,3,b,&i,0)==3);H o=SelectObject(d,m);
  for(int y=0;y<3;y++)for(int x=0;x<4;x++)K(GetPixel(d,x,y)==0x10101u*(10*((top?y:2-y)+1)+x));SelectObject(d,o);
  if(!top){for(int k=0;k<st;k++)b[k]=99;K(SetDIBits(s,m,1,1,b,&i,0)==1);o=SelectObject(d,m);K(GetPixel(d,0,1)==0x636363&&GetPixel(d,0,0)==0x10101*30&&GetPixel(d,0,2)==0x10101*10);SelectObject(d,o);}
 }
 K(!SetDIBits(0,m,0,3,b,&i,0)||sizeof(H)==8);K(SetDIBits(s,m,5,1,b,&i,0)==0);ExitProcess(0);}
