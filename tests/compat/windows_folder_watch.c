// SPDX-License-Identifier: MIT
// What file managers use: change notifications of a folder, the streams of a
// file, its size on the disk, and a window that SetWindowPlacement shows.
// Exit code 0, or the number of the line that failed.
#include <stdint.h>
#define API(type) __declspec(dllimport) type __stdcall
typedef uintptr_t Handle;
typedef struct { unsigned size_low, size_high; uint16_t name[296]; } Stream;
typedef struct { unsigned length, flags, show; int min_x, min_y, max_x, max_y, left, top, right, bottom; } Placement;
typedef struct { unsigned style; intptr_t (__stdcall *proc)(Handle, unsigned, uintptr_t, intptr_t); int extra, more;
                 Handle instance, icon, cursor, brush; const char *menu, *name; } Class;
API(void) ExitProcess(unsigned);
API(unsigned) GetLastError(void);
API(void) Sleep(unsigned);
API(int) CreateDirectoryA(const char *, void *);
API(int) RemoveDirectoryA(const char *);
API(int) DeleteFileA(const char *);
API(Handle) CreateFileA(const char *, unsigned, unsigned, void *, unsigned, unsigned, Handle);
API(int) WriteFile(Handle, const void *, unsigned, unsigned *, void *);
API(int) CloseHandle(Handle);
API(int) FindClose(Handle);
API(unsigned) WaitForSingleObject(Handle, unsigned);
API(Handle) FindFirstChangeNotificationA(const char *, int, unsigned);
API(int) FindNextChangeNotification(Handle);
API(int) FindCloseChangeNotification(Handle);
API(Handle) FindFirstStreamW(const uint16_t *, int, Stream *, unsigned);
API(int) FindNextStreamW(Handle, Stream *);
API(unsigned) GetCompressedFileSizeW(const uint16_t *, unsigned *);
API(unsigned) GetCompressedFileSizeA(const char *, unsigned *);
API(uint16_t) RegisterClassA(const Class *);
API(Handle) CreateWindowExA(unsigned, const char *, const char *, unsigned, int, int, int, int, Handle, Handle, Handle, void *);
API(intptr_t) DefWindowProcA(Handle, unsigned, uintptr_t, intptr_t);
API(int) SetWindowPlacement(Handle, const Placement *);
API(int) GetWindowPlacement(Handle, Placement *);
API(int) IsWindowVisible(Handle);
API(int) DestroyWindow(Handle);
API(int) PeekMessageA(void *, Handle, unsigned, unsigned, unsigned);
API(intptr_t) DispatchMessageA(const void *);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
enum { TIMEOUT = 258, FOREVER = 20000 };

static void put(const char *name, unsigned bytes) {
    unsigned done;
    Handle f = CreateFileA(name, 0x40000000, 0, 0, 2, 0x80, 0);
    CHECK(f != (Handle)-1 && WriteFile(f, name, bytes, &done, 0) && done == bytes && CloseHandle(f));
}
static void watch(void) {
    CHECK(FindFirstChangeNotificationA("C:\\no such folder", 0, 1) == (Handle)-1 && GetLastError());
    CreateDirectoryA("C:\\watched", 0);
    DeleteFileA("C:\\watched\\one");
    DeleteFileA("C:\\watched\\sub\\two");
    CreateDirectoryA("C:\\watched\\sub", 0);
    Handle flat = FindFirstChangeNotificationA("C:\\watched", 0, 1), deep = FindFirstChangeNotificationA("C:\\watched", 1, 1 | 8);
    CHECK(flat != (Handle)-1 && deep != (Handle)-1);
    CHECK(WaitForSingleObject(flat, 2500) == TIMEOUT);
    put("C:\\watched\\one", 5);
    CHECK(!WaitForSingleObject(flat, FOREVER) && !WaitForSingleObject(deep, FOREVER));
    CHECK(FindNextChangeNotification(flat) && FindNextChangeNotification(deep));
    Sleep(2500); // the size may have followed the name
    CHECK(FindNextChangeNotification(deep) || 1);
    put("C:\\watched\\sub\\two", 7);
    CHECK(!WaitForSingleObject(deep, FOREVER));
    CHECK(WaitForSingleObject(flat, 2500) == TIMEOUT); // not its business
    CHECK(DeleteFileA("C:\\watched\\one") && !WaitForSingleObject(flat, FOREVER));
    CHECK(FindCloseChangeNotification(flat) && FindCloseChangeNotification(deep));
}
static void streams(void) {
    static const uint16_t file[] = L"C:\\watched\\sub\\two", folder[] = L"C:\\watched\\sub", none[] = L"C:\\watched\\none";
    static const char data[] = "::$DATA";
    Stream s;
    Handle h = FindFirstStreamW(file, 0, &s, 0);
    CHECK(h != (Handle)-1 && s.size_low == 7 && !s.size_high);
    for (int i = 0; i < 8; ++i) CHECK(s.name[i] == data[i]);
    CHECK(!FindNextStreamW(h, &s) && GetLastError() == 38 && FindClose(h));
    CHECK(FindFirstStreamW(folder, 0, &s, 0) == (Handle)-1 && GetLastError() == 38);
    CHECK(FindFirstStreamW(none, 0, &s, 0) == (Handle)-1 && GetLastError() == 2);
    unsigned high = 9;
    CHECK(GetCompressedFileSizeW(file, &high) == 7 && !high);
    CHECK(GetCompressedFileSizeA("C:\\watched\\sub\\two", 0) == 7);
    CHECK(GetCompressedFileSizeW(none, &high) == ~0u && GetLastError() == 2);
    CHECK(DeleteFileA("C:\\watched\\sub\\two") && RemoveDirectoryA("C:\\watched\\sub") && RemoveDirectoryA("C:\\watched"));
}

static int shown, sized;
static intptr_t __stdcall proc(Handle h, unsigned m, uintptr_t w, intptr_t l) {
    if (m == 0x18 && w) ++shown;
    if (m == 5) ++sized;
    return DefWindowProcA(h, m, w, l);
}
static void placement(void) {
    static Class c = {.proc = proc, .name = "placed"};
    CHECK(RegisterClassA(&c));
    Handle h = CreateWindowExA(0, "placed", "placed", 0x00cf0000, 40, 40, 300, 200, 0, 0, 0, 0);
    CHECK(h && !IsWindowVisible(h));
    Placement p = {sizeof p, 0, 1, -1, -1, -1, -1, 60, 80, 460, 380}, q = {.length = sizeof q};
    CHECK(SetWindowPlacement(h, &p));
    CHECK(IsWindowVisible(h));
    int64_t message[8];
    for (int i = 0; i < 100 && !(shown && sized); ++i, Sleep(20))
        while (PeekMessageA(message, 0, 0, 0, 1)) DispatchMessageA(message);
    CHECK(shown);
    CHECK(sized);
    CHECK(GetWindowPlacement(h, &q));
    CHECK(q.show == 1);
    CHECK(q.right - q.left == 400 && q.bottom - q.top == 300);
    p.show = 0;
    CHECK(SetWindowPlacement(h, &p) && !IsWindowVisible(h));
    CHECK(DestroyWindow(h));
}
void mainCRTStartup(void) {
    placement();
    watch();
    streams();
    ExitProcess(0);
}
