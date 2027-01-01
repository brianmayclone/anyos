// SPDX-License-Identifier: MIT
// Only for the disposable guest in windows_webview2.py. Never replace a policy.
#include <stdint.h>
typedef uint16_t W;
typedef uint32_t U;
typedef uintptr_t H;
#define API __declspec(dllimport)
API void ExitProcess(U);
API U RegCreateKeyExW(H, const W *, U, W *, U, U, void *, H *, U *);
API U RegSetValueExW(H, const W *, U, U, const void *, U);
API U RegCloseKey(H);

void mainCRTStartup(void) {
    static const W path[] = L"Software\\Policies\\Microsoft\\Edge\\WebView2\\BrowserExecutableFolder";
    static const W folder[] = L"C:\\WebView2";
    H key = 0;
    U disposition = 0;
    U error = RegCreateKeyExW(0x80000001u, path, 0, 0, 0, 2, 0, &key, &disposition);
    if (!error) {
        if (disposition == 1) // REG_CREATED_NEW_KEY
            error = RegSetValueExW(key, L"*", 0, 1, folder, sizeof folder);
        else
            error = 183; // ERROR_ALREADY_EXISTS
        RegCloseKey(key);
    }
    ExitProcess(error);
}
