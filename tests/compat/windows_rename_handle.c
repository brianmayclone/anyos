// SPDX-License-Identifier: MIT
// SetFileInformationByHandle with FileRenameInfo, the way Qt 6 saves files.
// The exit code is the line of the failed check. PE32 and PE32+.
#define WIN32_LEAN_AND_MEAN
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <stddef.h>
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
#define DIR L"C:\\Users\\Public\\"
enum { ALL = FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, HEAD = offsetof(FILE_RENAME_INFO, FileName) };
static const WCHAR a[] = DIR L"rename-a.tmp", b[] = DIR L"rename-b.tmp", c[] = DIR L"rename-c.tmp";

static HANDLE file(const WCHAR *name, DWORD access, DWORD share, DWORD how, DWORD flags) {
    return CreateFileW(name, access, share, NULL, how, flags, NULL);
}
static int there(const WCHAR *name) { return GetFileAttributesW(name) != INVALID_FILE_ATTRIBUTES; }
static int put(HANDLE h, char text) {
    DWORD n;
    return WriteFile(h, &text, 1, &n, NULL) && n == 1;
}
static void make(const WCHAR *name, char text) {
    HANDLE h = file(name, GENERIC_WRITE, 0, CREATE_ALWAYS, 0);
    CHECK(h != INVALID_HANDLE_VALUE && put(h, text) && CloseHandle(h));
}
// The first character of a file, 0 without it. `size` has to fit.
static char first(const WCHAR *name, DWORD size) {
    char text = 0;
    DWORD n;
    HANDLE h = file(name, GENERIC_READ, ALL, OPEN_EXISTING, 0);
    if (h == INVALID_HANDLE_VALUE) return 0;
    int ok = GetFileSize(h, NULL) == size && ReadFile(h, &text, 1, &n, NULL) && n == 1;
    CloseHandle(h);
    return ok ? text : 0;
}
static DWORD request(HANDLE h, const WCHAR *name, int replace, HANDLE root, int longer, int less) {
    static union { FILE_RENAME_INFO info; char room[1024]; } u;
    int n = 0;
    while (name[n]) u.info.FileName[n] = name[n], ++n;
    u.info.ReplaceIfExists = (BOOLEAN)replace;
    u.info.RootDirectory = root;
    u.info.FileNameLength = (DWORD)(n * 2 + longer);
    SetLastError(0);
    return SetFileInformationByHandle(h, FileRenameInfo, &u, (DWORD)(HEAD + n * 2 - less)) ? 0 : GetLastError();
}
static DWORD move(HANDLE h, const WCHAR *name, int replace) { return request(h, name, replace, NULL, 0, 0); }
static void clean(void) { DeleteFileW(a), DeleteFileW(b), DeleteFileW(c); }

// Another thread takes the name of the open file away and gives it to a new one.
static HANDLE go, done;
static DWORD WINAPI thief(void *unused) {
    (void)unused;
    for (;;) {
        WaitForSingleObject(go, INFINITE);
        if (MoveFileExW(a, b, MOVEFILE_REPLACE_EXISTING)) {
            HANDLE h = file(a, GENERIC_WRITE, ALL, CREATE_NEW, 0);
            if (h != INVALID_HANDLE_VALUE) put(h, 'n'), CloseHandle(h);
        }
        SetEvent(done);
    }
}

void start(void) {
    enum { ACCESS = GENERIC_READ | GENERIC_WRITE | DELETE, SHARE = FILE_SHARE_READ | FILE_SHARE_WRITE };
    clean();
    // A temporary file becomes the document, also in the place of an old one.
    HANDLE h = file(a, ACCESS, SHARE, CREATE_NEW, 0);
    CHECK(h != INVALID_HANDLE_VALUE && put(h, '1') && FlushFileBuffers(h));
    CHECK(!move(h, b, 0) && !there(a) && there(b));
    CHECK(put(h, '2') && FlushFileBuffers(h) && CloseHandle(h) && first(b, 2) == '1');
    h = file(a, ACCESS, SHARE, CREATE_NEW, 0);
    CHECK(h != INVALID_HANDLE_VALUE && put(h, '3'));
    CHECK(move(h, b, 0) == ERROR_ALREADY_EXISTS && there(a) && first(b, 2) == '1');
    // An open file is not replaced. Both stay as they are.
    HANDLE other = file(b, GENERIC_READ, ALL, OPEN_EXISTING, 0);
    CHECK(other != INVALID_HANDLE_VALUE && move(h, b, 1) == ERROR_ACCESS_DENIED && there(a) && first(b, 2) == '1');
    CloseHandle(other);
    other = file(b, GENERIC_READ, FILE_SHARE_READ, OPEN_EXISTING, 0);
    DWORD error = move(h, b, 1);
    CHECK(error == ERROR_SHARING_VIOLATION || error == ERROR_ACCESS_DENIED);
    CHECK(CloseHandle(other) && there(a) && first(b, 2) == '1');
    CHECK(SetFileAttributesW(b, FILE_ATTRIBUTE_READONLY) && move(h, b, 1) == ERROR_ACCESS_DENIED && there(a));
    CHECK(SetFileAttributesW(b, FILE_ATTRIBUTE_NORMAL) && first(b, 2) == '1');
    CHECK(!move(h, b, 1) && !there(a) && CloseHandle(h) && first(b, 1) == '3');

    // Its own name, another spelling of it, other drives and folders
    h = file(b, ACCESS, ALL, OPEN_EXISTING, 0);
    CHECK(!move(h, b, 0) && !move(h, DIR L"RENAME-b.tmp", 0));
    WIN32_FIND_DATAW found;
    HANDLE search = FindFirstFileW(DIR L"rename-?.tmp", &found);
    CHECK(search != INVALID_HANDLE_VALUE && FindClose(search) && found.cFileName[0] == 'R' && found.cFileName[7] == 'b');
    CHECK(!move(h, L"\\\\?\\C:\\Users\\Public\\rename-b.tmp", 0));
    CHECK(move(h, L"D:\\rename-b.tmp", 1) == ERROR_NOT_SAME_DEVICE);
    CHECK(move(h, DIR L"no such folder\\b.tmp", 1) == ERROR_PATH_NOT_FOUND);
    CHECK(move(h, L"C:\\Users\\Public", 1) == ERROR_ACCESS_DENIED);
    CHECK(move(h, DIR L"b*.tmp", 1) == ERROR_INVALID_NAME);
    static const WCHAR guarded[] = L"C:\\Windows\\System32\\rename-b.tmp";
    HANDLE probe = file(guarded, GENERIC_WRITE, 0, CREATE_NEW, FILE_FLAG_DELETE_ON_CLOSE);
    if (probe == INVALID_HANDLE_VALUE) { // an ordinary user
        CHECK(move(h, guarded, 1) == ERROR_ACCESS_DENIED && !there(guarded) && first(b, 1) == '3');
        static const char note[] = "a protected folder was refused\r\n";
        DWORD written;
        WriteFile(GetStdHandle(STD_OUTPUT_HANDLE), note, sizeof note - 1, &written, NULL);
    } else CloseHandle(probe);
    // Requests that do not fit
    CHECK(request(h, c, 0, h, 0, 0) && request(h, c, 0, NULL, 2, 0) == ERROR_INVALID_PARAMETER);
    CHECK(request(h, c, 0, NULL, -1, 0) == ERROR_INVALID_PARAMETER && request(h, c, 0, NULL, 0, sizeof c) == ERROR_BAD_LENGTH);
    CHECK(there(b) && !there(c) && CloseHandle(h));
    h = file(b, GENERIC_READ | GENERIC_WRITE, ALL, OPEN_EXISTING, 0);
    CHECK(move(h, c, 0) == ERROR_ACCESS_DENIED && CloseHandle(h) && there(b)); // without DELETE

    // Other handles to the file follow it.
    h = file(b, ACCESS, ALL, OPEN_EXISTING, 0);
    other = file(b, GENERIC_READ | GENERIC_WRITE | DELETE, ALL, OPEN_EXISTING, FILE_FLAG_DELETE_ON_CLOSE);
    HANDLE copy;
    CHECK(other != INVALID_HANDLE_VALUE && DuplicateHandle(GetCurrentProcess(), h, GetCurrentProcess(), &copy, 0, FALSE, DUPLICATE_SAME_ACCESS));
    CHECK(!move(h, c, 0) && there(c));
    make(b, 'x'); // a new file with the old name
    CHECK(SetFilePointer(copy, 0, NULL, FILE_BEGIN) == 0 && put(copy, '7') && put(copy, '8') && FlushFileBuffers(copy));
    char text[3] = "";
    DWORD n;
    CHECK(ReadFile(other, text, 3, &n, NULL) && n == 2 && text[0] == '7' && text[1] == '8' && put(other, '9'));
    CHECK(FlushFileBuffers(other) && CloseHandle(h) && CloseHandle(copy) && first(c, 3) == '7' && first(b, 1) == 'x');
    CHECK(CloseHandle(other) && !there(c) && first(b, 1) == 'x');
    clean();

    // The same after MoveFileEx: the file goes away, not a new one with its old name.
    h = file(a, ACCESS, ALL, CREATE_NEW, FILE_FLAG_DELETE_ON_CLOSE);
    CHECK(put(h, 'd') && MoveFileExW(a, b, 0));
    make(a, 'n');
    CHECK(CloseHandle(h) && !there(b) && first(a, 1) == 'n');
    make(b, 'o'); // and when it replaces another one
    h = file(a, ACCESS, ALL, OPEN_EXISTING, FILE_FLAG_DELETE_ON_CLOSE);
    CHECK(h != INVALID_HANDLE_VALUE && MoveFileExW(a, b, MOVEFILE_REPLACE_EXISTING));
    make(a, 'm');
    CHECK(CloseHandle(h) && !there(b) && first(a, 1) == 'm');
    clean();

    // And with its folder. A new folder gets the old name.
    static const WCHAR f[] = DIR L"rename-f", g[] = DIR L"rename-g", fa[] = DIR L"rename-f\\sub\\a.tmp",
                       ga[] = DIR L"rename-g\\sub\\a.tmp";
    DeleteFileW(fa), DeleteFileW(ga), RemoveDirectoryW(DIR L"rename-f\\sub"), RemoveDirectoryW(DIR L"rename-g\\sub");
    RemoveDirectoryW(f), RemoveDirectoryW(g);
    CHECK(CreateDirectoryW(f, NULL) && CreateDirectoryW(DIR L"rename-f\\sub", NULL));
    h = file(fa, ACCESS, ALL, CREATE_NEW, FILE_FLAG_DELETE_ON_CLOSE);
    CHECK(h != INVALID_HANDLE_VALUE && put(h, 'd') && FlushFileBuffers(h));
    if (MoveFileExW(f, g, 0)) {
        CHECK(first(ga, 1) == 'd');
        CHECK(CreateDirectoryW(f, NULL) && CreateDirectoryW(DIR L"rename-f\\sub", NULL));
        make(fa, 'n');
        CHECK(CloseHandle(h) && !there(ga) && first(fa, 1) == 'n');
        CHECK(DeleteFileW(fa) && RemoveDirectoryW(DIR L"rename-g\\sub") && RemoveDirectoryW(g));
    } else {
        // Windows may refuse this as long as a file in the folder is open.
        CHECK(GetLastError() == ERROR_ACCESS_DENIED && there(fa) && CloseHandle(h) && !there(fa));
    }
    CHECK(RemoveDirectoryW(DIR L"rename-f\\sub") && RemoveDirectoryW(f));

    // The file of the handle is renamed, not another one that has its old name.
    h = file(a, ACCESS, ALL, CREATE_NEW, 0);
    CHECK(put(h, 'h') && MoveFileExW(a, b, 0));
    make(a, 'n');
    CHECK(!move(h, c, 0) && CloseHandle(h) && first(c, 1) == 'h' && first(a, 1) == 'n' && !there(b));
    go = CreateEventW(NULL, FALSE, FALSE, NULL), done = CreateEventW(NULL, FALSE, FALSE, NULL);
    CHECK(go && done && CreateThread(NULL, 0, thief, NULL, 0, NULL));
    for (int i = 0; i < 150; ++i) {
        clean();
        h = file(a, ACCESS, ALL, CREATE_NEW, 0);
        CHECK(h != INVALID_HANDLE_VALUE && put(h, 'h'));
        SetEvent(go);
        for (volatile int wait = i * 400; wait; --wait) {}
        error = move(h, c, 0);
        CHECK(!WaitForSingleObject(done, 20000) && CloseHandle(h));
        if (error) CHECK((error == ERROR_ACCESS_DENIED || error == ERROR_SHARING_VIOLATION) && !there(c));
        else CHECK(first(c, 1) == 'h' && first(a, 1) != 'h' && first(b, 1) != 'h');
    }
    clean();
    ExitProcess(0);
}
