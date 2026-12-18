// Named identifiers, module bases and resource addresses above 4 GiB.
IMPORT uintptr_t FindResourceW(uintptr_t, const Unit *, const Unit *);
IMPORT uintptr_t FindResourceA(uintptr_t, const char *, const char *);
IMPORT uintptr_t LoadResource(uintptr_t, uintptr_t);
IMPORT unsigned SizeofResource(uintptr_t, uintptr_t);
IMPORT const Unit *LockResource(uintptr_t);
#include "windows_stream.h"

#include "windows_gdip_hooks.h"
static void test_gdiplus64(void) {
    if (!test_gdip_hooks())
        ExitProcess(216);
    uintptr_t lib = LoadLibraryA("gdiplus.dll");
    int (*start)(uintptr_t *, void *, void *) = GetProcAddress(lib, "GdiplusStartup");
    void (*stop)(uintptr_t) = GetProcAddress(lib, "GdiplusShutdown");
    int (*load)(MemoryStream *, void **) = GetProcAddress(lib, "GdipLoadImageFromStream");
    int (*pixel)(void *, int, int, unsigned *) = GetProcAddress(lib, "GdipBitmapGetPixel");
    int (*dispose)(void *) = GetProcAddress(lib, "GdipDisposeImage");
    uintptr_t token = UINTPTR_MAX, input[3] = {1, 0, 0};
    uintptr_t item = FindResourceW(0, (const Unit *)306, (const Unit *)3);
    unsigned n = SizeofResource(0, item), color;
    const void *png = LockResource(LoadResource(0, item));
    MemoryStream *stream;
    uint64_t pos;
    void *image = NULL;
    if (!start || !stop || !load || !pixel || !dispose || !png || !n ||
        start(&token, input, NULL) || !token || token == UINTPTR_MAX)
        ExitProcess(216);
    if (CreateStreamOnHGlobal(NULL, 1, &stream) || stream->v->write(stream, png, n, NULL) ||
        load(stream, &image) || stream->v->seek(stream, 0, 1, &pos) || pos != n ||
        pixel(image, 0, 0, &color) || color != 0x80403020 ||
        pixel(image, 1, 1, &color) || color != 0xff123456 || dispose(image) ||
        stream->v->release(stream))
        ExitProcess(217);
    stop(token);
}

static void test_resources64(void) {
    test_gdiplus64();
    uintptr_t module = GetModuleHandleA(0);
    uintptr_t version = FindResourceW(0, (const Unit *)1, (const Unit *)16);
    if (!module || !version || !SizeofResource(module, version) ||
        FindResourceA(module, "#1", "#16") != version || !LockResource(LoadResource(0, version)))
        ExitProcess(171);
    uintptr_t h = FindResourceW(module, L"SAMPLE", L"CUSTOMTYPE");
    uintptr_t p = LoadResource(0, h);
    const Unit *data = LockResource(p);
    if (!h || p <= 0xffffffffu || !data || SizeofResource(module, h) != 4 ||
        data[0] != 0x1234 || data[1] != 0x5678 || FindResourceA(0, "SAMPLE", "CUSTOMTYPE") != h ||
        FindResourceW(module, L"saMple", L"CustomType") != h || FindResourceA(0, "Sample", "customtype") != h)
        ExitProcess(172);
    uintptr_t numeric = FindResourceW(0, (const Unit *)1001, L"CustomType");
    if (!numeric || SizeofResource(module, numeric) != 2 || FindResourceA(0, "#1001", "CUSTOMTYPE") != numeric ||
        FindResourceW(0, (const Unit *)1001, L"CustomTypX"))
        ExitProcess(172);
    if (FindResourceW(0, L"#65536", L"CUSTOMTYPE") || GetLastError() != 87 ||
        FindResourceW(0, L"UNKNOWN", L"CUSTOMTYPE") || GetLastError() != 1814 ||
        LoadResource(module, h + 1) || SizeofResource(module + 1, h) || LockResource(p + 1))
        ExitProcess(173);
}

IMPORT unsigned SHCreateStreamOnFileEx(const Unit *, unsigned, unsigned, int, MemoryStream *, MemoryStream **);
static void test_file_stream(void) {
    Unit dir[260], path[260];
    MemoryStream *a, *b;
    unsigned n;
    char data[6];
    StreamStat stat;
    if (!GetTempPathW(260, dir) || !GetTempFileNameW(dir, L"STM", 0, path) ||
        SHCreateStreamOnFileEx(path, 0x1012, 0x80, 1, NULL, &a) ||
        a->v->write(a, "abcdef", 6, &n) || n != 6 || a->v->seek(a, -5, 2, NULL) ||
        a->v->clone(a, &b) || b->v->read(b, data, 1, &n) || n != 1 || data[0] != 'b' ||
        a->v->read(a, data, 2, &n) || n != 2 || data[0] != 'b' || data[1] != 'c')
        ExitProcess(212);
    if (a->v->release(a) || b->v->set_size(b, 4) || b->v->stat(b, &stat, 1) ||
        stat.size != 4 || b->v->commit(b, 0) || b->v->release(b))
        ExitProcess(213);
    if (SHCreateStreamOnFileEx(path, 0x40, 0, 0, NULL, &a) ||
        a->v->read(a, data, 6, &n) != 1 || n != 4 || data[3] != 'd' ||
        !a->v->write(a, "!", 1, &n) || a->v->release(a) || !DeleteFileW(path))
        ExitProcess(214);
}
