// SPDX-License-Identifier: MIT
// Shortcut with application properties: written, checked in the file and read
// back by a second object. Exit code 0, otherwise the number of the check.
#include <stdint.h>
#ifdef _WIN64
typedef uint64_t usize;
#else
typedef uint32_t usize;
#endif
#define IMPORT __declspec(dllimport)
#define API __stdcall
IMPORT void API ExitProcess(uint32_t);
IMPORT usize API CreateFileW(const uint16_t *, uint32_t, uint32_t, void *, uint32_t, uint32_t, usize);
IMPORT int API ReadFile(usize, void *, uint32_t, uint32_t *, void *);
IMPORT int API CloseHandle(usize);
IMPORT int API DeleteFileW(const uint16_t *);
IMPORT uint32_t API GetFileAttributesW(const uint16_t *);
IMPORT void API SHAddToRecentDocs(uint32_t, const void *);
IMPORT uint32_t API CoInitializeEx(void *, uint32_t);
IMPORT uint32_t API CoCreateInstance(const void *, void *, uint32_t, const void *, void **);
IMPORT uint32_t API PropVariantClear(void *);

typedef struct { uint32_t a; uint16_t b, c; uint8_t d[8]; } Guid;
typedef struct { Guid format; uint32_t id; } Key;
typedef struct {
    uint16_t type, reserved[3];
    union { uint64_t number; const uint16_t *text; const Guid *guid; };
#ifdef _WIN64
    uint64_t extra;
#endif
} Value;
typedef struct { void **v; } Object;
#define CALL1(o, slot, a) ((uint32_t(API *)(void *, usize))(o)->v[slot])((o), (usize)(a))
#define CALL2(o, slot, a, b) ((uint32_t(API *)(void *, usize, usize))(o)->v[slot])((o), (usize)(a), (usize)(b))
#define CALL4(o, slot, a, b, c, d) \
    ((uint32_t(API *)(void *, usize, usize, usize, usize))(o)->v[slot])((o), (usize)(a), (usize)(b), (usize)(c), (usize)(d))
#define CALL0(o, slot) ((uint32_t(API *)(void *))(o)->v[slot])(o)
#define CHECK(n, c) do { if (!(c)) ExitProcess(n); } while (0)

static const Guid class_link = {0x00021401, 0, 0, {0xc0, 0, 0, 0, 0, 0, 0, 0x46}};
static const Guid link_wide = {0x000214f9, 0, 0, {0xc0, 0, 0, 0, 0, 0, 0, 0x46}};
static const Guid persist = {0x0000010b, 0, 0, {0xc0, 0, 0, 0, 0, 0, 0, 0x46}};
static const Guid store = {0x886d8eeb, 0x8cf2, 0x4446, {0x8d, 0x02, 0xcd, 0xba, 0x1d, 0xbd, 0xcf, 0x99}};
#define MODEL {0x9f4c2855, 0x9f79, 0x4b39, {0xa8, 0xd0, 0xe1, 0xd4, 0x2d, 0xe1, 0xd5, 0xf3}}
static const Key app_id = {MODEL, 5}, hidden = {MODEL, 8}, pin = {MODEL, 12}, other = {{1, 2, 3, {4}}, 7};
static const uint16_t path[] = u"C:\\shell-link-test.lnk", id[] = u"Example.App.1";
static uint8_t file[4096];

static int equal(const uint16_t *a, const uint16_t *b) {
    while (*a && *a == *b) ++a, ++b;
    return *a == *b;
}
static uint32_t find(uint32_t size, uint32_t value) {
    for (uint32_t i = 0; i + 4 <= size; ++i)
        if (*(uint32_t *)(file + i) == value) return i;
    return 0;
}

#ifndef _WIN64
void start(void) __asm__("_start");
#endif
void start(void) {
    Object *link, *props, *disk, *same;
    CHECK(1, CoInitializeEx(0, 2) <= 1);
    CHECK(2, !CoCreateInstance(&class_link, 0, 1, &link_wide, (void **)&link));
    CHECK(3, !CALL2(link, 0, &store, (void **)&props));
    CHECK(4, !CALL2(props, 0, &link_wide, (void **)&same) && same == link);
    CALL0(same, 2);
    CHECK(5, !CALL1(link, 20, u"C:\\Windows\\System32\\cmd.exe"));
    CHECK(6, !CALL1(link, 7, u"Example"));
    uint32_t count = 9;
    CHECK(7, !CALL1(props, 3, &count) && !count);
    CHECK(8, !CALL2(props, 6, &app_id, (&(Value){.type = 31, .text = u"Old"})));
    // A BSTR is kept as VT_LPWSTR, as setup programs of Inno Setup give the id.
    static const struct { uint32_t bytes; uint16_t text[6]; } bstr = {10, u"Basic"};
    Value kept;
    CHECK(50, !CALL2(props, 6, &app_id, (&(Value){.type = 8, .text = bstr.text})));
    CHECK(51, !CALL2(props, 5, &app_id, &kept) && kept.type == 31 && equal(kept.text, bstr.text) && !PropVariantClear(&kept));
    CHECK(52, !CALL2(props, 6, &app_id, (&(Value){.type = 8})));
    CHECK(53, !CALL2(props, 5, &app_id, &kept) && kept.type == 31 && !*kept.text && !PropVariantClear(&kept));
    CHECK(9, !CALL2(props, 6, &hidden, (&(Value){.type = 11, .number = 0xffff})));
    CHECK(10, !CALL2(props, 6, &other, (&(Value){.type = 72, .guid = &store})));
    CHECK(11, !CALL2(props, 6, &pin, (&(Value){.type = 19, .number = 1})));
    CHECK(12, !CALL2(props, 6, &app_id, (&(Value){.type = 31, .text = id})));
    CHECK(13, CALL2(props, 6, &app_id, (&(Value){.type = 0x2011})) == 0x80020008);
    CHECK(14, !CALL1(props, 3, &count) && count == 4);
    CHECK(15, !CALL2(props, 6, &pin, (&(Value){0})) && !CALL1(props, 3, &count) && count == 3);
    CHECK(16, !CALL0(props, 7));
    CHECK(17, !CALL2(link, 0, &persist, (void **)&disk));
    CHECK(18, !CALL2(disk, 6, path, 1));
    CALL0(disk, 2), CALL0(props, 2);
    CHECK(19, !CALL0(link, 2));

    uint32_t size = 0;
    usize f = CreateFileW(path, 0x80000000u, 1, 0, 3, 0, 0);
    CHECK(20, f != (usize)-1 && ReadFile(f, file, sizeof file, &size, 0));
    CloseHandle(f);
    uint32_t at = find(size, 0xa0000009u);
    CHECK(21, at > 4);
    at -= 4;
    CHECK(22, at + *(uint32_t *)(file + at) + 4 == size && !*(uint32_t *)(file + size - 4));
    CHECK(23, *(uint32_t *)(file + at + 12) == 0x53505331);

    CHECK(30, !CoCreateInstance(&class_link, 0, 1, &persist, (void **)&disk));
    CHECK(31, !CALL2(disk, 5, path, 0));
    CHECK(32, !CALL2(disk, 0, &store, (void **)&props));
    Value v;
    CHECK(33, !CALL2(props, 5, &app_id, &v) && v.type == 31 && equal(v.text, id));
    CHECK(34, !PropVariantClear(&v));
    CHECK(35, !CALL2(props, 5, &hidden, &v) && v.type == 11 && (uint16_t)v.number == 0xffff);
    CHECK(36, !CALL2(props, 5, &other, &v) && v.type == 72 && v.guid->a == store.a && v.guid->d[7] == 0x99);
    CHECK(37, !PropVariantClear(&v));
    CHECK(38, !CALL2(props, 5, &pin, &v) && !v.type);
    Key key;
    CHECK(39, !CALL1(props, 3, &count) && count == 3 && !CALL2(props, 4, 2u, &key) && CALL2(props, 4, 3u, &key));
    CHECK(40, !CALL2(disk, 0, &link_wide, (void **)&link));
    uint16_t text[64];
    CHECK(41, !CALL4(link, 3, text, 64, (void *)0, 0u) && equal(text, u"C:\\Windows\\System32\\cmd.exe"));
    CALL0(link, 2), CALL0(props, 2);
    CHECK(42, !CALL0(disk, 2));
    CHECK(43, DeleteFileW(path));

    // Documents of the user become shortcuts named after the file.
#define RECENT u"C:\\Users\\Default\\AppData\\Roaming\\Microsoft\\Windows\\Recent\\"
    static const uint16_t document[] = u"C:\\Windows\\Temp\\recent test.txt", entry[] = RECENT u"recent test.txt.lnk";
    f = CreateFileW(document, 0x40000000, 0, 0, 2, 0, 0);
    CHECK(50, f != (usize)-1 && CloseHandle(f));
    SHAddToRecentDocs(3, document);
    CHECK(51, !CoCreateInstance(&class_link, 0, 1, &persist, (void **)&disk) && !CALL2(disk, 5, entry, 0));
    CHECK(52, !CALL2(disk, 0, &link_wide, (void **)&link));
    CHECK(53, !CALL4(link, 3, text, 64, (void *)0, 0u) && equal(text, document));
    CHECK(54, DeleteFileW(entry));
    SHAddToRecentDocs(6, link); // the same document, named by a shortcut
    CHECK(55, GetFileAttributesW(entry) != ~0u && DeleteFileW(entry));
    CALL0(link, 2), CALL0(disk, 2);
    SHAddToRecentDocs(2, "C:\\Windows\\Temp\\recent test.txt");
    CHECK(56, GetFileAttributesW(entry) != ~0u);
    CHECK(57, DeleteFileW(document));
    SHAddToRecentDocs(3, u"C:\\Windows\\Temp\\recent missing.txt");
    CHECK(58, GetFileAttributesW(RECENT u"recent missing.txt.lnk") == ~0u);
    SHAddToRecentDocs(3, 0); // empties the list
    CHECK(59, GetFileAttributesW(entry) == ~0u);
    ExitProcess(0);
}
