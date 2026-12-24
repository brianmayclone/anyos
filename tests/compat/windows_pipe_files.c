// SPDX-License-Identifier: MIT
// A pipe is found as a file below \\.\pipe\ without taking an instance, and
// a security descriptor can be written as text and read back.
#define I __declspec(dllimport)
#define S __stdcall
typedef unsigned short W;
typedef __SIZE_TYPE__ P;
typedef unsigned u32;
I void S ExitProcess(u32);
I u32 S GetLastError(void);
I int S CloseHandle(P);
I P S CreateNamedPipeW(const W *, u32, u32, u32, u32, u32, u32, void *);
I P S CreateFileW(const W *, u32, u32, void *, u32, u32, P);
I u32 S GetFileAttributesW(const W *);
I int S GetFileAttributesExW(const W *, int, void *);
I P S FindFirstFileW(const W *, void *);
I int S FindNextFileW(P, void *);
I int S FindClose(P);
I void *S LocalFree(void *);
I int S ConvertStringSecurityDescriptorToSecurityDescriptorW(const W *, u32, void **, u32 *);
I int S ConvertSecurityDescriptorToStringSecurityDescriptorW(void *, u32, u32, W **, u32 *);
I int S ConvertSecurityDescriptorToStringSecurityDescriptorA(void *, u32, u32, char **, u32 *);
#ifdef _WIN64
I u32 S NtQueryDirectoryFile(P, P, void *, void *, void *, void *, u32, u32, unsigned char, const void *, unsigned char);
#endif
typedef struct {
    u32 attributes, times[6], high, low, reserved[2];
    W name[260], other[14];
} Find;

static int same(const W *a, const W *b) {
    while (*a && *a == *b)
        ++a, ++b;
    return *a == *b;
}
static int round_trip(const W *in, u32 info, const W *want) {
    void *sd;
    W *text;
    u32 units = 0, n = 0;
    if (!ConvertStringSecurityDescriptorToSecurityDescriptorW(in, 1, &sd, 0) ||
        !ConvertSecurityDescriptorToStringSecurityDescriptorW(sd, 1, info, &text, &units))
        return 0;
    while (want[n])
        ++n;
    int ok = same(text, want) && units == n + 1;
    LocalFree(text);
    LocalFree(sd);
    return ok;
}
static u32 test(void) {
    static Find f;
    static const W name[] = L"\\\\.\\pipe\\WxePipeFiles-One";
    u32 data[9];
    if (GetFileAttributesW(name) != ~0u || GetLastError() != 2)
        return 1;
    P first = CreateNamedPipeW(name, 3, 0, 4, 512, 512, 0, 0), second = CreateNamedPipeW(name, 3, 0, 4, 512, 512, 0, 0);
    P other = CreateNamedPipeW(L"\\\\.\\pipe\\WxePipeFiles-Two", 3, 0, 1, 512, 512, 0, 0);
    if (first == (P)-1 || second == (P)-1 || other == (P)-1)
        return 2;
    if (GetFileAttributesW(L"\\\\.\\pipe\\wxepipefiles-ONE") != 0x80)
        return 3;
    if (!GetFileAttributesExW(name, 0, data) || data[0] != 0x80)
        return 4;
    P h = FindFirstFileW(name, &f);
    if (h == (P)-1 || !same(f.name, L"WxePipeFiles-One") || f.attributes != 0x80 || f.low != 2)
        return 5;
    if (FindNextFileW(h, &f) || GetLastError() != 18 || !FindClose(h))
        return 6;
    h = FindFirstFileW(L"\\\\.\\pipe\\*", &f);
    if (h == (P)-1)
        return 7;
    u32 seen = 0;
    do
        seen += same(f.name, L"WxePipeFiles-One") ? 1 : same(f.name, L"WxePipeFiles-Two") ? 16 : 0;
    while (FindNextFileW(h, &f));
    if (seen != 17 || !FindClose(h))
        return 8;
    if (FindFirstFileW(L"\\\\.\\pipe\\WxePipeFiles-Three*", &f) != (P)-1 || GetLastError() != 2)
        return 9;
#ifdef _WIN64
    // The directory itself, as .NET reads it.
    static u32 entries[1024];
    P io[2], directory = CreateFileW(L"\\\\.\\pipe\\", 1, 7, 0, 3, 0x02000000, 0);
    if (directory == (P)-1)
        return 12;
    for (u32 pass = 0; pass < 2; ++pass) {
        seen = 0;
        for (u32 start = 1;; start = 0) {
            u32 status = NtQueryDirectoryFile(directory, 0, 0, 0, io, entries, sizeof entries, 2, 0, 0, start && pass);
            if (status == 0x80000006)
                break;
            if (status || !io[1])
                return 13;
            const unsigned char *e = (const unsigned char *)entries;
            for (;; e += *(const u32 *)e) {
                const W *text = (const W *)(e + 68);
                u32 units = *(const u32 *)(e + 60) / 2;
                if (units == 16 && text[13] == 'O' && text[0] == 'W')
                    seen += 1;
                if (units == 16 && text[13] == 'T' && text[0] == 'W')
                    seen += 16;
                if (!*(const u32 *)e)
                    break;
            }
        }
        if (seen != 17)
            return 14;
    }
    if (!CloseHandle(directory))
        return 15;
#endif
    // The queries took no instance: a client still gets in.
    P client = CreateFileW(name, 0xc0000000, 0, 0, 3, 0, 0);
    if (client == (P)-1 || !CloseHandle(client) || !CloseHandle(first) || !CloseHandle(second) || !CloseHandle(other))
        return 10;
    if (GetFileAttributesW(name) != ~0u)
        return 11;

    if (!round_trip(L"O:BAG:SYD:P(A;OICI;FA;;;SY)(D;;0x12019f;;;WD)", 7, L"O:BAG:SYD:P(A;OICI;FA;;;SY)(D;;0x12019f;;;WD)"))
        return 20;
    if (!round_trip(L"O:S-1-5-21-1-2-3-500D:(A;;CCDC;;;BU)", 5, L"O:S-1-5-21-1-2-3-500D:(A;;CCDC;;;BU)"))
        return 21;
    if (!round_trip(L"O:BAD:(A;;KR;;;BU)", 4, L"D:(A;;KR;;;BU)"))
        return 22;
    if (!round_trip(L"D:NO_ACCESS_CONTROL", 4, L"D:NO_ACCESS_CONTROL") || !round_trip(L"D:", 4, L"D:"))
        return 23;
    if (!round_trip(L"S:(ML;;NW;;;LW)", 16, L"S:(ML;;NW;;;LW)") || !round_trip(L"O:BA", 4, L""))
        return 24;
    void *sd;
    char *text;
    W *wide;
    if (!ConvertStringSecurityDescriptorToSecurityDescriptorW(L"O:SY", 1, &sd, 0) ||
        !ConvertSecurityDescriptorToStringSecurityDescriptorA(sd, 1, 1, &text, 0) || text[0] != 'O' || text[1] != ':' ||
        text[2] != 'S' || text[3] != 'Y' || text[4])
        return 25;
    if (ConvertSecurityDescriptorToStringSecurityDescriptorW(sd, 2, 1, &wide, 0) || GetLastError() != 1305)
        return 26;
    return 0;
}
void mainCRTStartup(void) { ExitProcess(test()); }
