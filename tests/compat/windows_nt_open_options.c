// SPDX-License-Identifier: MIT
// NtCreateFile and NtOpenFile with FILE_DIRECTORY_FILE and
// FILE_NON_DIRECTORY_FILE: they refuse the other kind and make folders, but
// not for a request that is refused. The exit code is the line of the first failed check.
typedef unsigned U;
typedef unsigned short W;
#ifdef _WIN64
typedef unsigned long long P;
#else
typedef unsigned P;
#endif
#define API __declspec(dllimport)
#define S __stdcall
typedef struct { W length, capacity; const W *text; } String;
typedef struct { U size; P root; const String *name; U flags; void *security, *qos; } Attributes;
typedef struct { P status, information; } Io;
API U S NtCreateFile(P *, U, const Attributes *, Io *, void *, U, U, U, U, void *, U);
API U S NtOpenFile(P *, U, const Attributes *, Io *, U, U);
API int S CloseHandle(P);
API int S RemoveDirectoryW(const W *);
API int S DeleteFileW(const W *);
API U S GetFileAttributesW(const W *);
API __declspec(noreturn) void S ExitProcess(U);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
enum { OPEN = 1, CREATE, OPEN_IF, OVERWRITE, OVERWRITE_IF };
enum { DIRECTORY = 1, NO_DIRECTORY = 0x40, READ = 0x80100080, WRITE = 0xc0100080 };
#define FOLDER L"C:\\Users\\Public\\nt-open-options"
#define FILE FOLDER L"\\a.txt"

static P handle;
static Io io;
static U share = 7;
static U call(const W *path, U access, U disposition, U options) {
    U n = 0;
    while (path[n]) ++n;
    String name = {n * 2, n * 2 + 2, path};
    Attributes a = {sizeof a, 0, &name, 0x40, 0, 0};
    io.information = 99;
    U status = disposition ? NtCreateFile(&handle, access, &a, &io, 0, 0x80, share, disposition, options | 0x20, 0, 0)
                           : NtOpenFile(&handle, access, &a, &io, share, options | 0x20);
    if (!status) CloseHandle(handle);
    return status;
}
void start(void) {
    DeleteFileW(FILE);
    RemoveDirectoryW(FOLDER);
    #define DOS L"\\??\\"
    CHECK(call(DOS FOLDER, READ, OPEN, DIRECTORY) == 0xc0000034);
    CHECK(call(DOS FILE, READ, CREATE, DIRECTORY) == 0xc000003a);
    share = 8; // no such sharing mode: refused before anything is made
    CHECK(call(DOS FOLDER, READ, CREATE, DIRECTORY) == 0xc000000d);
    CHECK(call(DOS FOLDER, READ, OPEN_IF, DIRECTORY) == 0xc000000d);
    CHECK(GetFileAttributesW(FOLDER) == ~0u);
    share = 7;
    CHECK(!call(DOS FOLDER, READ, CREATE, DIRECTORY) && io.information == 2);
    CHECK(GetFileAttributesW(FOLDER) != ~0u && GetFileAttributesW(FOLDER) & 16);
    CHECK(call(DOS FOLDER, READ, CREATE, DIRECTORY) == 0xc0000035);
    CHECK(!call(DOS FOLDER, READ, OPEN_IF, DIRECTORY) && io.information == 1);
    CHECK(!call(DOS FOLDER, READ, OPEN, 0));
    CHECK(call(DOS FOLDER, READ, OPEN, NO_DIRECTORY) == 0xc00000ba);
    CHECK(call(DOS FOLDER, READ, 0, NO_DIRECTORY) == 0xc00000ba);
    CHECK(!call(DOS FOLDER, READ, 0, DIRECTORY));
    CHECK(call(DOS FOLDER, READ, OPEN, DIRECTORY | NO_DIRECTORY) == 0xc000000d);
    CHECK(call(DOS FOLDER, WRITE, OVERWRITE_IF, DIRECTORY) == 0xc000000d);

    CHECK(!call(DOS FILE, WRITE, CREATE, NO_DIRECTORY) && io.information == 2);
    CHECK(!(GetFileAttributesW(FILE) & 16));
    CHECK(!call(DOS FILE, READ, 0, NO_DIRECTORY));
    CHECK(call(DOS FILE, READ, 0, DIRECTORY) == 0xc0000103);
    CHECK(call(DOS FILE, READ, OPEN_IF, DIRECTORY) == 0xc0000103);
    // The same file by its name below the open folder.
    P folder;
    String name = {sizeof DOS FOLDER - 2, sizeof DOS FOLDER, DOS FOLDER}, below = {10, 12, L"a.txt"}, full = {12, 14, L"\\a.txt"};
    Attributes a = {sizeof a, 0, &name, 0x40, 0, 0};
    CHECK(!NtOpenFile(&folder, READ, &a, &io, 7, DIRECTORY | 0x20) && folder && io.information == 1);
    a.root = folder, a.name = &below;
    CHECK(!NtOpenFile(&handle, READ, &a, &io, 7, NO_DIRECTORY | 0x20) && CloseHandle(handle));
    a.name = &full;
    CHECK(NtOpenFile(&handle, READ, &a, &io, 7, 0x20) == 0xc000003b);
    CHECK(CloseHandle(folder));
    CHECK(DeleteFileW(FILE) && RemoveDirectoryW(FOLDER));
    ExitProcess(0);
}
