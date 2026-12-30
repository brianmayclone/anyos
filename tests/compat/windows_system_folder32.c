// SPDX-License-Identifier: MIT
// A 32-bit setup program that installs a library for both kinds of programs.
// While it has switched the redirection of folders off, "the system directory"
// is the one of 64-bit programs. Exit 0, otherwise the failing line.
#define API(type) __declspec(dllimport) type __stdcall
API(unsigned) GetSystemDirectoryA(char *, unsigned);
API(unsigned) GetSystemDirectoryW(unsigned short *, unsigned);
API(unsigned) GetSystemWow64DirectoryA(char *, unsigned);
API(int) Wow64DisableWow64FsRedirection(void **);
API(int) Wow64RevertWow64FsRedirection(void *);
API(int) lstrcmpiA(const char *, const char *);
API(int) lstrcmpiW(const unsigned short *, const unsigned short *);
API(void) ExitProcess(unsigned);
#define CHECK(c) do { if (!(c)) ExitProcess(__LINE__); } while (0)

void mainCRTStartup(void) {
    char before[40], during[40], after[40];
    unsigned short wide[40];
    void *old;
    CHECK(GetSystemDirectoryA(before, 40) == 19);
    CHECK(Wow64DisableWow64FsRedirection(&old));
    CHECK(GetSystemDirectoryA(0, 0) == 20 && GetSystemDirectoryA(during, 40) == 19);
    CHECK(!lstrcmpiA(during, "C:\\Windows\\System32"));
    CHECK(GetSystemDirectoryW(wide, 40) == 19 && !lstrcmpiW(wide, L"C:\\Windows\\System32"));
    CHECK(GetSystemWow64DirectoryA(during, 40) == 19 && !lstrcmpiA(during, "C:\\Windows\\SysWOW64"));
    CHECK(Wow64RevertWow64FsRedirection(old));
    CHECK(GetSystemDirectoryA(after, 40) == 19 && !lstrcmpiA(before, after));
    ExitProcess(0);
}
