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
API Ptr CertCreateCertificateContext(U, const unsigned char *, U);
API int CertAddEncodedCertificateToStore(Handle, U, const unsigned char *, U, U, Ptr *);
API int CertAddCertificateContextToStore(Handle, Ptr, U, Ptr *);

static void memory_store(Ptr root) {
    Handle tmp = CertOpenStore(2, 0, 0, 0x2000, 0);
    if (!tmp || CertEnumCertificatesInStore(tmp, 0) || GetLastError() != 0x80092004U)
        ExitProcess(10);
    if (CertCreateCertificateContext(1, root->der, root->size - 1) ||
        CertAddEncodedCertificateToStore(tmp, 1, root->der, 2, 4, 0) ||
        CertAddCertificateContextToStore(root->store, root, 4, 0)) ExitProcess(11);
    Ptr copy = CertCreateCertificateContext(1, root->der, root->size), stored = 0;
    if (!copy || copy->store || copy->der == root->der ||
        !CertAddCertificateContextToStore(tmp, copy, 1, &stored) || !stored ||
        stored->store != tmp || stored->der == copy->der || !CertFreeCertificateContext(copy))
        ExitProcess(12);
    if (CertAddCertificateContextToStore(tmp, root, 1, 0) || GetLastError() != 0x80092005U ||
        !CertAddCertificateContextToStore(tmp, root, 2, 0) ||
        !CertAddEncodedCertificateToStore(tmp, 1, root->der, root->size, 4, 0))
        ExitProcess(13);
    U count = 0;
    for (Ptr c = CertEnumCertificatesInStore(tmp, 0); c; c = CertEnumCertificatesInStore(tmp, c))
        if (c->size != root->size || ++count > 2) ExitProcess(14);
    if (count != 2 || !CertCloseStore(tmp, 0) || stored->der[0] != 0x30 ||
        !CertFreeCertificateContext(stored)) ExitProcess(15);
}

// DEFER_CLOSE_UNTIL_LAST_FREE: a closed store serves its contexts, as Go needs.
static void deferred_store(Ptr root) {
    Handle tmp = CertOpenStore(2, 0, 0, 4, 0);
    Ptr stored = 0;
    if (!tmp || !CertAddCertificateContextToStore(tmp, root, 4, &stored) ||
        !CertAddCertificateContextToStore(tmp, root, 4, 0) || !CertCloseStore(tmp, 0)) ExitProcess(16);
    U count = 0;
    for (Ptr c = CertEnumCertificatesInStore(stored->store, 0); c; c = CertEnumCertificatesInStore(tmp, c)) ++count;
    if (count != 2 || GetLastError() != 0x80092004U) ExitProcess(17);
    // The walk itself may hold the last context.
    Ptr walk = CertEnumCertificatesInStore(tmp, 0);
    if (!walk || !CertFreeCertificateContext(stored) || !(walk = CertEnumCertificatesInStore(tmp, walk)) ||
        !CertFreeCertificateContext(walk)) ExitProcess(18);
    if (CertEnumCertificatesInStore(tmp, 0) || GetLastError() != 6 || CertCloseStore(tmp, 0)) ExitProcess(19);
}

#ifdef WXE_TEST_TLS
#include "windows_tls_chain.h"
#endif
void mainCRTStartup(void) {
#ifdef WXE_TEST_TLS
    check_server_chain();
#endif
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
    if (GetLastError() != 0x80092004U || count < 100) ExitProcess(5); // The list changes with its source
    memory_store(first);
    deferred_store(first);
    if (!CertCloseStore(store, 0) || CertCloseStore(store, 0) || *first->der != 0x30 ||
        !CertFreeCertificateContext(first) || CertFreeCertificateContext(first)) ExitProcess(6);
    Handle other = CertOpenStore(9, 0, 0, 0x10000, "ROOT");
    Ptr one = CertEnumCertificatesInStore(other, 0);
    if (!other || !one || !CertFreeCertificateContext(one) || !CertCloseStore(other, 0))
        ExitProcess(7);
    ExitProcess(0);
}
