// SPDX-License-Identifier: MIT
// A new file of 300 MB written through one view, as programs do that unpack
// archives. Exit 0, or the line.
typedef unsigned int u32;
typedef unsigned short u16;
typedef __UINTPTR_TYPE__ H;
#define API(type) __declspec(dllimport) type __stdcall
API(void) ExitProcess(u32);
API(u32) GetLastError(void);
API(H) CreateFileW(const u16 *, u32, u32, void *, u32, u32, H);
API(int) ReadFile(H, void *, u32, u32 *, void *);
API(u32) SetFilePointer(H, int, int *, u32);
API(u32) GetFileSize(H, u32 *);
API(int) WriteFile(H, const void *, u32, u32 *, void *);
API(H) CreateFileMappingW(H, void *, u32, u32, u32, const u16 *);
API(u32 *) MapViewOfFile(H, u32, u32, u32, __SIZE_TYPE__);
API(int) FlushViewOfFile(const void *, __SIZE_TYPE__);
API(int) UnmapViewOfFile(const void *);
API(int) CloseHandle(H);
API(int) DeleteFileW(const u16 *);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
enum { SIZE = 300 << 20, WORDS = SIZE / 4, STEP = 5 << 20 };

void __stdcall start(void) {
    static const u16 path[] = L"C:\\large-view.bin";
    H file = CreateFileW(path, 0xc0000000, 0, 0, 2, 0x80, 0);
    u32 n = 0, word = 0x12345678;
    CHECK(file != (H)-1 && WriteFile(file, &word, 4, &n, 0));
    H section = CreateFileMappingW(file, 0, 4, 0, SIZE, 0);
    CHECK(section && GetFileSize(file, 0) == SIZE);
    u32 *view = MapViewOfFile(section, 2, 0, 0, 0);
    CHECK(view && view[0] == word);
    for (u32 i = 1; i < WORDS; i += 1024) CHECK(!view[i]);
    // Runs of pages, single ones and the very end
    for (u32 i = STEP / 4; i < WORDS; i += STEP / 4)
        for (u32 k = 0; k < (i / (STEP / 4) % 5) * 40000 + 1; ++k) view[i + k] = i + k;
    view[WORDS - 1] = 77;
    CHECK(FlushViewOfFile(view, 0));
    view[2000] = 78;
    CHECK(UnmapViewOfFile(view) && CloseHandle(section) && CloseHandle(file));

    file = CreateFileW(path, 0x80000000, 1, 0, 3, 0, 0);
    CHECK(file != (H)-1 && GetFileSize(file, 0) == SIZE);
    static u32 block[1024];
    for (u32 at = 0; at < WORDS; at += 1024) {
        CHECK(ReadFile(file, block, 4096, &n, 0) && n == 4096);
        for (u32 k = 0; k < 1024; ++k) {
            const u32 i = at + k, first = i / (STEP / 4) * (STEP / 4);
            u32 want = first && i - first < first / (STEP / 4) % 5 * 40000 + 1 ? i : 0;
            want = !i ? word : i == 2000 ? 78 : i == WORDS - 1 ? 77 : want;
            CHECK(block[k] == want);
        }
    }
    section = CreateFileMappingW(file, 0, 2, 0, 0, 0);
    const u32 *whole = section ? MapViewOfFile(section, 4, 0, 0, 0) : 0;
    CHECK(whole && whole[WORDS - 1] == 77 && whole[STEP / 4] == STEP / 4);
    CHECK(UnmapViewOfFile(whole) && CloseHandle(section) && CloseHandle(file) && DeleteFileW(path));
    ExitProcess(0);
}
