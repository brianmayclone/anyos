// SPDX-License-Identifier: MIT
// Exercise a local HTTP transfer, including 64-bit context options.
IMPORT uintptr_t WinHttpOpen(const Unit *, unsigned, const Unit *, const Unit *, unsigned);
IMPORT uintptr_t WinHttpConnect(uintptr_t, const Unit *, Unit, unsigned);
IMPORT uintptr_t WinHttpOpenRequest(uintptr_t, const Unit *, const Unit *, const Unit *,
                                   const Unit *, const Unit *const *, unsigned);
IMPORT int WinHttpSetOption(uintptr_t, unsigned, const void *, unsigned);
IMPORT int WinHttpQueryOption(uintptr_t, unsigned, void *, unsigned *);
IMPORT int WinHttpSendRequest(uintptr_t, const Unit *, unsigned, const void *, unsigned, unsigned, uintptr_t);
IMPORT int WinHttpReceiveResponse(uintptr_t, void *);
IMPORT int WinHttpQueryHeaders(uintptr_t, unsigned, const Unit *, void *, unsigned *, unsigned *);
IMPORT int WinHttpQueryDataAvailable(uintptr_t, unsigned *);
IMPORT int WinHttpReadData(uintptr_t, void *, unsigned, unsigned *);
IMPORT int WinHttpCloseHandle(uintptr_t);

#include "windows_wininet.h"

static unsigned test_winhttp(void) {
    uintptr_t session = WinHttpOpen(L"Win64 test", 1, NULL, NULL, 0);
    uintptr_t connection = WinHttpConnect(session, L"127.0.0.1", 80, 0);
    uintptr_t req = WinHttpOpenRequest(connection, NULL, L"/wxe-probe-absent.html",
                                      NULL, NULL, NULL, 0);
    uintptr_t context = 0x1234567887654321ull, value = 0;
    unsigned n = 4;
    if (!req || !WinHttpSetOption(req, 45, &context, sizeof context) ||
        WinHttpQueryOption(req, 45, &value, &n) || GetLastError() != 122 ||
        n != sizeof context || !WinHttpQueryOption(req, 45, &value, &n) || value != context ||
        WinHttpQueryOption(req | 1ull << 40, 45, &value, &n) || GetLastError() != 6)
        return 227;
    if (!WinHttpSendRequest(req, NULL, 0, NULL, 0, 0, context) ||
        !WinHttpReceiveResponse(req, NULL))
        return 228;
    unsigned code, length;
    n = 4;
    if (!WinHttpQueryHeaders(req, 0x20000013, NULL, &code, &n, NULL) || code != 404 ||
        !WinHttpQueryHeaders(req, 0x20000005, NULL, &length, &n, NULL) || !length || length > 4096)
        return 229;
    unsigned total = 0;
    for (;;) {
        char data[29];
        if (!WinHttpQueryDataAvailable(req, &n)) return 230;
        if (!n) break;
        if (!WinHttpReadData(req, data, sizeof data, &n) || !n || n > sizeof data ||
            (!total && data[0] != '<') || total + n > length)
            return 231;
        total += n;
    }
    if (total != length || !WinHttpCloseHandle(req) || WinHttpCloseHandle(req) ||
        !WinHttpCloseHandle(connection) || !WinHttpCloseHandle(session))
        return 232;
    return wininet_test();
}
