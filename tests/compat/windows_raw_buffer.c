// SPDX-License-Identifier: MIT
// GetRawInputBuffer hands out the waiting packets, whole and in order, and
// takes their WM_INPUT away. Press A after SINK_READY. Exits with 0 or a line
// number.
#include <windows.h>
#include <stdio.h>
#define CHECK(x) do { if (!(x)) { printf("line %d, error %lu\n", __LINE__, GetLastError()); fflush(stdout); ExitProcess(__LINE__); } } while (0)
// The same on both architectures: a 32-bit program gets wide handles too.
typedef struct { DWORD type, size; UINT64 device, param; USHORT make, flags, reserved, key; UINT message; ULONG extra; } Packet;
int main(void) {
    WNDCLASSW c = {.lpfnWndProc = DefWindowProcW, .hInstance = GetModuleHandleW(NULL), .lpszClassName = L"RawBuffer"};
    CHECK(RegisterClassW(&c));
    HWND h = CreateWindowExW(0, L"RawBuffer", L"Raw input", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 60, 60, 320, 160, NULL, NULL, c.hInstance, NULL);
    CHECK(h);
    RAWINPUTDEVICE d = {1, 6, 0, NULL};
    CHECK(RegisterRawInputDevices(&d, 1, sizeof d));
    UINT bytes = 7;
    CHECK(!GetRawInputBuffer(NULL, &bytes, sizeof(RAWINPUTHEADER)) && !bytes);
    CHECK(GetRawInputBuffer(NULL, &bytes, 5) == (UINT)-1 && GetLastError() == ERROR_INVALID_PARAMETER);
    OutputDebugStringA("SINK_READY\n");
    const DWORD start = GetTickCount();
    int down = 0, up = 0;
    MSG m;
    while (!up && GetTickCount() - start < 60000) {
        union { UINT64 align; BYTE bytes[256]; } data;
        bytes = 0;
        CHECK(!GetRawInputBuffer(NULL, &bytes, sizeof(RAWINPUTHEADER)));
        if (bytes) {
            CHECK(bytes == sizeof(Packet));
            bytes = 8;
            CHECK(GetRawInputBuffer((RAWINPUT *)&data, &bytes, sizeof(RAWINPUTHEADER)) == (UINT)-1 && GetLastError() == ERROR_INSUFFICIENT_BUFFER);
            bytes = sizeof data;
            const UINT n = GetRawInputBuffer((RAWINPUT *)&data, &bytes, sizeof(RAWINPUTHEADER));
            CHECK(n && n != (UINT)-1);
            const BYTE *at = data.bytes;
            for (UINT i = 0; i < n; ++i) {
                const Packet *p = (const Packet *)at;
                CHECK(p->type == RIM_TYPEKEYBOARD && p->size == sizeof(Packet) && p->device);
                if (p->key == 'A' && p->flags & RI_KEY_BREAK) CHECK(++up == 1 && down == 1);
                else if (p->key == 'A') CHECK(++down == 1 && !up);
                at += (p->size + 7) & ~7u;
            }
            CHECK(!PeekMessageW(&m, NULL, WM_INPUT, WM_INPUT, PM_REMOVE));
        }
        while (PeekMessageW(&m, NULL, 0, WM_INPUT - 1, PM_REMOVE) || PeekMessageW(&m, NULL, WM_INPUT + 1, 0xffff, PM_REMOVE)) DispatchMessageW(&m);
        Sleep(5);
    }
    CHECK(down == 1 && up == 1);
    return 0;
}
