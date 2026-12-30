// The folders of a user from Windows programs, in either width.
//   windows_user_folders.exe NAME [OTHER]
// NAME is the user it runs as. OTHER is another account, whose files stay closed.
#include <windows.h>
#include <shlobj.h>
#include <userenv.h>
#include <stdio.h>
#include <wchar.h>

static int failures;
static wchar_t me[300], line[2000];

static void expect(int ok, const char *what) {
    if (!ok) ++failures;
    printf("FOLDERS %s: %s (%lu)\n", what, ok ? "ok" : "WRONG", GetLastError());
}
static const wchar_t *in(const wchar_t *root, const wchar_t *rest) {
    static wchar_t text[8][400];
    static int at;
    wchar_t *out = text[at++ % 8];
    swprintf(out, 400, L"%ls%ls", root, rest);
    return out;
}
static int same(const wchar_t *a, const wchar_t *b) {
    if (!lstrcmpiW(a, b)) return 1;
    printf("  got %ls, expected %ls\n", a, b);
    return 0;
}
static int write_file(const wchar_t *path, const char *text) {
    HANDLE file = CreateFileW(path, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL);
    DWORD done = 0;
    if (file == INVALID_HANDLE_VALUE) return 0;
    int ok = WriteFile(file, text, (DWORD)strlen(text), &done, NULL);
    CloseHandle(file);
    return ok && done == strlen(text);
}
static int holds(const wchar_t *path, const char *text) {
    char data[64] = {0};
    DWORD done = 0;
    HANDLE file = CreateFileW(path, GENERIC_READ, FILE_SHARE_READ, NULL, OPEN_EXISTING, 0, NULL);
    if (file == INVALID_HANDLE_VALUE) return 0;
    int ok = ReadFile(file, data, 63, &done, NULL);
    CloseHandle(file);
    return ok && !strcmp(data, text);
}
// How many names a list has, and whether one of them is NAME.
static int listed(const wchar_t *pattern, const wchar_t *name, int *count) {
    WIN32_FIND_DATAW data;
    HANDLE find = FindFirstFileW(pattern, &data);
    int found = 0;
    *count = 0;
    if (find == INVALID_HANDLE_VALUE) return 0;
    do {
        if (data.cFileName[0] == '.') continue;
        ++*count;
        if (!lstrcmpiW(data.cFileName, name)) found = 1;
    } while (FindNextFileW(find, &data));
    FindClose(find);
    return found;
}

int wmain(int argc, wchar_t **argv) {
    static const struct { const GUID *id; const wchar_t *name; int old; } known[] = {
        {&FOLDERID_Desktop, L"\\Desktop", CSIDL_DESKTOPDIRECTORY}, {&FOLDERID_Documents, L"\\Documents", CSIDL_PERSONAL},
        {&FOLDERID_Downloads, L"\\Downloads", -1}, {&FOLDERID_Music, L"\\Music", CSIDL_MYMUSIC},
        {&FOLDERID_Pictures, L"\\Pictures", CSIDL_MYPICTURES}, {&FOLDERID_Videos, L"\\Videos", CSIDL_MYVIDEO},
        {&FOLDERID_RoamingAppData, L"\\AppData\\Roaming", CSIDL_APPDATA}, {&FOLDERID_Profile, L"", CSIDL_PROFILE},
    };
    setvbuf(stdout, NULL, _IONBF, 0);
    if (argc < 2) return 99;
    swprintf(me, 300, L"C:\\Users\\%ls", argv[1]);
    wchar_t path[MAX_PATH];
    for (unsigned i = 0; i < sizeof known / sizeof *known; ++i) {
        wchar_t *found = NULL;
        HRESULT hr = SHGetKnownFolderPath(known[i].id, 0, NULL, &found);
        int ok = !hr && same(found, in(me, known[i].name));
        CoTaskMemFree(found);
        if (known[i].old >= 0)
            ok = ok && !SHGetFolderPathW(NULL, known[i].old, NULL, 0, path) && same(path, in(me, known[i].name));
        printf("%ls ", known[i].name);
        expect(ok, "known folder");
    }
    expect(GetEnvironmentVariableW(L"USERPROFILE", path, MAX_PATH) && same(path, me), "USERPROFILE");
    expect(GetTempPathW(MAX_PATH, path) && same(path, in(me, L"\\AppData\\Local\\Temp\\")), "TEMP");
    HANDLE token = NULL;
    DWORD n = MAX_PATH;
    OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &token);
    expect(GetUserProfileDirectoryW(token, path, &n) && same(path, me), "GetUserProfileDirectory");

    const wchar_t *file = in(me, L"\\Downloads\\wxe-test.txt");
    wcscpy(line, file);
    file = line;
    expect(write_file(file, "shared"), "write a download");
    expect(holds(L"C:\\Users\\Default\\Downloads\\wxe-test.txt", "shared"), "the former name");
    swprintf(path, MAX_PATH, L"C:\\anyOS\\Users\\%ls\\Downloads\\wxe-test.txt", argv[1]);
    expect(holds(path, "shared"), "the name of anyOS");
    HANDLE handle = CreateFileW(path, GENERIC_READ, 7, NULL, OPEN_EXISTING, 0, NULL);
    wchar_t full[MAX_PATH] = L"";
    GetFinalPathNameByHandleW(handle, full, MAX_PATH, 0);
    CloseHandle(handle);
    expect(same(full, in(L"\\\\?\\", file)), "one final name");
    swprintf(path, MAX_PATH, L"/Users/%ls/Downloads/wxe-test.txt", argv[1]);
    expect(holds(path, "shared"), "the path of anyOS itself");

    int count;
    expect(listed(in(me, L"\\*"), L"Downloads", &count) && listed(in(me, L"\\*"), L"AppData", &count), "list the profile");
    expect(listed(in(me, L"\\Downloads\\*.txt"), L"wxe-test.txt", &count), "list the downloads");
    expect(listed(L"C:\\Users\\*", argv[1], &count) && count <= 2, "C:\\Users shows this user and Public");
    expect(!RemoveDirectoryW(in(me, L"\\Videos")) && !MoveFileW(in(me, L"\\Videos"), in(me, L"\\Films"))
        && GetFileAttributesW(in(me, L"\\Videos")) == FILE_ATTRIBUTE_DIRECTORY, "the folder itself stays");

    expect(SetCurrentDirectoryW(in(me, L"\\Documents")) && GetCurrentDirectoryW(MAX_PATH, path)
        && same(path, in(me, L"\\Documents")), "working directory");
    expect(holds(L"..\\Downloads\\wxe-test.txt", "shared"), "a relative path");
    expect(GetFileAttributesW(L"..\\AppData\\Roaming") != INVALID_FILE_ATTRIBUTES, "a relative path to the settings");
    GetFullPathNameW(L"a.txt", MAX_PATH, path, NULL);
    expect(same(path, in(me, L"\\Documents\\a.txt")), "full path");

    // Programs save into a new file and exchange it with the old one.
    const wchar_t *temp = in(me, L"\\AppData\\Local\\Temp\\wxe-test.tmp");
    expect(write_file(temp, "second") && MoveFileExW(temp, file, MOVEFILE_REPLACE_EXISTING) && holds(file, "second"), "move over it");
    temp = in(me, L"\\Downloads\\wxe-new.txt");
    expect(write_file(temp, "third") && ReplaceFileW(file, temp, NULL, 0, NULL, NULL) && holds(file, "third"), "ReplaceFile");
    CreateDirectoryW(in(me, L"\\Documents\\wxe-folder"), NULL);
    expect(RemoveDirectoryW(in(me, L"\\Documents\\wxe-folder")), "make and remove a folder");
    expect(CopyFileW(file, in(me, L"\\Documents\\wxe-copy.txt"), FALSE) && DeleteFileW(in(me, L"\\Documents\\wxe-copy.txt")), "copy and delete");
    // The administrator may change it, but folders are only made in the usual places.
    int system = !lstrcmpiW(argv[1], L"root");
    expect((system || (!write_file(L"C:\\anyOS\\System\\wxe-test.txt", "x") && !write_file(L"C:\\anyOS\\Applications\\wxe-test.txt", "x")))
        && !CreateDirectoryW(L"C:\\anyOS\\System\\wxe-test", NULL), "the system stays closed");
    if (argc > 2) {
        swprintf(path, MAX_PATH, L"C:\\Users\\%ls\\AppData\\Roaming", argv[2]);
        int hidden = !listed(L"C:\\Users\\*", argv[2], &count) && GetFileAttributesW(path) == INVALID_FILE_ATTRIBUTES;
        swprintf(path, MAX_PATH, L"C:\\anyOS\\Users\\%ls\\Downloads\\wxe-test.txt", argv[2]);
        expect(hidden && !holds(path, "third") && !write_file(path, "x"), "another user stays closed");
    }
    printf("FOLDERS failures %d\n", failures);
    return failures;
}
