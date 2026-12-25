// SPDX-License-Identifier: MIT
// ANSI path functions of SHLWAPI. Exit code 0, or the step that failed.
#include <windows.h>
#include <shlwapi.h>
#include <string.h>

int main(void) {
    char p[MAX_PATH] = "C:\\Games\\Age\\age3.exe";
    if (!PathRemoveFileSpecA(p) || strcmp(p, "C:\\Games\\Age")) return 1;
    if (PathAddBackslashA(p) != p + 13 || strcmp(p, "C:\\Games\\Age\\")) return 2;
    if (PathRemoveBackslashA(p) != p + 12 || strcmp(p, "C:\\Games\\Age")) return 3;
    if (PathRemoveBackslashA(p) != p + 11) return 4;
    if (!PathAppendA(p, "..\\bin\\x.dat") || strcmp(p, "C:\\Games\\bin\\x.dat")) return 5;
    if (!PathRenameExtensionA(p, ".txt") || strcmp(p, "C:\\Games\\bin\\x.txt")) return 6;
    PathStripPathA(p);
    if (strcmp(p, "x.txt") || !PathIsRelativeA(p) || PathIsRelativeA("C:\\x")) return 7;
    if (!PathCombineA(p, "C:\\a", "b c") || strcmp(p, "C:\\a\\b c")) return 8;
    if (!PathQuoteSpacesA(p) || strcmp(p, "\"C:\\a\\b c\"")) return 9;
    strcpy(p, "C:\\");
    if (PathRemoveFileSpecA(p) || strcmp(p, "C:\\") || !PathIsRootA(p)) return 10;
    if (!PathFileExistsA("C:\\Windows") || !PathIsDirectoryA("C:\\Windows")) return 11;
    if (PathFileExistsA("C:\\no such file") || PathIsDirectoryA("C:\\no such file")) return 12;
    if (!PathMatchSpecA("C:\\a\\Text.TXT", "*.txt") || PathMatchSpecA("a.exe", "*.txt")) return 13;
    strcpy(p, "C:\\a\\name");
    if (!PathAddExtensionA(p, NULL) || strcmp(p, "C:\\a\\name.exe")) return 14;
    return 0;
}
