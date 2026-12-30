// SPDX-License-Identifier: MIT
// Started from a file whose last section is far longer than its image, like the
// installers of Visual C++ 2010 with their package. build-pe-long-section.sh
// adds the package. Exit 0 means that it is not in memory but in the file.
#include <windows.h>
#define CHECK(n, x) do { if (!(x)) ExitProcess(n); } while (0)

int main(void) {
    const BYTE *base = (const BYTE *)GetModuleHandleW(NULL);
    const IMAGE_NT_HEADERS *nt = (const IMAGE_NT_HEADERS *)(base + ((const IMAGE_DOS_HEADER *)base)->e_lfanew);
    const IMAGE_SECTION_HEADER *last = IMAGE_FIRST_SECTION(nt) + nt->FileHeader.NumberOfSections - 1;
    CHECK(1, last->SizeOfRawData > nt->OptionalHeader.SizeOfImage);
    WCHAR path[MAX_PATH];
    CHECK(2, GetModuleFileNameW(NULL, path, MAX_PATH));
    HANDLE file = CreateFileW(path, GENERIC_READ, FILE_SHARE_READ, NULL, OPEN_EXISTING, 0, NULL);
    CHECK(3, file != INVALID_HANDLE_VALUE);
    char end[7];
    DWORD got;
    CHECK(4, SetFilePointer(file, -7, NULL, FILE_END) == last->PointerToRawData + last->SizeOfRawData - 7);
    CHECK(5, ReadFile(file, end, 7, &got, NULL) && got == 7 && !memcmp(end, "package", 7));
    return 0;
}
