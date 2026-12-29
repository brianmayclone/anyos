// SPDX-License-Identifier: MIT
// Neither single-byte CP1252 nor UTF-8 uses DBCS lead bytes.
#define API __declspec(dllimport)
API __declspec(noreturn) void ExitProcess(unsigned);
API void *GetModuleHandleA(const char *);
API void *GetProcAddress(void *, const char *);
API int _ismbblead(unsigned);
API int _setmbcp(int);
API int _getmbcp(void);

void mainCRTStartup(void) {
    // A missing import can also return zero through a loader stub.
    void *module = GetModuleHandleA("api-ms-win-crt-multibyte-l1-1-0.dll");
    if (!module || !GetProcAddress(module, "_ismbblead")) ExitProcess(10);
    if (_setmbcp(65001) || _getmbcp() != 65001) ExitProcess(11);
    if (_ismbblead(0xc3) || _ismbblead(0x81)) ExitProcess(14);
    if (_setmbcp(1252) || _getmbcp() != 0) ExitProcess(12);
    if (_ismbblead('a') || _ismbblead(0x81)) ExitProcess(13);
    ExitProcess(0);
}
