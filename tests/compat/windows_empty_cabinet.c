// SPDX-License-Identifier: MIT
// A cabinet without folders and files is valid and unpacks to nothing. One
// that names a file but no folder is damaged. Citrix Workspace has an empty one.
typedef unsigned int u32;
typedef unsigned short u16;
typedef __SIZE_TYPE__ Handle;
#define OS __declspec(dllimport)
OS __declspec(noreturn) void __stdcall ExitProcess(u32);
OS Handle __stdcall CreateFileW(const u16 *, u32, u32, void *, u32, u32, Handle);
OS int __stdcall WriteFile(Handle, const void *, u32, u32 *, void *);
OS int __stdcall CloseHandle(Handle);
OS int __stdcall DeleteFileW(const u16 *);
OS int __stdcall SetupIterateCabinetW(const u16 *, u32, u32 (__stdcall *)(void *, u32, Handle, Handle), void *);

static u32 files;
static u32 __stdcall event(void *user, u32 kind, Handle a, Handle b) {
    (void)user, (void)a, (void)b;
    if (kind == 0x11) ++files;
    return 0;
}
static int unpack(const unsigned char *data, u32 size) {
    static const u16 name[] = L"C:\\wxe-empty.cab";
    u32 done = 0;
    Handle file = CreateFileW(name, 0x40000000, 0, 0, 2, 0, 0);
    if (file == (Handle)-1 || !WriteFile(file, data, size, &done, 0) || done != size) ExitProcess(10);
    CloseHandle(file);
    int result = SetupIterateCabinetW(name, 0, event, 0);
    DeleteFileW(name);
    return result;
}
void mainCRTStartup(void) {
    // With a reserved area as signed cabinets have it, and without
    static unsigned char signed_one[60] = {'M','S','C','F', 0,0,0,0, 60,0,0,0, 0,0,0,0, 60,0,0,0, 0,0,0,0,
                                           3,1, 0,0, 0,0, 4,0, 0,0, 0,0, 20,0,0,0};
    static unsigned char bare[36] = {'M','S','C','F', 0,0,0,0, 36,0,0,0, 0,0,0,0, 36,0,0,0, 0,0,0,0, 3,1};
    if (!unpack(signed_one, sizeof signed_one)) ExitProcess(11);
    if (!unpack(bare, sizeof bare)) ExitProcess(12);
    bare[28] = 1;
    if (unpack(bare, sizeof bare)) ExitProcess(13);
    ExitProcess(files ? 14 : 0);
}
