// SPDX-License-Identifier: MIT
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
#define API __declspec(dllimport) __stdcall
API __declspec(noreturn) void ExitProcess(U);
API U CoInitializeEx(void *, U);
API void CoUninitialize(void);
API U CoCreateInstance(const U *, void *, U, const U *, void **);
API void SysFreeString(W *);
typedef U (__stdcall *Drop)(void *);
typedef U (__stdcall *Get)(void *, void *);
typedef U (__stdcall *Lookup)(void *, const W *, void *);
#define METHOD(obj, index, type) ((type)(*(void ***)(obj))[index])

void mainCRTStartup(void) {
    const U cls[] = {0xa65b8071,0x42133bfe,0x1d495b9a,0xa71c46a4};
    const U iid[] = {0x9c6b4cb0,0x49cc23f8,0xa545eda3,0xd2a60050};
    U init[] = {16,111,0,0}, v[4] = {0};
    void *p, *root, *child;
    if (CoInitializeEx(0, 2) || CoCreateInstance(cls, 0, 1, iid, &p)) ExitProcess(1);
    if (!METHOD(p,4,Get)(p,&root) || root) ExitProcess(2);
    if (METHOD(p,3,Get)(p,init) || METHOD(p,4,Get)(p,&root)) ExitProcess(3);
    METHOD(p,2,Drop)(p);
    if (METHOD(root,5,Lookup)(root,L"DxDiag_SystemInfo",&child)) ExitProcess(4);
    if (METHOD(child,8,Lookup)(child,L"dwDirectXVersionMajor",v) || v[0] != 19 || v[2] != 9) ExitProcess(5);
    METHOD(child,2,Drop)(child);
    if (METHOD(root,5,Lookup)(root,L"DxDiag_DisplayDevices.0",&child)) ExitProcess(6);
    if (METHOD(child,8,Lookup)(child,L"szDriverName",v) || v[0] != 8 || !v[2]) ExitProcess(7);
    W *s = (W *)v[2];
    for (U i=0; i<9; ++i) if (s[i] != L"d3d9.dll"[i]) ExitProcess(8);
    SysFreeString(s);
    METHOD(child,2,Drop)(child);
    if (!METHOD(root,5,Lookup)(root,L"DxDiag_DisplayDevices.1",&child) || child) ExitProcess(9);
    METHOD(root,2,Drop)(root);
    CoUninitialize();
    ExitProcess(0);
}
