// SPDX-License-Identifier: MIT
// Run the add and read programs in that order, in separate processes.
#include <stdint.h>
#include <stddef.h>
typedef uint16_t W;
typedef unsigned U;
typedef uintptr_t H;
typedef struct { U a; W b,c; unsigned char d[8]; } Subject;
typedef struct {
    U size;
    const Subject *subject;
    const W *dll, *magic, *is_file, *get, *put, *create, *verify, *remove, *is_name, *caps;
} Registration;
#define API __declspec(dllimport)
API int __stdcall CryptSIPAddProvider(const Registration *);
API int __stdcall CryptSIPRemoveProvider(const Subject *);
API long __stdcall RegOpenKeyExW(H, const W *, U, U, H *);
API long __stdcall RegQueryValueExW(H, const W *, U *, U *, void *, U *);
API long __stdcall RegCloseKey(H);
API U __stdcall GetLastError(void);
API __declspec(noreturn) void __stdcall ExitProcess(U);
static const Subject subject = {0x713ac028,0x06d2,0x4ab4,{0x81,0x22,3,4,5,6,7,8}};
#define PREFIX L"Software\\Microsoft\\Cryptography\\OID\\EncodingType 0\\CryptSIPDll"
#define SUFFIX L"\\{713AC028-06D2-4AB4-8122-030405060708}"
#define MACHINE ((H)(int32_t)0x80000002)
#define DLL L"C:\\Tests\\TestSip.dll"
#ifdef SIP_read
static int check_value(H h, const W *key, const W *expected) {
    W value[100];
    U type, bytes = sizeof value;
    if (RegQueryValueExW(h,key,0,&type,value,&bytes) || type != 1)
        return 0;
    for (U i = 0; i < bytes/2; ++i) {
        if (value[i] != expected[i])
            return 0;
        if (!value[i])
            return bytes == (i+1)*2;
    }
    return 0;
}
static void check(const W *path, const W *function, U error) {
    H h;
    if (RegOpenKeyExW(MACHINE,path,0,1,&h) || !check_value(h,L"Dll",DLL) ||
        !check_value(h,L"FuncName",function) || RegCloseKey(h))
        ExitProcess(error);
}
#endif
void mainCRTStartup(void) {
    H h;
#ifdef SIP_add
    Registration p = {sizeof p,&subject,DLL,0,0,L"get",L"put",L"create",0,L"remove",0,L"caps"};
    if (CryptSIPAddProvider(0) || GetLastError() != 87 ||
        CryptSIPAddProvider(&p) || GetLastError() != 87)
        ExitProcess(1);
    p.verify = L"verify";
    p.size = 4;
    if (CryptSIPAddProvider(&p) || GetLastError() != 87)
        ExitProcess(2);
    p.size = offsetof(Registration,caps);
    if (!CryptSIPAddProvider(&p))
        ExitProcess(3);
    if (!RegOpenKeyExW(MACHINE,PREFIX L"GetCaps" SUFFIX,0,1,&h))
        ExitProcess(4);
    p.size = sizeof p;
    p.is_file = L"byFile";
    p.is_name = L"byName";
    p.get = L"updated";
    if (!CryptSIPAddProvider(&p))
        ExitProcess(5);
#else
    check(PREFIX L"IsMyFileType" SUFFIX,L"byFile",6);
    check(PREFIX L"GetSignedDataMsg" SUFFIX,L"updated",7);
    check(PREFIX L"PutSignedDataMsg" SUFFIX,L"put",8);
    check(PREFIX L"CreateIndirectData" SUFFIX,L"create",9);
    check(PREFIX L"VerifyIndirectData" SUFFIX,L"verify",10);
    check(PREFIX L"RemoveSignedDataMsg" SUFFIX,L"remove",11);
    check(PREFIX L"IsMyFileType2" SUFFIX,L"byName",12);
    check(PREFIX L"GetCaps" SUFFIX,L"caps",13);
    if (!CryptSIPRemoveProvider(&subject) ||
        !RegOpenKeyExW(MACHINE,PREFIX L"GetSignedDataMsg" SUFFIX,0,1,&h) ||
        !RegOpenKeyExW(MACHINE,PREFIX L"GetCaps" SUFFIX,0,1,&h))
        ExitProcess(14);
#endif
    ExitProcess(0);
}
