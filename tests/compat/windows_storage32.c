// SPDX-License-Identifier: MIT
// PE32 compound file writer. Run in a disposable guest. Leave C:\test.stg
// for independent inspection of the directory, mini stream and FAT chains.
#include <stddef.h>
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
typedef struct Stream Stream;
typedef struct Storage Storage;
typedef struct {
    W *name;
    U type;
    uint64_t size;
    U times[6], mode, locks, clsid[4], state, reserved;
} Stat;
struct Stream {
    const struct {
        void *query;
        U (__stdcall *add)(Stream *);
        U (__stdcall *release)(Stream *);
        U (__stdcall *read)(Stream *, void *, U, U *);
        U (__stdcall *write)(Stream *, const void *, U, U *);
        U (__stdcall *seek)(Stream *, int64_t, U, uint64_t *);
        U (__stdcall *set_size)(Stream *, uint64_t);
        U (__stdcall *copy_to)(Stream *, Stream *, uint64_t, uint64_t *, uint64_t *);
        void *commit, *revert, *lock, *unlock;
        U (__stdcall *stat)(Stream *, Stat *, U);
        U (__stdcall *clone)(Stream *, Stream **);
    } *v;
};
struct Storage {
    const struct {
        void *query, *add;
        U (__stdcall *release)(Storage *);
        U (__stdcall *create)(Storage *, const W *, U, U, U, Stream **);
        U (__stdcall *open)(Storage *, const W *, void *, U, U, Stream **);
        U (__stdcall *create_storage)(Storage *, const W *, U, U, U, Storage **);
        U (__stdcall *open_storage)(Storage *, const W *, Storage *, U, W **, U, Storage **);
        void *copy, *move;
        U (__stdcall *commit)(Storage *, U);
    } *v;
};

typedef struct Bytes Bytes;
struct Bytes {
    const struct {
        void *query, *add;
        U (__stdcall *release)(Bytes *);
        U (__stdcall *read)(Bytes *, uint64_t, void *, U, U *);
        void *write, *flush, *resize, *lock, *unlock;
        U (__stdcall *stat)(Bytes *, Stat *, U);
    } *v;
};

#define API __declspec(dllimport) __stdcall
API __declspec(noreturn) void ExitProcess(U);
API U StgCreateDocfile(const W *, U, U, Storage **);
API U CreateILockBytesOnHGlobal(void *, int, Bytes **);
API U GetHGlobalFromILockBytes(Bytes *, void **);
API U StgIsStorageILockBytes(Bytes *);
API U StgCreateDocfileOnILockBytes(Bytes *, U, U, Storage **);
API U StgOpenStorageOnILockBytes(Bytes *, Storage *, U, W **, U, Storage **);
API U CreateFileW(const W *, U, U, void *, U, U, U);
API int ReadFile(U, void *, U, U *, void *);
API int CloseHandle(U);
API U GetFileAttributesW(const W *);
API U GetLastError(void);
API int DeleteFileW(const W *);
enum { MODE = 0x1012 }; // STGM_CREATE | STGM_READWRITE | STGM_SHARE_EXCLUSIVE
static const W path[] = L"C:\\test.stg";

static void check_replacement(Storage *file) {
    Stream *s = NULL, *clone = NULL, *bad = (Stream *)1;
    if (file->v->create(file, L"Small", MODE, 0, 0, &s) || !s) ExitProcess(50);
    if (file->v->create(file, L"SMALL", MODE, 0, 0, &bad) != 0x80030005 || bad)
        ExitProcess(51);
    if (s->v->clone(s, &clone) || !clone || clone == s) ExitProcess(52);
    s->v->release(s);
    bad = (Stream *)1;
    if (file->v->create(file, L"Small", MODE, 0, 0, &bad) != 0x80030005 || bad)
        ExitProcess(53);
    // Seeking beyond EOF is legal. The first byte beyond the maximum
    // stream size must fail without growing the block or moving its cursor.
    const uint64_t limit = 4 * 1024 * 1024;
    uint64_t pos = 0;
    if (clone->v->seek(clone, limit, 0, &pos) || pos != limit) ExitProcess(54);
    U done = 1;
    if (clone->v->write(clone, "x", 1, &done) != 0x80030070 || done) ExitProcess(55);
    if (clone->v->seek(clone, 0, 1, &pos) || pos != limit ||
        clone->v->seek(clone, 0, 2, &pos) || pos) ExitProcess(56);
    clone->v->release(clone);
}

static void check_stream(Storage *file, const W *name, U size, U base) {
    Stream *s = NULL;
    if (file->v->create(file, name, MODE, 0, 0, &s) || !s) ExitProcess(base);
    static uint8_t input[4608], output[4609];
    for (U i = 0; i < size; ++i) input[i] = (uint8_t)(base + i * 7);
    U done = 0;
    if (s->v->write(s, input, size, &done) || done != size) ExitProcess(base + 1);
    uint64_t pos = UINT64_MAX;
    if ((int32_t)s->v->seek(s, -1, 0, &pos) >= 0) ExitProcess(base + 2);
    if (s->v->seek(s, 0, 0, &pos) || pos) ExitProcess(base + 3);
    output[size] = 0x55;
    if (s->v->read(s, output, size + 1, &done) != 1 || done != size || output[size] != 0x55)
        ExitProcess(base + 4);
    for (U i = 0; i < size; ++i)
        if (input[i] != output[i]) ExitProcess(base + 5);
    s->v->release(s);
}

static void check_open(Storage *file) {
    Stream *s = NULL, *clone = NULL, *bad = (Stream *)1;
    if (file->v->open(file, L"Missing", NULL, 0x10, 0, &bad) != 0x80030002 || bad)
        ExitProcess(60);
    if (file->v->open(file, L"sMaLl", NULL, 0x10, 0, &s) || !s) ExitProcess(61);
    U done = 1;
    uint8_t bytes[2] = {0};
    if (s->v->write(s, "!", 1, &done) != 0x80030005 || done ||
        s->v->set_size(s, 1) != 0x80030005) ExitProcess(62);
    if (s->v->read(s, bytes, 2, &done) || done != 2 || bytes[0] != 20 || bytes[1] != 27)
        ExitProcess(63);
    if (s->v->clone(s, &clone) || !clone) ExitProcess(64);
    Stat info;
    if (clone->v->stat(clone, &info, 1) || info.mode != 0x10) ExitProcess(72);
    uint64_t written = 1;
    if (clone->v->seek(clone, 0, 0, NULL) ||
        s->v->copy_to(s, clone, 2, NULL, &written) != 0x80030005 || written) ExitProcess(73);
    if (clone->v->read(clone, bytes, 2, &done) || done != 2 ||
        bytes[0] != 20 || bytes[1] != 27) ExitProcess(74);
    s->v->release(s);
    if (clone->v->write(clone, "!", 1, &done) != 0x80030005 || done) ExitProcess(65);
    bad = (Stream *)1;
    if (file->v->open(file, L"SMALL", NULL, 0x12, 0, &bad) != 0x80030005 || bad)
        ExitProcess(66);
    clone->v->release(clone);
    if (file->v->open(file, L"Small", NULL, 0x12, 0, &s) || !s) ExitProcess(67);
    if (s->v->stat(s, &info, 1) || info.mode != 0x12) ExitProcess(75);
    if (s->v->write(s, "!", 1, &done) || done != 1) ExitProcess(68);
    s->v->release(s);
    if (file->v->open(file, L"small", NULL, 0x12, 0, &s) || !s) ExitProcess(69);
    if (s->v->read(s, bytes, 2, &done) || done != 2 || bytes[0] != '!' || bytes[1] != 27)
        ExitProcess(70);
    // Restore the original pattern for the independent CFB checks.
    bytes[0] = 20;
    if (s->v->seek(s, 0, 0, NULL) || s->v->write(s, bytes, 1, &done) || done != 1)
        ExitProcess(71);
    s->v->release(s);
}

static void check_nested(Storage *file) {
    Storage *child = (Storage *)1, *bad = (Storage *)1;
    if (file->v->open_storage(file, L"Child", NULL, 0x12, NULL, 0, &child)
        != 0x80030002 || child) ExitProcess(80);
    if (file->v->create_storage(file, L"Child", MODE, 0, 0, &child) || !child)
        ExitProcess(81);
    // The same name in the root must remain independent.
    Stream *s = NULL;
    if (child->v->create(child, L"Small", MODE, 0, 0, &s) || !s) ExitProcess(82);
    U done = 0;
    if (s->v->write(s, "A", 1, &done) || done != 1) ExitProcess(83);
    if (file->v->open_storage(file, L"child", NULL, 0x12, NULL, 0, &bad)
        != 0x80030005 || bad) ExitProcess(84);
    child->v->release(child);
    bad = (Storage *)1;
    if (file->v->open_storage(file, L"CHILD", NULL, 0x10, NULL, 0, &bad)
        != 0x80030005 || bad) ExitProcess(85);
    if (s->v->write(s, "B", 1, &done) || done != 1) ExitProcess(86);
    s->v->release(s);

    if (file->v->open_storage(file, L"child", NULL, 0x12, NULL, 0, &child) || !child)
        ExitProcess(87);
    if (child->v->open(child, L"SMALL", NULL, 0x12, 0, &s) || !s) ExitProcess(88);
    if (s->v->write(s, "C", 1, &done) || done != 1) ExitProcess(89);
    s->v->release(s);
    child->v->release(child);

    if (file->v->open_storage(file, L"Child", NULL, 0x10, NULL, 0, &child) || !child)
        ExitProcess(90);
    Stream *denied = (Stream *)1;
    if (child->v->open(child, L"Small", NULL, 0x12, 0, &denied)
        != 0x80030005 || denied) ExitProcess(91);
    denied = (Stream *)1;
    if (child->v->create(child, L"New", MODE, 0, 0, &denied)
        != 0x80030005 || denied) ExitProcess(92);
    bad = (Storage *)1;
    if (child->v->create_storage(child, L"New", MODE, 0, 0, &bad)
        != 0x80030005 || bad) ExitProcess(93);
    if (child->v->open(child, L"Small", NULL, 0x10, 0, &s) || !s) ExitProcess(94);
    uint8_t bytes[2];
    if (s->v->read(s, bytes, 2, &done) || done != 2 || bytes[0] != 'C' || bytes[1] != 'B')
        ExitProcess(95);
    if (s->v->write(s, "!", 1, &done) != 0x80030005 || done) ExitProcess(96);
    s->v->release(s);
    child->v->release(child);
}

// More entries than the first table holds, in one storage.
static void check_many(Storage *file) {
    Storage *many = NULL;
    if (file->v->create_storage(file, L"Many", MODE, 0, 0, &many) || !many) ExitProcess(100);
    uint16_t name[] = L"N000";
    for (U round = 0; round < 2; ++round)
        for (U i = 0; i < 300; ++i) {
            name[1] = (uint16_t)('0' + i / 100), name[2] = (uint16_t)('0' + i / 10 % 10), name[3] = (uint16_t)('0' + i % 10);
            Stream *s = NULL;
            U done = 0, value = i;
            if (round ? many->v->open(many, name, NULL, 0x10, 0, &s) : many->v->create(many, name, MODE, 0, 0, &s)) ExitProcess(101);
            if (!round && (s->v->write(s, &value, 4, &done) || done != 4)) ExitProcess(102);
            if (round && (s->v->read(s, &value, 4, &done) || done != 4 || value != i)) ExitProcess(103);
            s->v->release(s);
        }
    many->v->release(many);
}

static void check_file(void) {
    static const uint8_t signature[8] = {0xd0,0xcf,0x11,0xe0,0xa1,0xb1,0x1a,0xe1};
    U h = CreateFileW(path, 0x80000000u, 0, NULL, 3, 0, 0);
    if (h == UINT32_MAX) ExitProcess(40);
    uint8_t header[512];
    U n = 0;
    if (!ReadFile(h, header, sizeof header, &n, NULL) || n != sizeof header || !CloseHandle(h))
        ExitProcess(41);
    for (U i = 0; i < sizeof signature; ++i)
        if (header[i] != signature[i]) ExitProcess(42);
}

static void check_delete_on_release(void) {
    static const W temporary[] = L"C:\\scratch.stg";
    Storage *root = NULL;
    Stream *child = NULL;
    U done = 0;
    if (StgCreateDocfile(temporary, MODE | 0x04000000u, 0, &root) || !root) ExitProcess(110);
    if (root->v->create(root, L"Data", MODE, 0, 0, &child) || !child) ExitProcess(111);
    root->v->release(root);
    if (child->v->write(child, "X", 1, &done) || done != 1) ExitProcess(112);
    if (GetFileAttributesW(temporary) == UINT32_MAX) ExitProcess(113);
    child->v->release(child);
    if (GetFileAttributesW(temporary) != UINT32_MAX || GetLastError() != 2) ExitProcess(114);
}

// An ordinary exclusive document must survive until explicitly deleted.
static void check_exclusive_delete(void) {
    static const W name[] = L"C:\\exclusive.stg";
    Storage *root = NULL;
    Stream *stream = NULL, *clone = NULL;
    if (StgCreateDocfile(name, MODE, 0, &root) || !root) ExitProcess(120);
    if (root->v->create(root, L"Index", MODE, 0, 0, &stream) || !stream) ExitProcess(121);
    stream->v->add(stream);
    root->v->release(root);
    stream->v->release(stream);
    if (DeleteFileW(name) || GetLastError() != 32) ExitProcess(122);
    if (stream->v->clone(stream, &clone) || !clone || clone == stream) ExitProcess(123);
    stream->v->release(stream);
    if (DeleteFileW(name) || GetLastError() != 32) ExitProcess(124);
    clone->v->release(clone);
    if (!DeleteFileW(name)) ExitProcess(125);
    if (GetFileAttributesW(name) != UINT32_MAX || GetLastError() != 2) ExitProcess(126);
}

// Exercise mini sectors and ordinary sectors across a complete release and
// reopen. Check each byte again through a read-only IStorage.
static void check_memory(void) {
    Bytes *b = NULL;
    Storage *root = (Storage *)1;
    if (StgCreateDocfileOnILockBytes(NULL, MODE, 0, &root) != 0x80030009 || root) ExitProcess(146);
    root = (Storage *)1;
    if (StgOpenStorageOnILockBytes(NULL, NULL, 0x10, NULL, 0, &root) != 0x80030009 || root) ExitProcess(147);
    root = (Storage *)1;
    if (CreateILockBytesOnHGlobal(NULL, 1, &b) || !b) ExitProcess(130);
    if (StgOpenStorageOnILockBytes(b, NULL, 0x10, NULL, 0, &root) != 0x800300fb || root) ExitProcess(131);
    if (StgCreateDocfileOnILockBytes(b, MODE, 1, &root) != 0x80030057 || root) ExitProcess(132);
    if (StgCreateDocfileOnILockBytes(b, MODE, 0, &root) || !root) ExitProcess(133);
    static uint8_t input[4608], output[4608];
    static const W *const names[] = {L"Mini", L"Regular"};
    static const U sizes[] = {73, sizeof input};
    for (U i = 0; i < 2; ++i) {
        for (U n = 0; n < sizes[i]; ++n) input[n] = (uint8_t)(i * 31 + n * 13 + (n >> 8));
        Stream *stream = NULL;
        U done = 0;
        if (root->v->create(root, names[i], MODE, 0, 0, &stream) || !stream) ExitProcess(134);
        if (stream->v->write(stream, input, sizes[i], &done) || done != sizes[i]) ExitProcess(135);
        stream->v->release(stream);
    }
    if (root->v->commit(root, 0) || root->v->release(root)) ExitProcess(136);
    void *handle = NULL;
    Stat info;
    if (GetHGlobalFromILockBytes(b, &handle) || !handle || StgIsStorageILockBytes(b)) ExitProcess(137);
    if (b->v->stat(b, &info, 1) || info.type != 3 || info.size < sizeof input) ExitProcess(138);
    U done = 0;
    uint8_t header[2];
    if (b->v->read(b, 28, header, 2, &done) || done != 2 || header[0] != 0xfe || header[1] != 0xff)
        ExitProcess(139);
    if (StgOpenStorageOnILockBytes(b, NULL, 0x10, NULL, 0, &root) || !root) ExitProcess(140);
    b->v->release(b); // The open storage must retain the bytes.
    for (U i = 0; i < 2; ++i) {
        Stream *stream = NULL;
        if (root->v->open(root, names[i], NULL, 0x10, 0, &stream) || !stream) ExitProcess(141);
        done = 0;
        if (stream->v->read(stream, output, sizes[i], &done) || done != sizes[i]) ExitProcess(142);
        for (U n = 0; n < sizes[i]; ++n)
            if (output[n] != (uint8_t)(i * 31 + n * 13 + (n >> 8))) ExitProcess(143);
        if (stream->v->write(stream, input, 1, &done) != 0x80030005 || done) ExitProcess(144);
        stream->v->release(stream);
    }
    if (root->v->release(root)) ExitProcess(145);
}

void mainCRTStartup(void) {
    Storage *file = (Storage *)1;
    if (StgCreateDocfile(path, MODE, 1, &file) != 0x80030057 || file) ExitProcess(10);
    if (StgCreateDocfile(path, MODE, 0, &file) || !file) ExitProcess(11);
    Stream *bad = (Stream *)1;
    if (file->v->create(file, L"Bad", MODE, 1, 0, &bad) != 0x80030057 || bad)
        ExitProcess(12);
    bad = (Stream *)1;
    if (file->v->create(file, L"01234567890123456789012345678901", MODE, 0, 0, &bad)
        != 0x800300fc || bad) ExitProcess(13);
    check_replacement(file);
    // Both cursors are gone, so STGM_CREATE must now replace the stream.
    check_stream(file, L"Small", 73, 20);
    check_stream(file, L"Large", 4608, 30);
    check_nested(file);
    check_open(file);
    check_many(file);
    bad = (Stream *)1;
    if (file->v->create(file, L"small", 0x12, 0, 0, &bad) != 0x80030050 || bad)
        ExitProcess(14);
    if (file->v->commit(file, 0)) ExitProcess(15);
    if (file->v->release(file)) ExitProcess(16);
    check_file();
    check_delete_on_release();
    check_exclusive_delete();
    check_memory();
    ExitProcess(0);
}
