// SPDX-License-Identifier: MIT
// Build with MinGW -ffreestanding -nostdlib -Wl,-e,mainCRTStartup -luser32 -lkernel32.
#include <windows.h>

static const WCHAR name[] = L"ModuleLocalProbe";

static HWND create(HWND parent, HINSTANCE owner) {
    return CreateWindowExW(0, name, L"", parent ? WS_CHILD : WS_OVERLAPPEDWINDOW,
                           50, 50, 200, 150, parent, NULL, owner, NULL);
}

void mainCRTStartup(void) {
    HINSTANCE exe = GetModuleHandleW(NULL);
    HINSTANCE dll = GetModuleHandleW(L"kernel32.dll");
    if (!exe || !dll || exe == dll) ExitProcess(1);
    WNDCLASSEXW wc = { .cbSize = sizeof wc, .lpfnWndProc = DefWindowProcW,
                       .hInstance = exe, .lpszClassName = name };
    if (!RegisterClassExW(&wc)) ExitProcess(2);
    if (create(NULL, dll) || UnregisterClassW(name, dll)) ExitProcess(3);
    HWND root = create(NULL, NULL);
    if (!root) ExitProcess(4);
    HWND child = create(root, NULL);
    if (!child) ExitProcess(5);
    if (!DestroyWindow(child) || !DestroyWindow(root) || !UnregisterClassW(name, exe))
        ExitProcess(6);
    // A DLL-local class is never a fallback for an omitted EXE instance.
    wc.hInstance = dll;
    if (!RegisterClassExW(&wc) || create(NULL, NULL) || !UnregisterClassW(name, dll))
        ExitProcess(7);
    ExitProcess(0);
}
