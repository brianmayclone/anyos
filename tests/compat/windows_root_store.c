// SPDX-License-Identifier: MIT
// Run on either PE width with no external certificate files.
#include <stdint.h>
typedef unsigned U;
typedef uintptr_t Handle;
#define API __declspec(dllimport) __stdcall
typedef struct {
    U encoding;
    const unsigned char *der;
    U size;
    const U *info;
    Handle store;
} Context;
typedef const Context *Ptr;
API __declspec(noreturn) void ExitProcess(U);
API U GetLastError(void);
API Handle CertOpenStore(Handle, U, Handle, U, const void *);
API Ptr CertEnumCertificatesInStore(Handle, Ptr);
API Ptr CertDuplicateCertificateContext(Ptr);
API int CertFreeCertificateContext(Ptr);
API int CertCloseStore(Handle, U);

void mainCRTStartup(void) {
    if (CertOpenStore(10, 0, 0, 0x20010, L"ROOT") || CertOpenStore(10, 0, 0, 0x20000, L"Unknown"))
        ExitProcess(1);
    Handle store = CertOpenStore(10, 1, 0, 0x2c000, L"Root");
    if (!store) ExitProcess(2);
    Ptr first = CertEnumCertificatesInStore(store, 0);
    if (!first || first != CertDuplicateCertificateContext(first)) ExitProcess(3);
    U count = 0;
    for (Ptr c = first; c; c = CertEnumCertificatesInStore(store, c)) {
        if (c->encoding != 1 || c->store != store || !c->info || *c->info != 2 ||
            !c->der || *c->der != 0x30 || c->size < 256 || ++count > 512) ExitProcess(4);
    }
    if (GetLastError() != 0x80092004U || count != 135) ExitProcess(5);
    if (!CertCloseStore(store, 0) || CertCloseStore(store, 0) || *first->der != 0x30 ||
        !CertFreeCertificateContext(first) || CertFreeCertificateContext(first)) ExitProcess(6);
    Handle other = CertOpenStore(9, 0, 0, 0x10000, "ROOT");
    Ptr one = CertEnumCertificatesInStore(other, 0);
    if (!other || !one || !CertFreeCertificateContext(one) || !CertCloseStore(other, 0))
        ExitProcess(7);
    ExitProcess(0);
}
