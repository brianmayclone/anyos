// SPDX-License-Identifier: MIT
// The .NET runtimes, and with them Unity games, create folders with security
// attributes that are all zero, even the length. Windows accepts them. WXE
// answered with "The parameter is incorrect". Exit 0 or the failing line.
#include <windows.h>
#define CHECK(c) do { if (!(c)) ExitProcess(__LINE__); } while (0)

int main(void) {
    SECURITY_ATTRIBUTES none = {0};
    RemoveDirectoryW(L"C:\\wxe-folder-attributes");
    CHECK(CreateDirectoryW(L"C:\\wxe-folder-attributes", &none));
    CHECK(GetFileAttributesW(L"C:\\wxe-folder-attributes") & FILE_ATTRIBUTE_DIRECTORY);
    CHECK(!CreateDirectoryW(L"C:\\wxe-folder-attributes", &none) && GetLastError() == ERROR_ALREADY_EXISTS);
    CHECK(RemoveDirectoryW(L"C:\\wxe-folder-attributes"));
    return 0;
}
