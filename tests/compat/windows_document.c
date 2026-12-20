/* A freestanding Win64 probe for the UTF-16 round trip in windows_apps.py. */
typedef unsigned int DWORD;
typedef void *HANDLE;
typedef unsigned short WCHAR;
typedef struct { WCHAR len, capacity; WCHAR *buffer; } UNICODE_STRING;
typedef struct {
    DWORD size;
    HANDLE root;
    UNICODE_STRING *name;
    DWORD flags;
    void *security, *qos;
} OBJECT_ATTRIBUTES;
typedef struct { unsigned long long status, information; } IO_STATUS_BLOCK;
#define IMPORT __declspec(dllimport)
IMPORT int *__p___argc(void);
IMPORT char ***__p___argv(void);
IMPORT WCHAR ***__p___wargv(void);
IMPORT WCHAR *GetCommandLineW(void);
IMPORT HANDLE LoadLibraryA(const char *);
IMPORT void *GetProcAddress(HANDLE, const char *);
IMPORT HANDLE GetStdHandle(DWORD);
IMPORT int WriteFile(HANDLE, const void *, DWORD, DWORD *, void *);
IMPORT int ReadFile(HANDLE, void *, DWORD, DWORD *, void *);
IMPORT HANDLE CreateFileW(const WCHAR *, DWORD, DWORD, void *, DWORD, DWORD, HANDLE);
IMPORT DWORD NtCreateFile(HANDLE *, DWORD, OBJECT_ATTRIBUTES *, IO_STATUS_BLOCK *, void *,
                          DWORD, DWORD, DWORD, DWORD, void *, DWORD);
IMPORT DWORD GetFileSize(HANDLE, DWORD *);
IMPORT int SetEndOfFile(HANDLE);
IMPORT int CloseHandle(HANDLE);
IMPORT int WideCharToMultiByte(DWORD, DWORD, const WCHAR *, int, char *, int, const char *, int *);
IMPORT int MultiByteToWideChar(DWORD, DWORD, const char *, int, WCHAR *, int);
IMPORT __declspec(noreturn) void ExitProcess(DWORD);

/* Check the entire file independently after Ctrl+S on an unsupported
   document. A size check alone would miss a partial overwrite. */
static void check_protected_file(WCHAR *path, int rich) {
    static const char rtf[] = "{\\rtf1\\ansi Protected \\b content\\b0.}";
    static char buffer[4096];
    const DWORD size = rich ? sizeof(rtf) - 1 : 65537;
    HANDLE f = CreateFileW(path, 0x80000000, 1, 0, 3, 0, 0);
    if (f == (HANDLE)-1 || GetFileSize(f, 0) != size) ExitProcess(30);
    DWORD done = 0, n;
    while (done < size) {
        DWORD chunk = size - done;
        if (chunk > sizeof(buffer)) chunk = sizeof(buffer);
        if (!ReadFile(f, buffer, chunk, &n, 0) || n == 0 || n > chunk) ExitProcess(31);
        for (DWORD i = 0; i < n; ++i) {
            char expected = rich ? rtf[done+i] : (char)('a' + (done+i)%26);
            if (buffer[i] != expected) ExitProcess(32);
        }
        done += n;
    }
    if (!CloseHandle(f)) ExitProcess(33);
    const char success[] = "WXE_PROTECTED_FILE_OK\r\n";
    WriteFile(GetStdHandle((DWORD)-11), success, sizeof(success)-1, &n, 0);
    ExitProcess(37);
}

static void check_document_path(char **argv, WCHAR **wargv) {
    static const char *paths[] = {"C:\\sample.rtf", "C:\\sample.docx"};
    static const char *headers[] = {"{\\rtf1", "PK\003\004"};
    if (!argv || !wargv || !argv[1] || !wargv[1] || argv[2] || wargv[2]) ExitProcess(40);
    HANDLE shell = LoadLibraryA("shlwapi.dll");
    int (*exists)(const WCHAR *) = GetProcAddress(shell, "PathFileExistsW");
    int (*directory)(const WCHAR *) = GetProcAddress(shell, "PathIsDirectoryW");
    if (!shell || !exists || !directory) ExitProcess(47);
    if (exists(0) || directory(0) || exists(L"") || directory(L"") ||
        exists(L"C:\\missing-document.rtf") || directory(L"C:\\missing-directory") ||
        !exists(L"C:\\Program Files") || !directory(L"C:\\Program Files") ||
        !exists(wargv[1]) || directory(wargv[1])) ExitProcess(48);
    const WCHAR *tail = GetCommandLineW();
    if (*tail++ != '"') ExitProcess(45);
    while (*tail && *tail != '"') ++tail;
    if (*tail++ != '"' || *tail++ != ' ') ExitProcess(46);
    for (unsigned i = 0; i < 2; ++i) {
        unsigned j = 0;
        while (paths[i][j] && paths[i][j] == argv[1][j] &&
               paths[i][j] == wargv[1][j] && paths[i][j] == tail[j]) ++j;
        if (paths[i][j] || argv[1][j] || wargv[1][j] || tail[j]) continue;
        DWORD path_len = j;
        HANDLE file = CreateFileW(wargv[1], 0x80000000, 1, 0, 3, 0, 0);
        if (file == (HANDLE)-1) ExitProcess(41);
        char bytes[6];
        DWORD count;
        if (!ReadFile(file, bytes, sizeof(bytes), &count, 0) || count != sizeof(bytes) ||
            !CloseHandle(file)) ExitProcess(42);
        for (j = 0; headers[i][j]; ++j)
            if (headers[i][j] != bytes[j]) ExitProcess(43);
        WriteFile(GetStdHandle((DWORD)-11), paths[i], path_len, &count, 0);
        WriteFile(GetStdHandle((DWORD)-11), "\r\n", 2, &count, 0);
        ExitProcess(0);
    }
    ExitProcess(44);
}

void mainCRTStartup(void) {
    char **argv = *__p___argv();
    WCHAR **wargv = *__p___wargv();
    if (*__p___argc() == 2) check_document_path(argv, wargv);
    if (*__p___argc() != 3 || !argv[0] || !wargv[0] || argv[3] || wargv[3]) ExitProcess(10);
    /* The writable command line and the parsed arrays have distinct storage. */
    GetCommandLineW()[0] = 0;
    if (!wargv[0][0] || !argv[0][0]) ExitProcess(11);
    if (wargv[2][0] == '8' || wargv[2][0] == '9') {
        check_protected_file(wargv[1], wargv[2][0] == '9');
    }
    const char path[] = "/big.txt";
    for (unsigned i = 0; i < sizeof(path); i++) {
        if (argv[1][i] != path[i] || wargv[1][i] != path[i]) ExitProcess(12);
    }
    if (argv[2][0] != '7' || wargv[2][0] != '7' || argv[2][1] || wargv[2][1]) ExitProcess(13);

    /* Native NT dispositions 2 and 4 differ from Win32 dispositions.
       Neither of these calls may overwrite the existing document. */
    static UNICODE_STRING name = {sizeof(path)*2 - 2, sizeof(path)*2, 0};
    static OBJECT_ATTRIBUTES attrs = {sizeof(attrs), 0, &name, 0, 0, 0};
    name.buffer = wargv[1];
    IO_STATUS_BLOCK io;
    HANDLE f;
    if (NtCreateFile(&f, 0x40000000, &attrs, &io, 0, 0, 1, 2, 0, 0, 0) != 0xc0000035 ||
        (DWORD)io.status != 0xc0000035) ExitProcess(25);
    if (NtCreateFile(&f, 0x80000000, &attrs, &io, 0, 0, 1, 4, 0, 0, 0) != 0xc0000022 ||
        (DWORD)io.status != 0xc0000022) ExitProcess(26);

    /* No read-only handle or failed CREATE_NEW may truncate this file. */
    f = CreateFileW(wargv[1], 0x40000000, 1, 0, 1, 0, 0);
    if (f != (HANDLE)-1) ExitProcess(22);
    f = CreateFileW(wargv[1], 0x80000000, 1, 0, 5, 0, 0);
    if (f != (HANDLE)-1) ExitProcess(23);
    f = CreateFileW(wargv[1], 0x80000000, 1, 0, 4, 0, 0);
    if (f == (HANDLE)-1 || SetEndOfFile(f) || !CloseHandle(f)) ExitProcess(24);
    f = CreateFileW(wargv[1], 0x80000000, 1, 0, 3, 0, 0);
    if (f == (HANDLE)-1) ExitProcess(14);
    static const WCHAR text[] = L"Grüße Welt\r\n";
    enum { UNITS = sizeof(text) / sizeof(WCHAR) - 1 };
    static WCHAR data[1 + UNITS * 600];
    DWORD n = 0, high = 0;
    if (GetFileSize(f, &high) != sizeof(data) || high) ExitProcess(15);
    if (!ReadFile(f, data, sizeof(data), &n, 0) || n != sizeof(data)) ExitProcess(16);
    if (data[0] != 0xfeff) ExitProcess(17);
    for (unsigned i = 1; i < sizeof(data) / sizeof(WCHAR); i++) {
        if (data[i] != text[(i-1) % UNITS]) ExitProcess(18);
    }
    if (!CloseHandle(f)) ExitProcess(19);

    char bytes[64];
    WCHAR wide[64];
    int size = WideCharToMultiByte(65001, 0, text, -1, bytes, sizeof(bytes), 0, 0);
    if (size != 15 || bytes[size-1] != 0 ||
        MultiByteToWideChar(65001, 8, bytes, -1, wide, 64) != UNITS+1) ExitProcess(20);
    for (unsigned i = 0; i <= UNITS; i++) {
        if (wide[i] != text[i]) ExitProcess(21);
    }
    const char success[] = "WXE_WIDE_DOCUMENT_OK\r\n";
    WriteFile(GetStdHandle((DWORD)-11), success, sizeof(success)-1, &n, 0);
    ExitProcess(37);
}
